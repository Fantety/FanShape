# Portable and skill smoke check. Works from an unrelated, writable working directory.
param([Parameter(Mandatory)][string]$Package, [string]$Output)
$ErrorActionPreference = 'Stop'
$Package = (Resolve-Path -LiteralPath $Package).Path
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/manifest.json" | ConvertFrom-Json
$required = @('LICENSE','licenses/LICENSE_LGPL_21.txt','licenses/cargo.json','licenses/OCCT_LGPL_EXCEPTION.txt')
switch -CaseSensitive ($manifest.kind) {
    'portable' {
        $prefix = ''
        $examplePath = 'examples'
        $required += 'README.md','docs/ForgeScript.md','docs/Agent.md','docs/Design.md','grammar/ForgeScript.ebnf','mcp-config.example.json'
        if (Get-ChildItem -LiteralPath $Package -Filter 'SKILL.md' -Recurse -Force) { throw 'Portable program must not install a Skill' }
    }
    'skill' {
        $prefix = 'bin/'
        $examplePath = 'assets/examples'
        $required += 'SKILL.md','references/ForgeScript.ebnf'
        & "$PSScriptRoot/skill.ps1" -Directory $Package -Bundled
    }
    default { throw 'Unknown package kind' }
}
foreach ($example in 'plate','shell-tray','twin-reducer','fixture','projected-cover','elliptic-aperture','elliptic-lug','elliptic-fixture',
    'indexing-lever','linear-stage','travel-window','relative_datums','bound_interfaces','locating-unit','paired-units','guided-rotor',
    'tapered-elbow','clearance-route','incremental-base','function-spring','function-ring','function-saddle') { $required += "$examplePath/$example.iforge" }
$windows = [IO.Path]::DirectorySeparatorChar -eq '\'
$exeName = if ($windows) { 'fanshape.exe' } else { 'fanshape' }
$cli = $prefix + $exeName
if ($manifest.cli -cne $cli) { throw "Invalid CLI layout: $($manifest.cli)" }
if ($manifest.kind -eq 'portable') {
    $config = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/mcp-config.example.json" | ConvertFrom-Json
    $server = $config.mcpServers.fanshape
    if (!$server.command.EndsWith("/$cli") -or ($server.args -join ' ') -ne 'mcp') { throw 'Invalid MCP configuration example' }
}
$libs = @(Get-Content -LiteralPath "$Package/${prefix}runtime/libraries.txt" -Encoding UTF8)
$bridge = if ($windows) { 'forge_occt.dll' } elseif ($IsMacOS) { 'libforge_occt.dylib' } else { 'libforge_occt.so' }
if ($libs -cnotcontains $bridge -or ($libs -join ',') -cne ($manifest.libraries -join ',') -or !($libs -like '*TKernel*')) { throw 'Invalid shared library list' }
$required += @($cli, "${prefix}runtime/libraries.txt")
if ($windows) { $required += "${prefix}VCRUNTIME140.dll" }
$required += @($libs | ForEach-Object { "${prefix}runtime/bin/$_" })
if (Test-Path "$Package/source.zip") { throw 'Source must be distributed separately' }
$listed = @{}
foreach ($item in $manifest.files) {
    if ($item.path -match '(^/|[:\\]|(^|/)\.\.?(/|$))' -or $listed.ContainsKey($item.path)) {
        throw "Invalid manifest path: $($item.path)"
    }
    $listed[$item.path] = $true
    $file = Get-Item -LiteralPath (Join-Path $Package $item.path)
    if ($file.Length -ne $item.bytes -or (Get-FileHash -Algorithm SHA256 -LiteralPath $file.FullName).Hash -ne $item.sha256) {
        throw "Checksum mismatch for $($item.path)"
    }
}
$actual = @(Get-ChildItem -LiteralPath $Package -File -Force -Recurse)
if ($actual.Count -ne $listed.Count + 1) { throw 'Unlisted files in package' }
foreach ($file in $actual) {
    if ($file.LinkType -or $file.Name -match '\.(pdb|lib|obj|rs|cpp|hxx|a|exp|dSYM)$') { throw "Unexpected file: $file" }
}
foreach ($path in $required) {
    if (!$listed.ContainsKey($path)) { throw "Not in manifest: $path" }
}
# Check the executable and every shipped shared library, including libraries
# that are only loaded by operations not exercised by doctor. No SDK required.
function Test-NativeArchitecture($File) {
    $reader = [IO.BinaryReader]::new([IO.File]::OpenRead($File))
    try {
        if ($windows) {
            if ($reader.ReadUInt16() -ne 0x5a4d) { throw "Invalid DOS header: $File" }
            $reader.BaseStream.Position = 60
            $reader.BaseStream.Position = $reader.ReadUInt32()
            if ($reader.ReadUInt32() -ne 0x4550 -or $reader.ReadUInt16() -ne 0x8664) { throw "Expected PE x64: $File" }
        } elseif ($IsMacOS) {
            $cpu = if ($manifest.platform -eq 'macos-arm64') { 0x100000c } else { 0x1000007 }
            if ($reader.ReadUInt32() -ne 0xfeedfacfL -or $reader.ReadUInt32() -ne $cpu) { throw "Wrong Mach-O architecture: $File" }
            codesign --verify --strict $File
            if ($LASTEXITCODE) { throw "Invalid ad-hoc signature: $File" }
        } else {
            if ($reader.ReadUInt32() -ne 0x464c457f -or $reader.ReadUInt16() -ne 0x0102) { throw "Expected little-endian ELF64: $File" }
            $reader.BaseStream.Position = 18
            if ($reader.ReadUInt16() -ne 62) { throw "Expected ELF x86-64: $File" }
        }
    } finally { $reader.Dispose() }
}
Test-NativeArchitecture (Join-Path $Package $cli)
foreach ($lib in $libs) { Test-NativeArchitecture "$Package/${prefix}runtime/bin/$lib" }
if ($windows) { Test-NativeArchitecture "$Package/${prefix}VCRUNTIME140.dll" }
if (!$Output) { $Output = Join-Path ([IO.Path]::GetTempPath()) ("FanShape-" + [Guid]::NewGuid().ToString('N')) }
if (Test-Path -LiteralPath $Output) { $Output = Join-Path $Output ([Guid]::NewGuid().ToString('N')) }
$work = (New-Item -ItemType Directory -Force -Path $Output).FullName
$exe = Join-Path $Package $cli
function Invoke-ForgeCheck([string[]]$Arguments) {
    $response = & $exe @Arguments --json
    if ($LASTEXITCODE -ne 0) { throw "FanShape exited $LASTEXITCODE $response" }
    $response | ConvertFrom-Json
}
function Test-ExchangeEvidence($Receipt, [bool]$Same) {
    $edge = $Receipt.evidence.candidates[0]
    $expected = if ($Same) { 0.0 } else { 144 * [Math]::PI }
    $offset = if ($Same) { 0.0 } else { 8.0 }
    $status = if ($Same) { 'verified' } else { 'failed' }
    if ($Receipt.status -ne $status -or $Receipt.verified -ne $Same -or $Receipt.verification_scope -ne 'enhanced' -or
        !$Receipt.checks.summary_match -or $Receipt.checks.evidence_match -ne $Same -or $null -ne $Receipt.checks.shape_match -or
        $edge.material.matches -ne $Same -or $edge.interfaces.matches -ne $Same -or $edge.interfaces.items[0].id -ne 'right' -or
        [Math]::Abs($edge.interfaces.items[0].max_length_delta - $offset) -gt 0.00001 -or
        [Math]::Abs($edge.material.source_only.difference - $expected) -gt 0.00001 -or
        [Math]::Abs($edge.material.readback_only.difference - $expected) -gt 0.00001) { throw 'Independent exchange evidence mismatch' }
}
function Test-ParameterTrial($Receipt) {
    if ($Receipt.mode -ne 'trial' -or !$Receipt.read_only -or $Receipt.revision -ne 1 -or $Receipt.base_revision -ne 1 -or
        ($Receipt.candidates.id -join ',') -ne 'rest,bad,lifted' -or ($Receipt.candidates.status -join ',') -ne 'violation,build_failed,pass' -or
        $Receipt.candidates[0].results[1].evidence.state -ne 'contact' -or !$Receipt.candidates[1].error.code -or
        $Receipt.candidates[1].unchecked -ne 2 -or $Receipt.candidates[2].passed -ne 2 -or
        [Math]::Abs($Receipt.candidates[2].results[1].measured - 0.2) -gt 0.001) { throw 'Parameter trial mixed up candidates or evidence' }
}
function Test-PartialDelivery($Receipt) {
    if ($Receipt.revision -ne 1 -or $Receipt.state_changed -ne $true -or $Receipt.error.code -ne 'E_EXPORT' -or
        $Receipt.params.width -ne 88 -or ($Receipt.exports -join ',') -ne 'saved-delivery.iforge' -or
        ($Receipt.failures.path -join ',') -ne 'missing-dir/out.step' -or !(Test-Path -LiteralPath 'saved-delivery.iforge')) {
        throw 'Partial delivery lost the committed edit or a file outcome'
    }
    foreach ($key in 'cache','bundle') {
        $failure = $Receipt.delivery_failures.$key
        if ($failure.path -ne "occupied-$key" -or !$failure.error.reason) { throw "Missing $key delivery failure" }
    }
}
$oldEnvironment = @{}
Push-Location -LiteralPath $work
try {
    foreach ($key in 'PATH','FANSHAPE_CLI','LD_LIBRARY_PATH','DYLD_LIBRARY_PATH','DYLD_FALLBACK_LIBRARY_PATH','FANSHAPE_OCCT_DIR','FANSHAPE_TIMEOUT_MS','FANSHAPE_MEMORY_MB','CASROOT','CSF_STEPDefaults','CSF_XSMessage','CSF_UnitsLexicon','CSF_UnitsDefinition','PYTHONHOME','PYTHONPATH') {
        $oldEnvironment[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $null)
    }
    $env:PATH = if ($windows) { "$env:SystemRoot\System32;$env:SystemRoot" } else { '/usr/bin:/bin' }
    $version = & $exe --version
    if ($LASTEXITCODE -or $version -ne "fanshape $($manifest.version)") { throw "Unexpected CLI version: $version" }
    $spec = & $exe spec
    if ($LASTEXITCODE -or !$spec) { throw 'Missing ForgeScript spec' }
    $topics = @($spec | ForEach-Object { if ($_ -cmatch '^([a-z]+): ') { $Matches[1] } })
    if ('parameters' -cnotin $topics -or 'core' -cnotin $topics) { throw 'Missing CLI topic index' }
    if ($manifest.kind -eq 'skill') {
        $skill = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/SKILL.md"
        $index = @([regex]::Matches($skill, '(?m)^\| `([a-z]+)` \|') | ForEach-Object { $_.Groups[1].Value })
        if (($topics -join ',') -cne ($index -join ',')) { throw 'Skill index does not match the installed CLI' }
    }
    foreach ($topic in $topics) {
        $guide = & $exe spec --topic $topic
        if ($topic -eq 'parameters') { $parameterGuide = $guide -join "`n" }
        if ($topic -eq 'export') {
            foreach ($term in 'delivery_failures','--no-overwrite','summary_match','mesh_class','material','interfaces','evidence_match') {
                if (($guide -join "`n") -notmatch $term) { throw "Missing CLI delivery guidance: $term" }
            }
        }
        if ($guide -match '\b(mcp|base_revision|structuredContent|tools/call)\b') { throw "Protocol instructions in CLI topic $topic" }
        if ($topic -eq 'reconstruction') { $replicaGuide = $guide -join "`n" }
        if ($topic -eq 'design') { $designGuide = $guide -join "`n" }
        if ($topic -eq 'reference') { $referenceGuide = $guide -join "`n" }
        if ($topic -eq 'profiles') { $functionGuide = $guide -join "`n" }
        if ($topic -eq 'paths') { $pathsGuide = $guide -join "`n" }
        if ($LASTEXITCODE -or !$guide) { throw "Missing topic guide: $topic" }
    }
    if ($designGuide -notmatch 'topic=reconstruction' -or $replicaGuide -notmatch 'LOD 3' -or
        $replicaGuide -notmatch '--preview' -or $replicaGuide -notmatch '--save trial.iforge') { throw 'Missing reconstruction guide' }
    $probe = Invoke-ForgeCheck @('doctor')
    if ($probe.platform -cne $manifest.platform -or !$probe.ok -or !$probe.isolated -or $probe.roundtrip.Count -ne 2) { throw 'Missing STEP/BREP readback' }
    $examples = @(Get-ChildItem -LiteralPath "$Package/$examplePath" -File -Filter '*.iforge')
    if ($examples.Count -ne @($manifest.files.path -like "$examplePath/*.iforge").Count) { throw 'Unexpected example set' }
    $exchangeChecks = 0
    $verifiedMeshes = 0
    $meshWarnings = @()
    # Known exact-float32 STL warnings. Do not hide new edge defects behind
    # an assembly warning or allow one improved case to offset a regression.
    $multi = @{
        'clearance-route'=3; 'elliptic-aperture'=2; 'elliptic-fixture'=6; fixture=3
        'function-spring'=3; 'guided-rotor'=8; 'linear-stage'=5; 'locating-unit'=2
        'paired-units'=5; 'projected-cover'=2; 'travel-window'=3
    }
    $edgeLimits = @{
        bracket=@(6,0,1); 'sketch-bracket'=@(6,0,1); 'indexing-lever'=@(0,51,3)
    }
    $meshQuery = '{"kind":"export","format":"stl"}'
    # Windows PowerShell and legacy native argument passing strip inner quotes.
    if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) {
        $meshQuery = $meshQuery.Replace('"','\"')
    }
    foreach ($example in $examples) {
        $lint = Invoke-ForgeCheck @('lint', $example.FullName)
        if (!$lint.lint) { throw "Lint failed for $example" }
        $base = $example.BaseName
        $result = Invoke-ForgeCheck @('eval',$example.FullName,'--out',"$base.step",'--out',"$base.brep",'--out',"$base.stl",'--out',"$base.png",'--out',"$base.iforge")
        if (!$result.valid -or $result.exports.Count -ne 5) { throw "Export failed for $base" }
        if ($base -eq 'guided-rotor') {
            if ($result.assembly.instances -ne 8 -or $result.assembly.definitions.Count -ne 3 -or
                [math]::Abs($result.parts.vane_a.volume/$result.parts.vane_f.volume-1) -gt 1e-6 -or
                [math]::Abs($result.parts.seal.volume/(2*[math]::PI*[math]::PI*8*1.2*1.2)-1) -gt 1e-6) {
                throw 'Guided rotor or closed seal mismatch'
            }
        }
        if ($base -eq 'tapered-elbow') {
            $net = [math]::PI*[math]::PI*16*1.5*(9+5-1.5)
            if ([math]::Abs($result.parts.reducer.volume/$net-1) -gt 1e-6) { throw 'Tapered elbow volume mismatch' }
        }
        foreach ($path in $result.exports) { if ((Get-Item -LiteralPath $path).Length -lt 16) { throw "Empty file $path" } }
        $rebuilt = Invoke-ForgeCheck @('inspect',"$base.iforge")
        foreach ($part in $result.parts.PSObject.Properties) {
            $restored = $rebuilt.parts.($part.Name)
            if ($restored.solids -ne 1 -or [math]::Abs($restored.volume/$part.Value.volume-1) -gt 1e-6) { throw "Roundtrip failed for $base" }
        }
        # Exchange formats need not preserve the original part order or names.
        $volumes = @($result.parts.PSObject.Properties | ForEach-Object { $_.Value.volume } | Sort-Object)
        foreach ($format in 'step','brep') {
            $import = Invoke-ForgeCheck @('inspect',"$base.$format")
            $actualVolumes = @($import.members | ForEach-Object { $_.summary.volume } | Sort-Object)
            if ($import.asset.solids -ne $volumes.Count -or $actualVolumes.Count -ne $volumes.Count) { throw "Solid count changed: $base.$format" }
            for ($j=0; $j -lt $volumes.Count; ++$j) {
                if ([math]::Abs($actualVolumes[$j]/$volumes[$j]-1) -gt 1e-6) { throw "Volume changed: $base.$format solid $j" }
            }
            $exact = Invoke-ForgeCheck @('inspect',"$base.$format",'--against',"$base.iforge")
            if (!$exact.verified -or !$exact.checks.source_match -or $exact.comparison.pairs.Count -ne $volumes.Count -or
                $exact.verification_scope -ne 'summary' -or !$exact.checks.geometry_valid -or !$exact.checks.summary_match -or
                $null -ne $exact.checks.shape_match -or $null -ne $exact.checks.design_intent -or
                'interface_positions' -notin $exact.unchecked -or $exact.provenance.status -ne 'unknown') {
                throw "Source comparison failed: $base.$format $($exact.reason)"
            }
            $exchangeChecks++
        }
        $mesh = Invoke-ForgeCheck @('inspect',"$base.stl",'--query',$meshQuery)
        if ($mesh.asset.format -ne 'stl' -or $mesh.verification_scope -ne 'mesh' -or !$mesh.checks.triangle_data -or !$mesh.checks.finite_coordinates -or
            !$mesh.checks.nondegenerate -or !$mesh.checks.normals) { throw "Invalid mesh data: $base $($mesh.reason)" }
        if ($mesh.orientation_conflicts -ne 0) { throw "New STL winding defect: $base" }
        if ($mesh.status -eq 'verified' -and $mesh.verified -and $mesh.mesh_class -eq 'single_closed_component' -and
            $mesh.checks.edge_topology -and $mesh.connected_components -eq 1 -and $mesh.checks.positive_signed_volume) {
            $verifiedMeshes++
        } elseif ($mesh.status -eq 'warning' -and $mesh.verified -eq $false) {
            $limit = $edgeLimits[$base]
            if ($mesh.mesh_class -eq 'multiple_components' -and $mesh.checks.edge_topology) {
                if (!$multi.ContainsKey($base) -or $mesh.connected_components -ne $multi[$base]) {
                    throw "Unexpected STL components: $base $($mesh.connected_components)"
                }
            } elseif ($mesh.mesh_class -ne 'edge_defects' -or !$limit -or $mesh.checks.edge_topology -or
                $mesh.boundary_edges -gt $limit[0] -or $mesh.nonmanifold_edges -gt $limit[1] -or $mesh.connected_components -ne $limit[2]) {
                throw "Unexpected STL warning: $base $($mesh | ConvertTo-Json -Compress)"
            }
            $meshWarnings += $base
            Write-Host "REVIEW $base.stl boundary=$($mesh.boundary_edges) nonmanifold=$($mesh.nonmanifold_edges) conflicts=$($mesh.orientation_conflicts) components=$($mesh.connected_components)"
        } else { throw "STL check failed: $base $($mesh.reason)" }
        Write-Host "PASS $base"
    }
    $update = Invoke-ForgeCheck @('eval','plate.iforge','--set','width=160','--save','plate-v2.iforge','--out','plate-v2.step')
    $reload = Invoke-ForgeCheck @('inspect','plate-v2.iforge')
    if (!$update.valid -or [math]::Abs($reload.parts.plate.size[0]-160) -gt 0.001) { throw 'Parameter update failed' }
    # Check locked imports from a different working directory, then reopen a moved bundle.
    $tag = [guid]::NewGuid().ToString('N')
    $unitSource = Join-Path $Package "$examplePath/paired-units.iforge"
    $portable = Invoke-ForgeCheck @('export',$unitSource,'--bundle',"project-$tag")
    if (!$portable.bundle.verified) { throw 'Project bundle not verified' }
    Rename-Item -LiteralPath "project-$tag" -NewName "relocated-$tag"
    $entry = "relocated-$tag/main.iforge"
    $query = '{"kind":"bom"}'
    if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $query=$query.Replace('"','\"') }
    $bom = Invoke-ForgeCheck @('inspect',$entry,'--query',$query)
    if ($bom.quantity -ne 5 -or $bom.items.Count -ne 3) { throw 'Wrong rigid group quantities' }
    $exact = Invoke-ForgeCheck @('eval',$entry,'--cache',"lod-$tag",'--selection','left_unit','--out',"selected-$tag.step")
    $subset = Invoke-ForgeCheck @('inspect',"selected-$tag.step",'--against',$entry,'--part','left_unit')
    $layout = Invoke-ForgeCheck @('eval',$entry,'--mode','layout','--cache',"lod-$tag",'--set','pitch=60','--out',"layout-$tag.png")
    if (!$exact.valid -or !$subset.verified -or $subset.solids -ne 2 -or $layout.verified -ne $false -or $layout.profile.cad_transfers -ne 0 -or $layout.revision -ne 0) { throw 'Exact/preview asset capability mismatch' }
    $inputHash = (Get-FileHash -LiteralPath 'incremental-base.iforge').Hash
    $local = Invoke-ForgeCheck @('eval','incremental-base.iforge','--patch','extend plate | hole(d=8)','--save','next.iforge','--out','next.step')
    $next = Invoke-ForgeCheck @('inspect','next.step','--against','next.iforge')
    if (!$next.verified -or $local.revision -ne 2 -or $local.base_revision -ne 1 -or
        [math]::Abs($local.parts.plate.volume/((80*50-16*[math]::PI)*8)-1) -gt 1e-6 -or
        (Get-FileHash -LiteralPath 'incremental-base.iforge').Hash -ne $inputHash) { throw 'CLI patch or source protection failed' }
    if ($parameterGuide -notmatch '--patch' -or $parameterGuide -notmatch '--save') { throw 'Missing CLI edit guidance' }
    Write-Host "STL verified: $verifiedMeshes/$($examples.Count); review: $($meshWarnings.Count) ($($meshWarnings -join ', '))"
    Write-Host "PASS design examples and STEP/BREP readback: $exchangeChecks/$($examples.Count*2) files"
    $null = New-Item -ItemType Directory -Path 'occupied-cache','occupied-bundle'
    if ($manifest.kind -eq 'skill') {
        # Replay only the documented inspect queries, never shell code from Markdown.
        # Both examples deliberately fail one clearance check without a collision.
        $studies = @(
            @{ page='enclosures/port-study'; name='port-fit'; ids='centered,shifted,relieved'; gaps=@(1,0.25,0.75) },
            @{ page='frc-robotics/gap-study'; name='roller-gap'; ids='nominal,tight,loose'; gaps=@(50,49,51) }
        )
        foreach ($study in $studies) {
            $page = Get-Content -LiteralPath "$Package/references/domains/$($study.page).md" -Raw -Encoding UTF8
            $example = [regex]::Match($page, '(?m)^fanshape inspect ([a-z-]+\.iforge) --query ''([^'']+)'' --json\r?$')
            $file = "$($study.name).iforge"
            if ($example.Groups[1].Value -cne $file) { throw "Missing worked study: $file" }
            Copy-Item -LiteralPath "$Package/assets/studies/$file" -Destination $file
            $hash = (Get-FileHash -LiteralPath $file).Hash
            $query = $example.Groups[2].Value
            if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $query=$query.Replace('"','\"') }
            $trial = Invoke-ForgeCheck @('inspect',$file,'--query',$query)
            if (!$trial.read_only -or $trial.mode -ne 'trial' -or (Get-FileHash -LiteralPath $file).Hash -ne $hash -or
                ($trial.candidates.id -join ',') -cne $study.ids -or ($trial.candidates.status -join ',') -cne 'pass,violation,pass') {
                throw "Unexpected domain trial outcomes: $file"
            }
            for ($i=0; $i -lt $study.gaps.Count; $i++) {
                $result = $trial.candidates[$i].results[0]
                if ($result.evidence.state -ne 'separated' -or [Math]::Abs($result.measured - $study.gaps[$i]) -gt 0.001) {
                    throw "Incorrect domain clearance in $file candidate $i"
                }
            }
            Write-Host "PASS Skill domain study: $file"
        }
        $ambiguous = & $exe eval incremental-base.iforge --set width=88 --set width=92 --save blocked.iforge --json
        if ($LASTEXITCODE -ne 2 -or ($ambiguous | ConvertFrom-Json).state_changed -or (Test-Path blocked.iforge)) { throw 'Ambiguous CLI input changed state' }
        $before = (Get-FileHash -LiteralPath 'next.iforge').Hash
        $protected = & $exe eval incremental-base.iforge --set width=92 --no-overwrite --save next.iforge --out guarded.step --json
        if ($LASTEXITCODE -ne 5 -or ($protected | ConvertFrom-Json).exports[0] -ne 'guarded.step' -or
            (Get-FileHash -LiteralPath 'next.iforge').Hash -ne $before) { throw 'CLI no-overwrite failed' }
        $plateCode = 'param pitch=32;part p=box(80,50,8)|hole(d=6,at=(-pitch/2,0))|hole(d=6,at=(pitch/2,0))'
        $null = Invoke-ForgeCheck @('eval','--code',$plateCode,'--out','old.step','--no-overwrite')
        $null = Invoke-ForgeCheck @('eval','--code',$plateCode,'--set','pitch=48','--save','changed.iforge','--out','changed.brep','--no-overwrite')
        $same = Invoke-ForgeCheck @('inspect','old.step','--against','changed.iforge')
        if (!$same.checks.summary_match -or $same.verification_scope -ne 'summary' -or $null -ne $same.checks.shape_match -or
            'local_geometry' -notin $same.unchecked) { throw 'CLI overclaimed shape verification' }
        $deliveryGuide = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/references/core/delivery.md"
        $proof = [regex]::Match($deliveryGuide, '(?m)^fanshape inspect old\.step --against changed\.iforge --query ''([^'']+)'' --json\r?$')
        if (!$proof.Success) { throw 'Missing Skill evidence example' }
        $query = $proof.Groups[1].Value
        if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $query=$query.Replace('"','\"') }
        Test-ExchangeEvidence (Invoke-ForgeCheck @('inspect','old.step','--against','changed.iforge','--query',$query)) $false
        Test-ExchangeEvidence (Invoke-ForgeCheck @('inspect','changed.brep','--against','changed.iforge','--query',$query)) $true
        Write-Host 'PASS CLI material and interface checks, summary scope, conflicting parameters and no-overwrite'
        $manyParts = (1..34 | ForEach-Object { "part stud$_=box(1,2,3)" }) -join ';'
        $summary = (& $exe eval incremental-base.iforge --patch $manyParts --save many-parts.iforge) -join "`n"
        if ($LASTEXITCODE -or $summary -notmatch 'first 8' -or $summary -notmatch '--json' -or $summary -notmatch '--save' -or
            $summary -match 'structuredContent|inspect \{\}') { throw 'Truncated patch did not provide file-based CLI guidance' }
        $partial = & $exe eval incremental-base.iforge --set width=88 --cache occupied-cache --bundle occupied-bundle --out missing-dir/out.step --save saved-delivery.iforge --json
        if ($LASTEXITCODE -ne 5) { throw 'Expected partial CLI delivery to fail with exit 5' }
        Test-PartialDelivery ($partial | ConvertFrom-Json)
        $retry = Invoke-ForgeCheck @('eval','saved-delivery.iforge','--cache','retry-cache','--bundle','retry-bundle','--out','retry.step')
        $reopened = Invoke-ForgeCheck @('inspect','retry.step','--against','retry-bundle/main.iforge')
        if (!$reopened.verified -or !$retry.bundle.verified -or !$retry.cache -or $retry.params.width -ne 88 -or
            (Get-FileHash -LiteralPath 'incremental-base.iforge').Hash -ne $inputHash) { throw 'CLI retry did not use the saved revision' }
        Write-Host 'PASS CLI partial delivery: independent failures, saved source and retry'
        if ($functionGuide -notmatch 'surface\(wall' -or $functionGuide -notmatch 'max_sample_error') { throw 'Missing function geometry guide' }
        $spring = Invoke-ForgeCheck @('eval','function-spring.iforge','--set','pitch=7','--save','spring-edit.iforge')
        $routeQuery = '{"kind":"path","name":"route","min_radius":5}'
        if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $routeQuery = $routeQuery.Replace('"','\"') }
        $route = Invoke-ForgeCheck @('inspect','spring-edit.iforge','--query',$routeQuery)
        if ($spring.validation.post.fits[0].kind -ne 'surface' -or $spring.validation.cam.fits[0].kind -ne 'profile' -or
            $route.segments[0].type -ne 'spline' -or $route.unresolved_segments.Count -ne 1 -or
            [math]::Abs($route.segments[0].end[2]-16) -gt 1e-6) { throw 'Skill function replay mismatch' }
        $badFunction = & $exe eval spring-edit.iforge --set turns=0 --save invalid-spring.iforge --json
        if (!$LASTEXITCODE -or !($badFunction | ConvertFrom-Json).error -or (Test-Path -LiteralPath 'invalid-spring.iforge')) { throw 'Bad function edit committed' }
        Write-Host 'PASS function geometry: CLI discovery, fit evidence, parameter propagation, recovery'
        # Do not start a service, even as a verifier. Read back each saved file with a new CLI invocation.
        # Exercise the packaged quality example, including a deliberate separation and a preserved seat.
        $before = (Get-FileHash -LiteralPath 'fixture.iforge').Hash
        $receipts = @()
        foreach ($ref in 'visual-review','quality') {
            $text = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/references/core/$ref.md"
            foreach ($match in [regex]::Matches($text, '(?m)^fanshape (export|inspect) (fixture|trial)\.iforge (?:--out (oblique\.png|top\.png) --size 768 )?--(preview|query) ''([^'']+)'' --json\r?$')) {
                $arg = $match.Groups[5].Value
                if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $arg = $arg.Replace('"','\"') }
                $out = $match.Groups[3].Value
                if ($out) {
                    $null = Invoke-ForgeCheck @('export','fixture.iforge','--out',$out,'--size','768','--preview',$arg)
                } else {
                    if ($receipts.Count -eq 2) {
                        Test-ParameterTrial $receipts[1]
                        if ((Test-Path -LiteralPath 'trial.iforge') -or (Get-FileHash -LiteralPath 'fixture.iforge').Hash -ne $before) { throw 'Trial wrote a design' }
                        $null = Invoke-ForgeCheck @('eval','fixture.iforge','--set','lift=6','--save','trial.iforge','--no-overwrite')
                    }
                    $receipts += Invoke-ForgeCheck @('inspect',($match.Groups[2].Value + '.iforge'),'--query',$arg)
                }
            }
        }
        if (@((Get-FileHash -LiteralPath 'oblique.png','top.png').Hash | Sort-Object -Unique).Count -ne 2 -or
            $receipts.Count -ne 5 -or ($receipts[0].pairs.state -join ',') -ne 'contact,contact' -or
            $receipts[4].mode -ne 'acceptance' -or $receipts[4].status -ne 'pass' -or $receipts[4].passed -ne 2 -or
            ($receipts[4].results.id -join ',') -ne 'seat,lifted_gap' -or
            $receipts[2].state -ne 'separated' -or $receipts[3].state -ne 'contact' -or
            (Get-FileHash -LiteralPath 'fixture.iforge').Hash -ne $before) { throw 'Skill reconstruction trial failed' }
        Write-Host 'PASS reconstruction: Skill views, seats, independent parameter trials and saved candidate'
        $fragment = [regex]::Match((Get-Content -Raw -Encoding UTF8 "$Package/references/core/editing.md"), '(?ms)^```text\r?\n(.*?)^```')
        if (!$fragment.Success) { throw 'Missing file edit example' }
        $rejected = & $exe eval incremental-base.iforge --patch 'extend plate | hole(d=999)' --save rejected.iforge --json
        if (!$LASTEXITCODE -or !($rejected | ConvertFrom-Json).error -or (Test-Path -LiteralPath 'rejected.iforge') -or
            (Get-FileHash -LiteralPath 'incremental-base.iforge').Hash -ne $inputHash) { throw 'Bad edit changed the design' }
        $patched = Invoke-ForgeCheck @('eval','incremental-base.iforge','--patch',$fragment.Groups[1].Value.Trim(),'--save','batch.iforge')
        $changed = Invoke-ForgeCheck @('eval','batch.iforge','--set','width=117','--set','depth=60','--set','bore=10','--save','resized.iforge')
        $check = Invoke-ForgeCheck @('lint','resized.iforge')
        if (!$patched.valid -or !$check.lint -or $changed.parts.lid.size[0] -ne 117 -or $changed.parts.lid.size[2] -ne 6 -or
            [math]::Abs($changed.parts.plate.volume/((117*60-25*[math]::PI)*8)-1) -gt 1e-6) { throw 'Skill parameter propagation failed' }
        $null = Invoke-ForgeCheck @('export','resized.iforge','--out','resized.step','--out','resized.brep')
        foreach ($path in 'resized.step','resized.brep') {
            $check = Invoke-ForgeCheck @('inspect',$path,'--against','resized.iforge')
            if (!$check.verified -or !$check.checks.source_match -or $check.solids -ne 2) { throw "Invalid file delivery: $path" }
        }
        $machined = Invoke-ForgeCheck @('eval','fixture.iforge','--patch','extend dowel | hole(d=2)','--save','machined.iforge')
        $null = Invoke-ForgeCheck @('eval','machined.iforge','--set','lift=6','--save','lifted.iforge','--out','handoff.fscene')
        $assemblyQuery = '{"kind":"assembly"}'
        if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $assemblyQuery = $assemblyQuery.Replace('"','\"') }
        $assembly = Invoke-ForgeCheck @('inspect','lifted.iforge','--query',$assemblyQuery)
        if ($machined.parts.pin_a.change -ne 'definition_rebuilt' -or $machined.parts.pin_b.change -ne 'definition_rebuilt' -or
            [math]::Abs($assembly.instances.pin_b.pose.origin[2]-6) -gt 0.001 -or
            [math]::Abs($assembly.instances.pin_a.pose.origin[2]) -gt 0.001) { throw 'Assembly after file edits failed' }
        $handoff = Get-Content -Raw -Encoding UTF8 -LiteralPath handoff.fscene | ConvertFrom-Json
        $batchRoot = Join-Path $work ('review-' + [guid]::NewGuid().ToString('N'))
        $batch = & "$Package/scripts/Publish-Design.ps1" -Source 'plate.iforge','fixture.iforge' -Destination $batchRoot -EnvelopeMm 110,100,100
        if ($batch.Count -ne 2 -or $batch[0].step -ne 'verified' -or $batch[0].stl -ne 'verified' -or
            $batch[0].world_size_check -ne 'exceeds' -or $batch[1].world_size_check -ne 'within' -or
            !(Test-Path -LiteralPath "$batchRoot/design-002/Review.md")) { throw 'Batch delivery mismatch' }
        & "$Package/scripts/Convert-SceneToObj.ps1" -Scene 'handoff.fscene' -Destination "$batchRoot/obj"
        $faces = @(Get-Content -Encoding UTF8 -LiteralPath "$batchRoot/obj/scene.obj" | Where-Object { $_ -like 'f *' })
        $colors = @(Get-Content -Encoding UTF8 -LiteralPath "$batchRoot/obj/scene.mtl" | Where-Object { $_ -like 'Kd *' })
        if ($faces.Count -ne ($handoff.objects | ForEach-Object { $_.triangles.Count } | Measure-Object -Sum).Sum -or
            $colors.Count -ne $handoff.objects.Count) { throw 'Renderer adapter mismatch' }
        Write-Host "PASS skill: $($manifest.files.Count) checksums, CLI only, $($examples.Count) examples, recovery, assembly, OBJ/MTL and batch delivery. Output $work"
        return
    }

    # Exercise the released stdio transport, not only the development test executable.
    $messages = @(
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"verify","version":"1"}}}'
        '{"jsonrpc":"2.0","method":"notifications/initialized"}'
        '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"eval","arguments":{"file":"plate.iforge","out":["rpc.png","rpc.step"],"size":256}}}'
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"tx","arguments":{"action":"checkpoint","tag":"initial"}}}'
        '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"width":180}}}}'
        '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"width":-1}}}}'
        '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"inspect","arguments":{"part":"plate"}}}'
        '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"tx","arguments":{"action":"rollback","tag":"initial"}}}'
        '{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"export","arguments":{"paths":["rpc.iforge"]}}}'
        '{"jsonrpc":"2.0","id":10,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"flange.step","query":{"kind":"features","type":"pattern","unique":true}}}}'
        '{"jsonrpc":"2.0","id":11,"method":"tools/call","params":{"name":"inspect","arguments":{"part":"plate","query":{"kind":"adjacency","limit":1}}}}'
        '{"jsonrpc":"2.0","id":12,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"outline","file":"sketch-sector.iforge"}}}}'
        '{"jsonrpc":"2.0","id":13,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"shell-tray.step","query":{"kind":"faces","normal":"z","wires":2,"unique":true}}}}'
        '{"jsonrpc":"2.0","id":14,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"twin-reducer.step","query":{"kind":"faces","type":"plane","wires":3}}}}'
        '{"jsonrpc":"2.0","id":15,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"shell-tray.brep","query":{"kind":"faces","normal":"z","wires":2,"unique":true}}}}'
        '{"jsonrpc":"2.0","id":16,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"twin-reducer.brep","query":{"kind":"faces","type":"plane","wires":3}}}}'
        '{"jsonrpc":"2.0","id":17,"method":"tools/call","params":{"name":"eval","arguments":{"file":"fixture.iforge"}}}'
        '{"jsonrpc":"2.0","id":18,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"lift":3}}}}'
        '{"jsonrpc":"2.0","id":19,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"assembly"}}}}'
        '{"jsonrpc":"2.0","id":20,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"fixture.step"}}}'
        '{"jsonrpc":"2.0","id":21,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"fixture.brep"}}}'
        '{"jsonrpc":"2.0","id":22,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"machined-insert.step","query":{"kind":"features","type":"slot","subtype":"obround","unique":true,"detail":true}}}}'
        '{"jsonrpc":"2.0","id":23,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"machined-insert.brep","query":{"kind":"features","type":"hole","subtype":"countersink","limit":1}}}}'
        '{"jsonrpc":"2.0","id":24,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"shaft.step","query":{"kind":"features","type":"step","subtype":"shoulder"}}}}'
        '{"jsonrpc":"2.0","id":25,"method":"tools/call","params":{"name":"eval","arguments":{"file":"projected-cover.iforge"}}}'
        '{"jsonrpc":"2.0","id":26,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"pitch":48,"outlet":14}}}}'
        '{"jsonrpc":"2.0","id":27,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"profile"}}}}'
        '{"jsonrpc":"2.0","id":28,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"gap":12}}}}'
        '{"jsonrpc":"2.0","id":29,"method":"tools/call","params":{"name":"eval","arguments":{"file":"elliptic-aperture.iforge"}}}'
        '{"jsonrpc":"2.0","id":30,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"tilt":60,"bore":24,"height":7}}}}'
        '{"jsonrpc":"2.0","id":31,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"outline"}}}}'
        '{"jsonrpc":"2.0","id":32,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"elliptic-lug.step","query":{"kind":"adjacency"}}}}'
        '{"jsonrpc":"2.0","id":33,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"elliptic-lug.brep","query":{"kind":"edges"}}}}'
        '{"jsonrpc":"2.0","id":34,"method":"tools/call","params":{"name":"eval","arguments":{"file":"indexing-lever.iforge"}}}'
        '{"jsonrpc":"2.0","id":35,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"motion","steps":9,"duration":2,"drives":[{"joint":"hinge","coordinate":"angle","from":0,"to":120}],"instances":["arm"],"pairs":[["arm","stop"]]}}}}'
        '{"jsonrpc":"2.0","id":36,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"assembly"}}}}'
        '{"jsonrpc":"2.0","id":37,"method":"tools/call","params":{"name":"eval","arguments":{"file":"linear-stage.iforge"}}}'
        '{"jsonrpc":"2.0","id":38,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"motion","steps":6,"duration":5,"drives":[{"joint":"slide","coordinate":"travel","from":20,"rate":5}],"instances":["slider"],"pairs":[["slider","stop"]]}}}}'
        '{"jsonrpc":"2.0","id":39,"method":"tools/call","params":{"name":"eval","arguments":{"file":"relative_datums.iforge","set":{"pin_length":11}}}}'
        '{"jsonrpc":"2.0","id":40,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"datums","name":"pin_tip","instance":"mounted"}}}}'
        '{"jsonrpc":"2.0","id":41,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"sketch","name":"pin_base","instance":"mounted"}}}}'
        '{"jsonrpc":"2.0","id":42,"method":"tools/call","params":{"name":"inspect","arguments":{"part":"mounted","query":{"kind":"faces","type":"plane","normal":"y","unique":true}}}}'
        '{"jsonrpc":"2.0","id":43,"method":"tools/call","params":{"name":"eval","arguments":{"file":"bound_interfaces.iforge","set":{"bore_d":12}}}}'
        '{"jsonrpc":"2.0","id":44,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"interfaces","definition":"housing","mode":"compact","type":"cylinder","axis":"z"}}}}'
        '{"jsonrpc":"2.0","id":45,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"design"}}}'
    )
    # Exercise the guide's actual requests, using the re-openable source copies
    # in the temporary output directory, not the installation directory.
    $designDoc = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/docs/Design.md"
    $cases = [regex]::Matches($designDoc, '(?ms)^```jsonl\r?\n(.*?)^```')
    if (!$designGuide -or $cases.Count -ne 2) { throw 'Missing design guide or walkthroughs' }
    $id = 45
    foreach ($case in $cases) {
        foreach ($line in ($case.Groups[1].Value.Trim() -split '\r?\n')) {
            $call = $line | ConvertFrom-Json
            if ($call.name -notin 'eval','inspect' -or $call.arguments.out -or $call.arguments.file -and
                $call.arguments.file -notin 'examples/projected-cover.iforge','examples/travel-window.iforge') {
                throw 'Unexpected design example request'
            }
            $id++
            $messages += '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":' + $line.Replace('"examples/','"') + '}'
        }
    }
    if ($id -ne 57) { throw 'Incomplete design examples' }
    # Exercise the published walkthrough, pinned to actual exchange bytes.
    $agentDoc = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/docs/Agent.md"
    $retryMessages = @(
        $messages[0]
        $messages[1]
        '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"eval","arguments":{"base_revision":0,"file":"incremental-base.iforge","set":{"width":88},"cache":"occupied-cache","bundle":"occupied-bundle","out":["missing-dir/out.step","saved-delivery.iforge"]}}}'
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"export","arguments":{"base_revision":1,"paths":["retry.step"],"bundle":"retry-bundle","no_overwrite":true}}}'
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"retry.step","query":{"kind":"export","compare":{}}}}}'
        '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"export"}}}'
        '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"eval","arguments":{"base_revision":0,"set":{"width":88}}}}'
        '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"export","arguments":{"base_revision":1,"paths":["retry.step"],"no_overwrite":true}}}'
        '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"width":99,"width":100}}}}'
        '{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"inspect","arguments":{}}}'
    )
    $retryReplies = @($retryMessages | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    $failure = $retryReplies[1].result
    $retry = $retryReplies[2].result.structuredContent
    $readback = $retryReplies[3].result.structuredContent
    if ($LASTEXITCODE -or $retryReplies.Count -ne 9 -or !$failure.isError -or
        $retryReplies[5].result.structuredContent.error.code -ne 'E_REVISION' -or
        $retryReplies[6].result.structuredContent.error.code -ne 'E_EXPORT' -or $retryReplies[7].error.code -ne -32600 -or
        $retryReplies[8].result.structuredContent.revision -ne 1 -or $retryReplies[8].result.structuredContent.params.width -ne 88 -or
        $readback.provenance.status -ne 'current_revision' -or $readback.verification_scope -ne 'summary' -or
        $retryReplies[3].result.content[0].text -notmatch 'interface positions.*unchecked' -or
        $retryReplies[4].result.structuredContent.spec -notmatch 'no_overwrite' -or
        $retryReplies[4].result.structuredContent.spec -notmatch 'delivery_failures' -or
        $retryReplies[4].result.structuredContent.spec -notmatch 'evidence_match' -or
        $failure.content[0].text -notmatch 'failed cache' -or $failure.content[0].text -notmatch 'failed bundle' -or
        $retry.revision -ne 1 -or $retry.state_changed -or $retry.error -or !$retry.bundle.verified -or
        ($retry.exports -join ',') -ne 'retry.step' -or !$readback.verified -or $readback.revision -ne 1) {
        throw 'MCP retry did not preserve the committed revision'
    }
    Test-PartialDelivery $failure.structuredContent
    Write-Host 'PASS MCP partial delivery: independent failures and export retry without a new revision'
    $proof = [regex]::Match($agentDoc, '(?ms)^<!-- exchange-evidence -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$proof.Success) { throw 'Missing MCP exchange evidence example' }
    $proofMessages = @($messages[0],$messages[1])
    $seq = 1
    foreach ($line in ($proof.Groups[1].Value.Trim() -split '\r?\n')) {
        $call = $line | ConvertFrom-Json
        if ($call.name -notin 'eval','inspect' -or ($call.arguments.file -and $call.arguments.file -notin 'old.step','changed.brep') -or
            ($call.arguments.out | Where-Object { $_ -and $_ -notin 'old.step','changed.brep' })) { throw 'Unexpected evidence request' }
        $seq++
        $proofMessages += '{"jsonrpc":"2.0","id":' + $seq + ',"method":"tools/call","params":' + $line + '}'
    }
    $checked = @($proofMessages | & $exe mcp | ForEach-Object { ($_ | ConvertFrom-Json).result })
    if ($LASTEXITCODE -or $checked.Count -ne 5 -or ($checked.isError -contains $true) -or
        $checked[3].structuredContent.provenance.status -ne 'stale_revision' -or $checked[4].structuredContent.provenance.status -ne 'current_revision' -or
        $checked[3].content[0].text -notmatch 'evidence_match=false' -or $checked[4].structuredContent.revision -ne 2) { throw 'MCP evidence scope or revision mismatch' }
    Test-ExchangeEvidence $checked[3].structuredContent $false
    Test-ExchangeEvidence $checked[4].structuredContent $true
    Write-Host 'PASS MCP material and interface checks on stale STEP and fresh BREP'
    $acceptance = '{"name":"inspect","arguments":{"query":{"kind":"acceptance","checks":[{"id":"seat","type":"contact","a":"base","b":"pin_a"},{"id":"lifted_gap","type":"clearance","a":"base","b":"pin_b","minimum":0.1}]}}}'
    $trial = [regex]::Match($agentDoc, '(?m)^\{"name":"inspect","arguments":\{"query":\{"kind":"trial",.+$').Value.Trim()
    if (!$agentDoc.Contains($acceptance) -or !$trial) { throw 'Missing acceptance or trial walkthrough' }
    $poseMessages = @(
        $messages[0]
        $messages[1]
        '{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"eval","arguments":{"file":"fixture.iforge"}}}'
        ('{"jsonrpc":"2.0","id":3,"method":"tools/call","params":' + $trial + '}')
        ('{"jsonrpc":"2.0","id":4,"method":"tools/call","params":' + $acceptance + '}')
        '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"eval","arguments":{"base_revision":1,"set":{"lift":6}}}}'
        ('{"jsonrpc":"2.0","id":6,"method":"tools/call","params":' + $acceptance + '}')
        '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"validation"}}}'
    )
    $poseReplies = @($poseMessages | & $exe mcp | ForEach-Object { ($_ | ConvertFrom-Json).result })
    $rest = $poseReplies[3].structuredContent
    $lifted = $poseReplies[5].structuredContent
    if ($LASTEXITCODE -or $poseReplies.Count -ne 7 -or ($poseReplies.isError -contains $true) -or $rest.status -ne 'violation' -or
        $rest.violations -ne 1 -or $rest.revision -ne 1 -or $rest.results[1].evidence.state -ne 'contact' -or
        $lifted.status -ne 'pass' -or $lifted.passed -ne 2 -or $lifted.revision -ne 2 -or
        $poseReplies[2].content[0].text -notmatch 'base_revision=1' -or
        $poseReplies[6].structuredContent.spec -notmatch '"kind":"trial"' -or
        $poseReplies[6].structuredContent.spec -notmatch '"kind":"acceptance"') { throw 'Named MCP acceptance failed' }
    Test-ParameterTrial $poseReplies[2].structuredContent
    Write-Host 'PASS MCP read-only parameter trials, original pose and explicit edit with acceptance'
    # A new process gives the documented revision numbers an independent baseline.
    $editCase = [regex]::Match($agentDoc, '(?ms)^<!-- incremental-checks -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$editCase.Success) { throw 'Missing incremental MCP example' }
    $discovery = @($messages[0],$messages[1],'{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"parameters"}}}')
    $specReply = @($discovery | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    $info = $specReply[1].result.structuredContent
    if ($LASTEXITCODE -or $info.revision -ne 0 -or $info.spec -notmatch 'base_revision' -or $info.spec -notmatch 'next_offset' -or
        $info.spec -notmatch 'tx checkpoint' -or $info.spec -match 'SKILL.md') { throw 'Missing standalone MCP edit guide' }
    $discovery = @($messages[0],$messages[1],'{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"reconstruction"}}}')
    $helpReplies = @($discovery | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    $helpInfo = $helpReplies[1].result.structuredContent
    if ($LASTEXITCODE -or $helpInfo.revision -ne 0 -or $helpInfo.spec -notmatch 'LOD 3' -or
        $helpInfo.spec -match 'SKILL.md|--preview') { throw 'Missing independent reconstruction guide' }
    $trial = @($messages[0],$messages[1],'{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"eval","arguments":{"file":"fixture.iforge"}}}')
    $seq = 2
    foreach ($line in ($helpInfo.spec -split '\r?\n' | Where-Object { $_ -match '^\{"name":' })) {
        $call = $line | ConvertFrom-Json
        $a = $call.arguments
        if ($call.name -notin 'eval','inspect','tx','export' -or $a.out -or $a.code -or $a.file -or $a.cache -or $a.bundle -or
            ($call.name -eq 'export' -and ($a.paths -join ',') -notin 'oblique.png','top.png')) { throw 'Unexpected reconstruction example' }
        $seq++
        $trial += '{"jsonrpc":"2.0","id":' + $seq + ',"method":"tools/call","params":' + $line + '}'
    }
    $review = @($trial | & $exe mcp | ForEach-Object { ($_ | ConvertFrom-Json).result })
    if ($LASTEXITCODE -or $review.Count -ne 10 -or $review.isError -contains $true -or
        $review[2].content[1].data -notlike 'iVBOR*' -or $review[3].content[1].data -notlike 'iVBOR*' -or
        $review[2].content[1].data -eq $review[3].content[1].data -or
        $review[4].structuredContent.state -ne 'contact' -or $review[7].structuredContent.state -ne 'separated' -or
        $review[9].structuredContent.state -ne 'contact' -or $review[9].structuredContent.params.lift -ne 0) { throw 'MCP reconstruction trial failed' }
    Write-Host 'PASS reconstruction: MCP inline views, changed contact and rollback'
    $batch = @($messages[0],$messages[1])
    $seq = 1
    foreach ($line in ($editCase.Groups[1].Value.Trim() -split '\r?\n')) {
        $call = $line | ConvertFrom-Json
        $a = $call.arguments
        if ($call.name -notin 'eval','inspect','tx','export' -or $a.out -or $a.code -or $a.bundle -or $a.cache -or
            ($a.file -and $a.file -notin 'examples/incremental-base.iforge','examples/fixture.iforge') -or
            ($call.name -eq 'export' -and ($a.paths -join ',') -ne 'edited.iforge,edited.step,edited.brep')) {
            throw 'Unexpected incremental example request'
        }
        $seq++
        $batch += '{"jsonrpc":"2.0","id":' + $seq + ',"method":"tools/call","params":' + $line.Replace('"examples/','"') + '}'
    }
    $batchReplies = @($batch | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    if ($LASTEXITCODE -or $seq -ne 16 -or $batchReplies.Count -ne $seq) { throw 'Incomplete incremental MCP session' }
    $revs = @(0,1,1,2,2,2,2,3,4,4,5,6,6,7,8,9)
    $edits = @{}
    for ($n=1; $n -lt $seq; $n++) {
        $msg = $batchReplies[$n]
        $edits[$n] = $msg.result.structuredContent
        if ($msg.error -or $msg.id -ne ($n+1) -or $edits[$n].revision -ne $revs[$n] -or
            $msg.result.isError -ne ($n -in 4,6)) { throw "Unexpected patch response $n : $($msg.result.content[0].text)" }
    }
    if ($edits[4].error.code -ne 'E_REVISION' -or $edits[4].state_changed -ne $false -or
        $edits[5].source -notmatch 'hole\(d=bore' -or $edits[6].state_changed -ne $false -or
        $edits[6].edit.patch_line -ne 2 -or $edits[6].edit.source_line -ne 4 -or
        $edits[7].parts.unwanted -or $edits[8].parts.lid.size[0] -ne 100 -or $edits[9].exports.Count -ne 3 -or
        $edits[12].source -match 'hole' -or ($edits[14].rebuilt -join ',') -ne 'dowel' -or
        $edits[14].unchanged -ne 1 -or $edits[14].validation.base -or !$edits[14].validation.pin_a -or
        $edits[14].parts.pin_b.change -ne 'definition_rebuilt' -or $edits[15].rebuilt.Count -ne 0 -or
        ($edits[15].assembly.changed_instances -join ',') -ne 'pin_b') { throw 'Incremental recovery/occurrence mismatch' }
    $saved = Get-Content -Raw -Encoding UTF8 -LiteralPath 'edited.iforge'
    $cold = Invoke-ForgeCheck @('eval','edited.iforge','--set','width=117','--set','depth=60','--set','bore=10')
    if ($saved -match 'extend |unwanted' -or $saved -notmatch '# mounting face' -or
        $cold.parts.plate.size[0] -ne 117 -or $cold.parts.lid.size[0] -ne 117 -or $cold.parts.lid.size[2] -ne 6) {
        throw 'Saved source lost comments, atomicity or hidden parameter dependencies'
    }
    foreach ($file in 'edited.step','edited.brep') {
        $readback = Invoke-ForgeCheck @('inspect',$file,'--against','edited.iforge')
        if (!$readback.verified -or $readback.solids -ne 2) { throw "Invalid patch delivery: $file" }
    }
    Write-Host 'PASS incremental MCP: conflicts, recovery, shared occurrences, cold edits, STEP/BREP'

    # Independent function session. Read the shipped source itself, not a CLI save or state.
    $springCode = Get-Content -LiteralPath "$Package/examples/function-spring.iforge" -Raw -Encoding UTF8
    $springCalls = @(
        @{name='inspect';arguments=@{topic='profiles'}}
        @{name='eval';arguments=@{code=$springCode}}
        @{name='eval';arguments=@{set=@{pitch=7}}}
        @{name='eval';arguments=@{set=@{turns=0}}}
        @{name='inspect';arguments=@{query=@{kind='path';name='route';min_radius=5}}}
        @{name='export';arguments=@{paths=@('function-edit.step','function-edit.brep')}}
        @{name='inspect';arguments=@{file='function-edit.step';query=@{kind='export';compare=@{}}}}
        @{name='inspect';arguments=@{file='function-edit.brep';query=@{kind='export';compare=@{}}}}
    )
    $functionBatch = @($messages[0],$messages[1])
    foreach ($call in $springCalls) {
        $functionBatch += (@{jsonrpc='2.0';method='tools/call';id=$functionBatch.Count;params=$call} | ConvertTo-Json -Depth 10 -Compress)
    }
    $functionReplies = @($functionBatch | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    if ($LASTEXITCODE -or $functionReplies.Count -ne 9) { throw 'Incomplete function session' }
    foreach ($n in 1..8) {
        $reply = $functionReplies[$n]
        if ($reply.id -ne ($n+1) -or $reply.error -or $reply.result.isError -ne ($n -eq 4)) { throw "Unexpected function reply $n : $($reply.result.content[0].text)" }
    }
    $route = $functionReplies[5].result.structuredContent
    if ($functionReplies[1].result.structuredContent.spec -notmatch 'surface\(wall' -or
        $functionReplies[2].result.structuredContent.validation.cam.fits[0].kind -ne 'profile' -or
        $functionReplies[3].result.structuredContent.validation.post.fits[0].kind -ne 'surface' -or
        $functionReplies[4].result.structuredContent.state_changed -ne $false -or $route.revision -ne 2 -or
        $route.segments[0].type -ne 'spline' -or $route.unresolved_segments.Count -ne 1 -or
        [math]::Abs($route.segments[0].end[2]-16) -gt 1e-6 -or
        !$functionReplies[7].result.structuredContent.verified -or !$functionReplies[8].result.structuredContent.verified) {
        throw 'Function geometry: discovery, replay, rollback or delivery mismatch'
    }
    Write-Host 'PASS function geometry: MCP discovery, fit evidence, rollback and STEP/BREP'

    $referenceCase = [regex]::Match($agentDoc, '(?ms)^<!-- reference-checks -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$referenceGuide -or !$referenceCase.Success) { throw 'Missing reference guide or walkthrough' }
    $stepHash = (Get-FileHash -Algorithm SHA256 -LiteralPath 'plate.step').Hash.ToLowerInvariant()
    $brepHash = (Get-FileHash -Algorithm SHA256 -LiteralPath 'plate.brep').Hash.ToLowerInvariant()
    $messages += '{"jsonrpc":"2.0","id":58,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"reference"}}}'
    $id = 58
    foreach ($line in ($referenceCase.Groups[1].Value.Trim() -split '\r?\n')) {
        $request = $line.Replace('<step-sha256>', $stepHash).Replace('<brep-sha256>', $brepHash)
        $call = $request | ConvertFrom-Json
        if ($call.name -ne 'inspect' -or $call.arguments.query.kind -notin 'reference','compare') { throw 'Unexpected reference example request' }
        $id++
        $messages += '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":' + $request + '}'
    }
    if ($id -ne 61) { throw 'Incomplete reference example' }
    $pathCase = [regex]::Match($agentDoc, '(?ms)^<!-- path-checks -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$pathsGuide -or !$pathCase.Success) { throw 'Missing paths guide or walkthrough' }
    $messages += '{"jsonrpc":"2.0","id":62,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"paths"}}}'
    $id = 62
    foreach ($line in ($pathCase.Groups[1].Value.Trim() -split '\r?\n')) {
        $call = $line | ConvertFrom-Json
        if ($call.name -notin 'eval','inspect' -or $call.arguments.out -or $call.arguments.code -or
            ($call.arguments.file -and $call.arguments.file -ne 'examples/clearance-route.iforge') -or
            ($call.name -eq 'inspect' -and $call.arguments.query.kind -notin 'path','reach')) { throw 'Unexpected path example request' }
        $id++
        $messages += '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":' + $line.Replace('"examples/','"') + '}'
    }
    if ($id -ne 69) { throw 'Incomplete path example' }
    $delivery = [regex]::Match($agentDoc, '(?ms)^<!-- delivery-checks -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$delivery.Success) { throw 'Missing delivery walkthrough' }
    foreach ($line in ($delivery.Groups[1].Value.Trim() -split '\r?\n')) {
        $call = $line | ConvertFrom-Json
        $a = $call.arguments
        if ($call.name -notin 'eval','inspect','export' -or $a.code -or
            ($a.file -and $a.file -notin 'examples/plate.iforge','delivery.stl','delivery.step','delivery-v2.brep') -or
            ($call.name -eq 'inspect' -and $a.query.kind -ne 'export')) { throw 'Unexpected delivery walkthrough request' }
        foreach ($path in (@($a.out) + @($a.paths))) {
            if ($path -and $path -notin 'delivery.stl','delivery.step','delivery-v2.iforge','delivery-v2.brep') { throw 'Unexpected delivery output' }
        }
        $id++
        $messages += '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":' + $line.Replace('"examples/','"') + '}'
    }
    if ($id -ne 76) { throw 'Incomplete delivery example' }
    $viewCase = [regex]::Match($agentDoc, '(?ms)^<!-- view-checks -->\r?\n```jsonl\r?\n(.*?)^```')
    if (!$viewCase.Success) { throw 'Missing view walkthrough' }
    $messages += '{"jsonrpc":"2.0","id":77,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"views"}}}'
    $id = 77
    foreach ($line in ($viewCase.Groups[1].Value.Trim() -split '\r?\n')) {
        $call = $line | ConvertFrom-Json
        $a = $call.arguments
        if ($call.name -notin 'eval','inspect','export' -or $a.code -or ($a.file -and $a.file -ne 'examples/fixture.iforge') -or
            ($call.name -eq 'inspect' -and $a.query.kind -ne 'assembly')) { throw 'Unexpected preview request' }
        foreach ($path in (@($a.out) + @($a.paths))) {
            if ($path -and $path -notin 'pose-a.png','pose-b.png','cutaway.png','handoff.fscene') { throw 'Unexpected preview output' }
        }
        $id++
        $messages += '{"jsonrpc":"2.0","id":' + $id + ',"method":"tools/call","params":' + $line.Replace('"examples/','"') + '}'
    }
    if ($id -ne 81) { throw 'Incomplete view example' }
    $messages += @(
        '{"jsonrpc":"2.0","id":82,"method":"tools/call","params":{"name":"inspect","arguments":{"topic":"assets"}}}'
        '{"jsonrpc":"2.0","id":83,"method":"tools/call","params":{"name":"eval","arguments":{"file":"paired-units.iforge"}}}'
        '{"jsonrpc":"2.0","id":84,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"assets"}}}}'
        '{"jsonrpc":"2.0","id":85,"method":"tools/call","params":{"name":"inspect","arguments":{"query":{"kind":"bom"},"selection":["left_unit","right_unit/post"]}}}'
        '{"jsonrpc":"2.0","id":86,"method":"tools/call","params":{"name":"export","arguments":{"paths":["assembly-tree.fscene","assembly-tree.step"],"selection":["left_unit","right_unit/post"]}}}'
        '{"jsonrpc":"2.0","id":87,"method":"tools/call","params":{"name":"inspect","arguments":{"file":"assembly-tree.step","query":{"kind":"export","compare":{"selection":["left_unit","right_unit/post"]}}}}}'
    )
    $replies = @($messages | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    # notifications/initialized has no id and must not produce a reply.
    $expected = @($messages | Where-Object { $null -ne ($_ | ConvertFrom-Json).id }).Count
    if ($LASTEXITCODE -or $replies.Count -ne $expected) { throw "MCP transport failure: expected $expected replies, got $($replies.Count)" }
    for ($i=0; $i -lt $replies.Count; $i++) {
        $reply = $replies[$i]
        if ($reply.id -ne $i+1 -or $reply.error -or ($reply.result.isError -and $reply.id -ne 6)) { throw "MCP request $($i+1) failed" }
    }
    $guide,$mixed,$locked,$bill,$selection,$exchange = 81..86 | ForEach-Object { $replies[$_].result.structuredContent }
    $tree = Get-Content -Raw -Encoding UTF8 -LiteralPath assembly-tree.fscene | ConvertFrom-Json
    if ($guide.spec -notmatch 'asset_diff' -or !$mixed.valid -or $locked.assets.unit.file_status -ne 'pinned' -or $bill.quantity -ne 3 -or
        $selection.exports.Count -ne 2 -or !$exchange.verified -or $tree.schema -ne 'fanshape.render_scene.v2' -or $tree.objects.Count -ne 3 -or
        !$tree.groups_to_world.left_unit) { throw 'Packaged asset workflow failed' }
    Write-Host 'PASS locked projects, layout, migration, BOM and selective STEP/scene through CLI and MCP'
    if ($replies[0].result.serverInfo.version -cne $manifest.version) { throw 'MCP version disagrees with package manifest' }
    $schema = $replies[1].result.tools[0].inputSchema.properties
    $inspectQuery = $replies[1].result.tools[1].inputSchema.properties.query
    if ('interference' -notin $inspectQuery.properties.kind.enum -or 'kind' -notin $inspectQuery.required -or
        $inspectQuery.description -notmatch '"a":"base"' -or $schema.no_overwrite.type -ne 'boolean' -or
        $replies[1].result.tools[3].inputSchema.properties.base_revision.type -ne 'integer') { throw 'Missing argument guidance' }
    if ($schema.patch.type -ne 'string' -or $schema.base_revision.type -ne 'integer') { throw 'Missing MCP patch schema' }
    if ($replies[1].result.tools.Count -ne 4 -or $replies[2].result.content[1].data -notlike 'iVBOR*') { throw 'MCP tools or inline preview missing' }
    if (!$replies[5].result.isError -or $replies[5].result.structuredContent.state_changed -or $replies[6].result.structuredContent.params.width -ne 180) { throw 'Failed edit changed state' }
    if ((Get-FileHash -LiteralPath 'rpc.iforge').Hash -ne (Get-FileHash -LiteralPath 'plate.iforge').Hash) { throw 'Checkpoint restoration failed' }
    $pattern = $replies[9].result.structuredContent.features[0]
    $graph = $replies[10].result.structuredContent
    if ($pattern.kind -ne 'circular' -or [math]::Abs($pattern.pcd-76) -gt 0.001 -or $pattern.members.Count -ne 6) { throw 'STEP pattern inspection failed' }
    if ($graph.adjacency.Count -ne 1 -or !$graph.edges.Count -or $graph.revision -ne $replies[7].result.structuredContent.revision) { throw 'Adjacency or revision mismatch' }
    $draft = $replies[11].result.structuredContent
    if (!$draft.ready -or $draft.dof -ne 0 -or $draft.rigid_groups.Count -ne 1 -or $draft.revision -ne $graph.revision -or
        [math]::Abs($draft.curves.rim.length-48) -gt 1e-6) { throw 'Arc length or rigid sketch inspection failed' }
    foreach ($i in 12,14) {
        $rim = $replies[$i].result.structuredContent
        $caps = $replies[$i+1].result.structuredContent
        if ($rim.count -ne 1 -or $caps.count -ne 2 -or $caps.revision -ne $draft.revision) { throw 'Shell/loft exchange or revision mismatch' }
    }
    $placed = $replies[16].result.structuredContent
    $lifted = $replies[17].result.structuredContent
    $poses = $replies[18].result.structuredContent
    if ($placed.rebuilt.Count -ne 2 -or $placed.assembly.instances -ne 3 -or $lifted.rebuilt.Count -ne 0 -or
        $lifted.assembly.changed_instances.Count -ne 1 -or $lifted.assembly.changed_instances[0] -ne 'pin_b' -or
        $poses.dof -ne 2 -or $poses.drift_dof -ne 0 -or $poses.revision -ne $lifted.revision -or
        [math]::Abs($poses.instances.pin_b.pose.origin[2]-3) -gt 0.001) { throw 'Static assembly solve or reuse failed' }
    $colors = @($poses.instances.PSObject.Properties | ForEach-Object { $_.Value.color_rgb -join ',' } | Sort-Object -Unique)
    $styled = Get-Content -LiteralPath 'fixture.step' -Encoding UTF8 -Raw
    if ($colors.Count -ne 3 -or [regex]::Matches($styled, 'COLOUR_RGB\(').Count -ne 3 -or
        [regex]::Matches($styled, 'STYLED_ITEM\(').Count -ne 3) { throw 'Missing distinct assembly styles' }
    foreach ($name in 'base','pin_a','pin_b') {
        if (!$styled.Contains("PRODUCT('$name',")) { throw "Missing STEP instance $name" }
    }
    foreach ($i in 19,20) {
        if ($replies[$i].result.structuredContent.asset.solids -ne 3) { throw 'Assembly exchange duplicated or lost an instance' }
    }
    $slot = $replies[21].result.structuredContent
    $heads = $replies[22].result.structuredContent
    $shoulders = $replies[23].result.structuredContent
    if ($slot.total -ne 1 -or $slot.counts.pocket -ne 1 -or $slot.counts.pattern -ne 2 -or
        [math]::Abs($slot.features[0].length-32) -gt 0.001 -or $slot.features[0].evidence.contour.Count -ne 4 -or
        $heads.total -ne 3 -or $heads.next_offset -ne 1 -or [math]::Abs($heads.features[0].angle_deg-82) -gt 0.001 -or
        $shoulders.total -ne 2 -or [math]::Abs($shoulders.features[0].height-5) -gt 0.001 -or
        $slot.revision -ne $lifted.revision -or $heads.revision -ne $lifted.revision -or
        $shoulders.revision -ne $lifted.revision) { throw 'Machined feature readback or revision mismatch' }
    $edit = $replies[25].result.structuredContent
    $profile = $replies[26].result.structuredContent
    $moved = $replies[27].result.structuredContent
    if ($edit.sketch_solve.cover.reused_components -lt 1 -or $edit.sketch_solve.cover.solved_components -lt 1 -or
        !$profile.ready -or !$profile.curves.port.projected -or $profile.revision -ne $edit.revision -or
        [math]::Abs($profile.curves.flow.radius-7) -gt 0.001 -or [math]::Abs($profile.points.b.xy[0]-24) -gt 0.001 -or
        $moved.sketch_solve.cover.solved_components -ne 0 -or $moved.sketch_solve.cover.reused_components -lt 1) {
        throw 'Associative projection or sketch component reuse failed'
    }
    $aperture = $replies[29].result.structuredContent
    $outline = $replies[30].result.structuredContent
    $net = 7 * [math]::PI * (42*26 - 12*6 - 25)
    if (!$outline.ready -or !$outline.curves.ref.projected -or $outline.revision -ne $aperture.revision -or
        $outline.curves.ref.kind -ne 'ellipse' -or [math]::Abs($outline.curves.window.minor_radius-6) -gt 0.001 -or
        [math]::Abs($aperture.parts.plate.volume/$net-1) -gt 1e-6) { throw 'Elliptic aperture edit failed' }
    foreach ($i in 31,32) {
        $lug = $replies[$i].result.structuredContent
        $arcs = @($lug.edges | Where-Object { $_.kind -eq 'ellipse' -and
            [math]::Abs($_.major_radius-28) -lt 0.001 -and [math]::Abs($_.minor_radius-18) -lt 0.001 -and
            [math]::Abs($_.sweep_param_deg-180) -lt 1e-6 })
        if ($arcs.Count -ne 2 -or $lug.revision -ne $aperture.revision) { throw 'Elliptic edge readback failed' }
    }
    $sweep = $replies[34].result.structuredContent
    $lever = $replies[35].result.structuredContent
    if ($sweep.revision -ne $replies[33].result.structuredContent.revision -or $sweep.revision -ne $lever.revision -or
        $sweep.first_issue.index -ne 5 -or $sweep.counts.penetrating -ne 3 -or $sweep.counts.separated -ne 6 -or
        ($sweep.color_rgb.arm -join ',') -ne ($lever.instances.arm.color_rgb -join ',') -or
        [math]::Abs($lever.mates.hinge.joint.coordinates.angle.value-26) -gt 1e-6) { throw 'Revolute motion or read-only pose mismatch' }
    $slide = $replies[37].result.structuredContent
    if ($slide.revision -ne $replies[36].result.structuredContent.revision -or $slide.frames[2].state -ne 'contact' -or
        $slide.frames[3].state -ne 'penetrating' -or $slide.frames[5].error.code -ne 'E_JOINT_LIMIT' -or
        $slide.frames[5].poses -or $slide.frames[5].interference) { throw 'Prismatic contact or limit mismatch' }
    # Compare the solved tip with the actual end face, not just the requested placement.
    $pin = $replies[38].result.structuredContent
    $tip = $replies[39].result.structuredContent.entries.pin_tip
    $basePoint = $replies[40].result.structuredContent.points.center.solved_world
    $cap = $replies[41].result.structuredContent.faces[0].centroid
    if ($pin.params.pin_length -ne 11 -or $pin.datum_warnings -or $tip.projection.status -ne 'solved_pose_times_local' -or
        $tip.world_frame.origin.Count -ne 3 -or $basePoint.Count -ne 3 -or $cap.Count -ne 3) { throw 'Missing pin projections' }
    foreach ($axis in 0,1,2) {
        if ([math]::Abs($tip.world_frame.origin[$axis] - $cap[$axis]) -gt 1e-6 -or
            [math]::Abs($basePoint[$axis] + $pin.params.pin_length * $tip.world_frame.normal[$axis] - $cap[$axis]) -gt 1e-6) { throw 'Pin projections disagree with end face' }
    }
    $interfaces = $replies[43].result.structuredContent
    if ($interfaces.revision -ne $replies[42].result.structuredContent.revision -or $interfaces.total -ne 1 -or
        $interfaces.entries[0].owner -ne 'housing' -or !$interfaces.entries[0].forge_script -or
        [math]::Abs($interfaces.entries[0].evidence.radius_mm - 6) -gt 1e-6) { throw 'Edited bore interface mismatch' }
    $topicReply = $replies[44].result.structuredContent
    if ($topicReply.spec.Replace("`r`n","`n") -cne $designGuide -or $topicReply.revision -ne $interfaces.revision) {
        throw 'CLI and MCP design guidance must agree without changing the revision'
    }
    foreach ($i in 45,48) {
        $model = $replies[$i].result.structuredContent
        $walls = $replies[$i+1].result.structuredContent
        $pair = $replies[$i+2].result.structuredContent
        $x = if ($i -eq 45) { 22 } else { 24 }
        $r = if ($i -eq 45) { 6 } else { 7 }
        $holes = @($walls.faces | Where-Object { [math]::Abs($_.radius-3.15) -lt 1e-6 } | Sort-Object { $_.centroid[0] })
        $port = @($walls.faces | Where-Object { [math]::Abs($_.radius-$r) -lt 1e-6 })
        if (!$model.valid -or $walls.revision -ne $model.revision -or $pair.revision -ne $model.revision -or
            $holes.Count -ne 2 -or [math]::Abs($holes[0].centroid[0]+$x) -gt 0.001 -or
            [math]::Abs($holes[1].centroid[0]-$x) -gt 0.001 -or $port.Count -ne 1 -or
            $pair.state -ne 'separated' -or [math]::Abs($pair.distance-8) -gt 0.001) { throw 'Changed interface failed recheck' }
    }
    foreach ($i in 51,53,55) {
        $model = $replies[$i].result.structuredContent
        $pathCheck = $replies[$i+1].result.structuredContent
        if (!$model.valid -or $pathCheck.revision -ne $model.revision -or $pathCheck.frames.Count -ne 7 -or
            $pathCheck.frames[0].state -ne 'separated' -or $pathCheck.frames[6].state -ne 'separated') {
            throw 'Travel endpoints or revision mismatch'
        }
        if ($i -eq 53) {
            if ($pathCheck.first_issue.index -ne 3 -or $pathCheck.frames[3].state -ne 'penetrating') { throw 'Missed intermediate obstruction' }
        } else {
            $minimum = ($pathCheck.frames | ForEach-Object { $_.interference[0].distance } | Measure-Object -Minimum).Minimum
            if ($pathCheck.counts.separated -ne 7 -or [math]::Abs($minimum-2) -gt 0.001) { throw 'Travel gap mismatch' }
        }
    }
    $revision = $replies[56].result.structuredContent.revision
    foreach ($i in 57..60) {
        if ($replies[$i].result.structuredContent.revision -ne $revision) { throw 'Reference inspection changed the revision' }
    }
    if ($replies[57].result.structuredContent.spec -notmatch '"kind":"reference"' -or $replies[57].result.structuredContent.spec -notmatch '"kind":"compare"') { throw 'Reference topic mismatch' }
    $page = $replies[58].result.structuredContent
    if ($page.asset.sha256 -cne $stepHash -or $page.aggregate_verified -ne $false -or $page.members[0].status -ne 'verified' -or
        $page.members[0].detail.count -ne 4) { throw 'Reference member inspection mismatch' }
    foreach ($i in 59,60) {
        $comparison = $replies[$i].result.structuredContent
        $pair = $comparison.pairs[0]
        if ($comparison.unresolved -ne 0 -or $comparison.objects[1].source.sha256 -cne $brepHash -or
            $pair.state -ne 'separated' -or $pair.closest.Count -ne 2 -or $pair.meets_clearance -ne ($i -eq 59) -or
            [math]::Abs($pair.distance - (61-$i)) -gt 1e-6) { throw 'Pinned STEP/BREP clearance mismatch' }
    }
    Write-Host 'PASS reference member and cross-file clearance recheck'
    $guideReply = $replies[61].result.structuredContent
    if ($guideReply.spec -notmatch '"kind":"path"' -or $guideReply.spec -notmatch '"kind":"reach"' -or $guideReply.revision -ne $revision) { throw 'Paths topic mismatch' }
    $route = $replies[63].result.structuredContent
    if ($route.envelope.kind -ne 'centerline_bbox' -or $route.frames.Count -ne 4 -or
        $route.revision -ne $replies[62].result.structuredContent.revision -or
        [math]::Abs($route.length - (20+5*[math]::PI)) -gt 1e-6) { throw 'Analytic path mismatch' }
    foreach ($i in 64,67) {
        $swept = $replies[$i].result.structuredContent
        $travel = $replies[$i+1].result.structuredContent
        $rev = $replies[$i-1].result.structuredContent.revision
        if ($swept.revision -ne $rev -or $travel.revision -ne $rev -or $swept.frames.Count -ne 5 -or
            $swept.frames[0].frame.u[2] -ne 1 -or $swept.pairs[0].meets_clearance -ne $true -or
            $travel.continuous_verified -ne $false -or $travel.unresolved -ne 0 -or $travel.frames.Count -ne 7 -or
            $travel.frames[0].state -ne 'clear' -or $travel.frames[6].state -ne 'clear') { throw 'Path evidence or revision mismatch' }
        if ($i -eq 64) {
            if ($swept.failed_segments[0] -ne 1 -or [math]::Abs($swept.pairs[0].distance-2) -gt 1e-6 -or
                $travel.first_issue.index -ne 3 -or $travel.first_issue.pair.state -ne 'penetrating') { throw 'Missed path violation' }
        } elseif ($swept.failed_segments.Count -ne 0 -or $swept.unresolved_segments.Count -ne 0 -or
            [math]::Abs($swept.min_radius-14) -gt 1e-6 -or [math]::Abs($swept.pairs[0].distance-6) -gt 1e-6 -or
            $travel.failed -ne 0 -or [math]::Abs($travel.min_measured_clearance-2) -gt 1e-6) { throw 'Path edit recheck failed' }
    }
    Write-Host 'PASS analytic bends, sweep clearance and temporary motion before/after edits'
    $built, $mesh, $exact, $edit, $old, $saved, $fresh = 69..75 | ForEach-Object { $replies[$_].result.structuredContent }
    if (!$built.profile.definitions.plate -or $built.profile.outputs.Count -ne 2 -or
        $null -eq $built.profile.outputs[1].triangulation_ms -or !$mesh.verified -or !$exact.checks.source_match -or
        $mesh.revision -ne $built.revision -or $exact.revision -ne $built.revision -or
        $edit.profile.definitions.plate.reason -ne 'expression_changed' -or $edit.profile.definitions.plate.reused_features -lt 1 -or
        $edit.revision -ne $built.revision+1 -or $old.revision -ne $edit.revision -or $old.status -ne 'failed' -or
        $old.verified -ne $false -or $old.checks.source_match -ne $false -or !$old.checks.exact_geometry -or
        $old.provenance.status -ne 'stale_revision' -or !$old.provenance.digest_match -or
        $fresh.provenance.status -ne 'current_revision' -or !$fresh.checks.summary_match -or
        $old.asset.sha256 -ne $exact.asset.sha256 -or $saved.revision -ne $edit.revision -or !$saved.profile.outputs[1].written -or
        !$fresh.verified -or !$fresh.checks.source_match -or $fresh.revision -ne $edit.revision) { throw 'Delivery verification or profiling mismatch' }
    Write-Host 'PASS profiled edit, stale exchange detection and re-export'
    if ($replies[76].result.structuredContent.spec -notmatch '"preview"' -or $replies[76].result.structuredContent.spec -notmatch 'clip:') { throw 'View topic mismatch' }
    $poseA, $poseB, $cutaway, $solved = 77..80 | ForEach-Object { $replies[$_].result.structuredContent }
    $handoff = Get-Content -Raw -Encoding UTF8 -LiteralPath handoff.fscene | ConvertFrom-Json
    $pin = $handoff.objects[2]
    if ($poseB.revision -ne $poseA.revision+1 -or $cutaway.revision -ne $poseB.revision -or $solved.revision -ne $poseB.revision -or
        $handoff.schema -cne 'fanshape.render_scene.v1' -or $handoff.geometry_space -ne 'world' -or $handoff.relationships.Count -ne 5 -or
        $pin.name -ne 'pin_b' -or $pin.definition -ne 'dowel' -or !$pin.triangles.Count -or
        [math]::Abs($pin.object_to_world.origin[2]-6) -gt 1e-6 -or [math]::Abs($solved.instances.pin_b.pose.origin[2]-6) -gt 1e-6 -or
        @((Get-FileHash -LiteralPath 'pose-a.png','pose-b.png','cutaway.png').Hash | Sort-Object -Unique).Count -ne 3) { throw 'Keyframe or scene mismatch' }
    Write-Host 'PASS fixed-scale PNG keyframes, clip and scene'
    Write-Host "PASS $($manifest.kind): $($manifest.files.Count) checksums, spec, doctor, $($examples.Count) examples, parameter replay, MCP. Output $work"
} finally {
    foreach ($key in $oldEnvironment.Keys) { [Environment]::SetEnvironmentVariable($key, $oldEnvironment[$key]) }
    Pop-Location
}
