# Offline Skill smoke check. Works from an unrelated, writable working directory.
param([Parameter(Mandatory)][string]$Package, [string]$Output)
$ErrorActionPreference = 'Stop'
$Package = (Resolve-Path -LiteralPath $Package).Path
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/manifest.json" | ConvertFrom-Json
$required = @('LICENSE','licenses/LICENSE_LGPL_21.txt','licenses/cargo.json','licenses/OCCT_LGPL_EXCEPTION.txt')
if ($manifest.kind -cne 'skill') { throw 'Expected a FanShape Skill package' }
$prefix = 'bin/'
$examplePath = 'assets/examples'
$required += 'SKILL.md','references/ForgeScript.ebnf'
& "$PSScriptRoot/skill.ps1" -Directory $Package -Bundled
foreach ($example in 'plate','lighten-plate','shell-tray','twin-reducer','fixture','projected-cover','elliptic-aperture','elliptic-lug','elliptic-fixture',
    'indexing-lever','linear-stage','travel-window','relative_datums','bound_interfaces','locating-unit','paired-units','guided-rotor',
    'tapered-elbow','clearance-route','incremental-base','function-spring','function-ring','function-saddle') { $required += "$examplePath/$example.iforge" }
$windows = [IO.Path]::DirectorySeparatorChar -eq '\'
$exeName = if ($windows) { 'fanshape.exe' } else { 'fanshape' }
$cli = $prefix + $exeName
if ($manifest.cli -cne $cli) { throw "Invalid CLI layout: $($manifest.cli)" }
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
    foreach ($key in 'PATH','FANSHAPE_CLI','FANSHAPE_NO_UPDATE_CHECK','LD_LIBRARY_PATH','DYLD_LIBRARY_PATH','DYLD_FALLBACK_LIBRARY_PATH','FANSHAPE_OCCT_DIR','FANSHAPE_TIMEOUT_MS','FANSHAPE_MEMORY_MB','CASROOT','CSF_STEPDefaults','CSF_XSMessage','CSF_UnitsLexicon','CSF_UnitsDefinition','PYTHONHOME','PYTHONPATH') {
        $oldEnvironment[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $null)
    }
    $oldEnvironment['FANSHAPE_HOME'] = $env:FANSHAPE_HOME
    $env:FANSHAPE_HOME = Join-Path $work 'demo-profile'
    $env:PATH = if ($windows) { "$env:SystemRoot\System32;$env:SystemRoot" } else { '/usr/bin:/bin' }
    $version = & $exe --version
    if ($LASTEXITCODE -or $version -ne "fanshape $($manifest.version)") { throw "Unexpected CLI version: $version" }
    # Exercise the actual release notice offline with a fresh user cache, not a modified Skill.
    $null = New-Item -ItemType Directory -Path $env:FANSHAPE_HOME
    $cached = @{checked_at=[DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); latest_version='999.0.0'}
    [IO.File]::WriteAllText((Join-Path $env:FANSHAPE_HOME 'update-check.json'), ($cached | ConvertTo-Json -Compress))
    $notice = (Invoke-ForgeCheck @('doctor')).update_available
    if ($notice.current_version -cne $manifest.version -or $notice.latest_version -cne $cached.latest_version -or
        $notice.release_url -cne 'https://github.com/Fantety/FanShape/releases/latest' -or !$notice.message) {
        throw 'Missing or invalid release notice'
    }
    if ((Invoke-ForgeCheck @('library','list','--no-update-check')).update_available) { throw 'Offline option ignored' }
    $env:FANSHAPE_NO_UPDATE_CHECK = '1'
    $spec = & $exe spec
    if ($LASTEXITCODE -or !$spec) { throw 'Missing ForgeScript spec' }
    $topics = @($spec | ForEach-Object { if ($_ -cmatch '^([a-z]+): ') { $Matches[1] } })
    if ('parameters' -cnotin $topics -or 'core' -cnotin $topics) { throw 'Missing CLI topic index' }
    $skill = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/SKILL.md"
    if (!$skill.Contains('](references/core/workflows.md)')) { throw 'Missing path from Skill to spec index' }
    $indexGuide = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/references/core/workflows.md"
    $index = @([regex]::Matches($indexGuide, '(?m)^\| `([a-z]+)` \|') | ForEach-Object { $_.Groups[1].Value })
    if (($topics -join ',') -cne ($index -join ',')) { throw 'Skill index does not match the installed CLI' }
    foreach ($topic in $topics) {
        $guide = & $exe spec --topic $topic
        if ($topic -eq 'parameters') { $parameterGuide = $guide -join "`n" }
        if ($topic -eq 'motion' -and (($guide -join "`n") -notmatch 'signed_angle' -or ($guide -join "`n") -notmatch 'couplings')) { throw 'Missing CLI instrument guidance' }
        if ($topic -eq 'patterns' -and ($guide -join "`n") -notmatch 'fuse_rows') { throw 'Missing CLI table guidance' }
        if ($topic -eq 'features') {
            foreach ($term in 'lighten(', 'keepout(', 'tool_r', 'rib_width', 'hole_wall') {
                if (!($guide -join "`n").Contains($term)) { throw "Missing CLI lightening guidance: $term" }
            }
        }
        if ($topic -eq 'inspection' -and !($guide -join "`n").Contains('{kind:lighten}')) {
            throw 'Missing lightening report query'
        }
        if ($topic -eq 'export') {
            foreach ($term in 'delivery_failures','--no-overwrite','summary_match','mesh_class','material','interfaces','evidence_match') {
                if (($guide -join "`n") -notmatch $term) { throw "Missing CLI delivery guidance: $term" }
            }
        }
        if ($topic -eq 'reconstruction') { $replicaGuide = $guide -join "`n" }
        if ($topic -eq 'profiles') { $functionGuide = $guide -join "`n" }
        if ($topic -eq 'design') { $designGuide = $guide -join "`n" }
        if ($LASTEXITCODE -or !$guide) { throw "Missing topic guide: $topic" }
    }
    if ($designGuide -notmatch 'topic=reconstruction' -or $replicaGuide -notmatch 'LOD 3' -or
        $replicaGuide -notmatch '--preview' -or $replicaGuide -notmatch '--save trial.iforge') { throw 'Missing reconstruction guide' }
    $brief = (& $exe spec --op 'box,place_array' --op 'cut') -join "`n"
    if ($LASTEXITCODE -or !$brief.Contains('box(') -or !$brief.Contains('place_array(') -or !$brief.Contains('| cut(') -or $brief.Length -gt 512) { throw 'Signature lookup failed' }
    $probe = Invoke-ForgeCheck @('doctor')
    if ($probe.update_available -or $probe.platform -cne $manifest.platform -or !$probe.ok -or !$probe.isolated -or $probe.roundtrip.Count -ne 2) { throw 'Missing STEP/BREP readback' }
    if ($probe.parts.status -ne 'unregistered' -or (Invoke-ForgeCheck @('parts','search','missing')).status -ne 'unregistered') { throw 'Empty registry reported as a search miss' }
    & "$PSScriptRoot/structured-input.ps1" -Cli $exe -Output (Join-Path $work 'structured input')
    $bom = [Text.UTF8Encoding]::new($true)
    [IO.File]::WriteAllText((Join-Path $work 'space model.iforge'), 'part test=box(4,5,6)', $bom)
    [IO.File]::WriteAllText((Join-Path $work 'space view.json'), '{"colors":{"test":[1,2,3]}}', $bom)
    [IO.File]::WriteAllText((Join-Path $work 'space check.json'), '{"kind":"export"}', $bom)
    $fileArgs = Invoke-ForgeCheck @('eval','space model.iforge','--out','guard.stp','--out','guard.png','--preview','@space view.json','--issues-only')
    $fileCheck = Invoke-ForgeCheck @('inspect','guard.stp','--against','space model.iforge','--query','@space check.json','--issues-only')
    if (!$fileArgs.exchange_checks[0].verified -or !$fileArgs.exchange_checks[0].published -or !$fileCheck.verified -or $fileCheck.omitted.members -ne 1) { throw 'Staged verification, UTF-8 files or compact receipt failed' }
    # Replay the parts exercise in separate processes, never using the developer profile.
    $null = New-Item -ItemType Directory -Path 'demo-library','fresh-project'
    $null = Invoke-ForgeCheck @('eval','--code','part pin=cyl(3,12)','--out','demo-library/pin.step','--no-overwrite')
    $treeQuery = '{"kind":"tree"}'
    $batchQuery = '{"kind":"batch","queries":[{"kind":"reference","member":1,"detail":{"kind":"features"}},{"kind":"reference","member":1,"detail":{"kind":"faces"}}]}'
    if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) {
        $treeQuery=$treeQuery.Replace('"','\"'); $batchQuery=$batchQuery.Replace('"','\"')
    }
    $tree=Invoke-ForgeCheck @('inspect','demo-library/pin.step','--query',$treeQuery,'--cad-cache','cad-cache','--profile')
    $rough=Invoke-ForgeCheck @('preview','demo-library/pin.step','--view','iso','--quick','--out','pin-quick.png','--cad-cache','cad-cache','--profile','--jobs','1')
    $display=Invoke-ForgeCheck @('preview','demo-library/pin.step','--view','iso','--out','pin-display.png','--cad-cache','cad-cache','--profile','--jobs','1')
    $batch=Invoke-ForgeCheck @('inspect','demo-library/pin.step','--query',$batchQuery,'--cad-cache','cad-cache','--profile')
    $limited=Invoke-ForgeCheck @('inspect','demo-library/pin.step','--query',$batchQuery,'--cad-cache','cad-cache','--member-timeout-ms','30000','--profile')
    $diagnostic=Invoke-ForgeCheck @('preview','demo-library/pin.step','--view','iso','--show-partial','--out','pin-diagnostic.png','--cad-cache','cad-cache','--profile','--jobs','1')
    if ($limited.profile.phases.isolated_checks -ne 2 -or $limited.results[0].members[0].status -ne 'verified' -or
        $diagnostic.partial -ne 0 -or $diagnostic.meshed -ne 1 -or $diagnostic.verified -or !$diagnostic.complete -or
        (Get-FileHash -LiteralPath 'pin-display.png').Hash -ne (Get-FileHash -LiteralPath 'pin-diagnostic.png').Hash) {
        throw 'Isolated checks or diagnostic preview changed an intact part'
    }
    if ($rough.quality.target_mm -ne 0.5 -or $rough.verified -or $display.quality.target_mm -ne 0.05 -or !$display.profile.phases.mesh_passes -or
        !$tree.total -or $tree.geometry_loaded -or !$display.complete -or $display.verified -or $display.unverified -ne 1 -or
        $display.profile.jobs -ne 1 -or !$display.quality.triangles -or !(Test-Path -LiteralPath 'pin-display.png') -or
        $batch.results.Count -ne 2 -or $batch.results[1].members[0].status -ne 'verified' -or $batch.profile.phases.deep_checks -ne 1) {
        throw 'Large CAD tree, preview or exact batch regression'
    }
    $added = Invoke-ForgeCheck @('library','add','demo-library','--id','demo')
    Push-Location -LiteralPath 'fresh-project'
    try {
        $list = Invoke-ForgeCheck @('library','list')
        $found = Invoke-ForgeCheck @('parts','search','pin')
        if ($probe.parts.registered -ne 0 -or !$added.changed -or $list.libraries.Count -ne 1 -or
            $found.total -ne 1 -or $found.results[0].library -ne 'demo') { throw 'Library not discovered in a fresh project' }
        $prepared = Invoke-ForgeCheck @('parts','prepare',$found.results[0].id)
        if (!$prepared.forge_script -or $prepared.members[0].status -ne 'verified') { throw 'No verified pin' }
        [IO.File]::WriteAllText((Join-Path $PWD 'demo.iforge'), ($prepared.forge_script + "`ninstance installed = place(component_1)"))
        $portable = Invoke-ForgeCheck @('export','demo.iforge','--bundle','portable')
        $null = Invoke-ForgeCheck @('library','remove','demo')
        if (!(Test-Path -LiteralPath '../demo-library/pin.step')) { throw 'Removing library deleted the source' }
        Rename-Item -LiteralPath '../demo-library' -NewName 'moved-demo-library'
        $detached = Invoke-ForgeCheck @('eval','portable/main.iforge')
        if (!$portable.bundle.verified -or !$detached.valid -or $detached.parts.installed.size[2] -ne 12) { throw 'Library bundle requires source' }
    } finally { Pop-Location }
    Write-Host 'PASS local library discovery, exact selection and detached project'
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
        'paired-units'=5; 'projected-cover'=2; 'travel-window'=3; 'large-assembly'=10000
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
        if ($result.mesh_quality.Count -ne 2 -or $result.mesh_quality[0].path -ne $result.exports[2] -or
            $result.mesh_quality[1].path -ne $result.exports[3]) { throw "Missing mesh quality: $base" }
        foreach ($q in $result.mesh_quality) {
            if ($q.target_mm -ne 0.05 -or $q.triangles -lt 1 -or $q.attempts -notin 1,2,3 -or
                (!$q.met_target -and !$q.warnings.Count)) { throw "Invalid mesh quality: $base" }
        }
        if ($base -eq 'large-assembly') {
            [IO.File]::WriteAllText((Join-Path $work 'policy.json'), '{"memory_mb":2048,"timeout_ms":120000}')
            $brief = Invoke-ForgeCheck @('eval',$example.FullName,'--summary','--profile','--budget','policy.json','--out',"$base.fscene")
            if ($brief.part_count -ne 10000 -or $brief.parts -or $brief.profile.budget.memory_mb -ne 2048 -or
                $brief.profile.unique_geometry -ne 1 -or $brief.mesh_quality[0].unique_meshes -ne 1) { throw 'Assembly scaling or summary regression' }
            $q = '{"kind":"scene","limit":1,"interference":true}'
            if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $q=$q.Replace('"','\"') }
            $page = Invoke-ForgeCheck @('inspect',$example.FullName,'--selection','tiles','--query',$q)
            if ($page.total -ne 10000 -or $page.next_offset -ne 1 -or $page.interference.selected -ne 10000 -or
                $page.interference.candidate_count -ne 0) { throw 'Assembly page or spatial query mismatch' }
            $adapter = Invoke-ForgeCheck @('obj',"$base.fscene",'large-obj')
            if ($adapter.objects -ne 10000 -or $adapter.triangles -ne 120000) { throw 'Large assembly OBJ mismatch' }
        }
        if ($base -eq 'lighten-plate') {
            $summary = & $exe eval $example.FullName
            if ($LASTEXITCODE -or !($summary -join "`n").Contains('lighten: 4 pockets, -55.23%')) {
                throw 'Missing plate lightening summary'
            }
            $originalCut = @($result.validation.plate.lighten)[0]
            if ($originalCut.pocket_count -ne 4 -or !$originalCut.through -or $originalCut.tag -ne 'windows' -or
                [math]::Abs($originalCut.reduction_percent-55.22510651) -gt 1e-5 -or
                @($lint.validation.plate.lighten)[0].pocket_count -ne 4) { throw 'Plate lightening mismatch' }
            $wider = Invoke-ForgeCheck @('eval',"$base.iforge",'--set','rib=8','--save','wider.iforge','--no-overwrite')
            $q = '{"kind":"lighten"}'
            if ($windows -and ($PSVersionTable.PSVersion -lt [version]'7.3' -or $PSNativeCommandArgumentPassing -eq 'Legacy')) { $q=$q.Replace('"','\"') }
            $check = Invoke-ForgeCheck @('inspect','wider.iforge','--part','plate','--query',$q)
            $report = @($check.lighten)[0]
            if ($check.count -ne 1 -or $report.pocket_count -ne 4 -or
                [math]::Abs($report.reduction_percent-51.51998585) -gt 1e-5 -or
                [math]::Abs($report.volume_after-$wider.parts.plate.volume) -gt 1e-5 -or
                $report.removed_volume -ge $originalCut.removed_volume) { throw 'Plate rib edit or lightening query mismatch' }
        }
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
        if ($mesh.triangles -ne $result.mesh_quality[0].triangles) { throw "STL triangle count mismatch: $base" }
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
    $projectBundle = Invoke-ForgeCheck @('export',$unitSource,'--bundle',"project-$tag")
    if (!$projectBundle.bundle.verified) { throw 'Project bundle not verified' }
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
    # Replay only the documented inspect queries, never shell code from Markdown.
    # Both examples deliberately fail one clearance check without a collision.
    foreach ($file in 'engagement.iforge','engagement-reach.json','engagement-trial.json','service.iforge','service-reach.json','mixed-reference.brep','members.json','reference.json') {
        Copy-Item -LiteralPath "$Package/assets/studies/$file" -Destination $file
    }
    $narrow = Invoke-ForgeCheck @('inspect','engagement.iforge','--fit','0.5','--issues-only')
    $wide = Invoke-ForgeCheck @('eval','engagement.iforge','--fit','1.5','--receipt','fit.json','--issues-only')
    $savedFit = (Get-Content -Encoding UTF8 -Raw -LiteralPath 'fit.json' | ConvertFrom-Json).fit
    if ($narrow.group_count -ne 3 -or $wide.fit.group_count -ne 2 -or $wide.fit.resolved -ne $true -or
        $savedFit.pairs.Count -ne 1 -or [math]::Abs($savedFit.pairs[0].distance - [math]::Sqrt(2)) -gt 0.000001 -or $wide.fit.omitted.pairs -ne 1) {
        throw 'Static fit radius, receipt or compact evidence mismatch'
    }
    Write-Host 'PASS proximity components, same-revision fit and full evidence'
    $trial = Invoke-ForgeCheck @('inspect','engagement.iforge','--query','@engagement-trial.json','--issues-only')
    if (($trial.candidates.status -join ',') -ne 'violation,violation,pass' -or $trial.candidates[0].results[0].id -ne 'full_insertion' -or $trial.candidates[1].results[0].id -ne 'panel_gap') { throw 'Short stroke or blocked shoulder missed' }
    foreach ($study in 'engagement','service') {
        $set = if ($study -eq 'engagement') { 'opening=12' } else { 'height=8' }
        $before = Invoke-ForgeCheck @('inspect',"$study.iforge",'--query',"@$study-reach.json")
        $null = Invoke-ForgeCheck @('eval',"$study.iforge",'--set',$set,'--save',"$study-clear.iforge")
        $after = Invoke-ForgeCheck @('inspect',"$study-clear.iforge",'--query',"@$study-reach.json")
        if ($before.failed -lt 1 -or $after.failed -or $after.unresolved -or $after.continuous_verified -ne $false) { throw "Bad reach study: $study" }
    }
    $ref = Invoke-ForgeCheck @('inspect','mixed-reference.brep','--query','@reference.json','--cad-cache','study-cache')
    $all = 'external original = asset("mixed-reference.brep",assembly=true,sha256="' + $ref.asset.sha256 + '")'
    [IO.File]::WriteAllText((Join-Path $PWD 'whole.iforge'), $all + "`ninstance unit = place(original)")
    $bad = & $exe eval whole.iforge --json
    if (!$LASTEXITCODE -or ($bad | ConvertFrom-Json).error.reason -notmatch 'member 2') { throw 'Expected member-level assembly rejection' }
    $subset = Invoke-ForgeCheck @('parts','subset','mixed-reference.brep','--sha256',$ref.asset.sha256,'--members','@members.json','--out','module.iforge')
    if (!$subset.subset_verified -or $subset.aggregate_verified -or ($subset.members -join ',') -ne '1,3' -or ($subset.excluded_ranges[0] -join ',') -ne '2,2') { throw 'Incorrect subset coverage' }
    [IO.File]::WriteAllText((Join-Path $PWD 'parent.iforge'), $subset.forge_script + "`ninstance unit = place(module)")
    $null = Invoke-ForgeCheck @('export','parent.iforge','--bundle','portable-subset')
    $rebuilt = Invoke-ForgeCheck @('eval','portable-subset/main.iforge')
    if (@($rebuilt.parts.psobject.Properties).Count -ne 2) { throw 'Missing subset member after bundle' }
    Write-Host 'PASS stepped engagement, maintenance clearance and pinned mixed-CAD subset'
    $cutaway=Invoke-ForgeCheck @('export','fixture.iforge','--preview',"@$Package/assets/studies/fixture-cutaway.json",'--out','cutaway.png','--out','cutaway.brep','--no-overwrite')
    if (!$cutaway.exchange_checks[0].verified -or $cutaway.exchange_checks[0].solids -ne 3 -or (Get-FileHash 'cutaway.png').Hash -eq (Get-FileHash 'fixture.png').Hash) { throw 'Selective cutaway or independent exact export failed' }
    Write-Host 'PASS selective section cap, persistent display settings and independent BREP'
    foreach ($file in 'paired-linkage.iforge','linkage-pose.json','linkage-motion.json') {
        Copy-Item -LiteralPath "$Package/assets/studies/$file" -Destination $file
    }
    $offset = Invoke-ForgeCheck @('eval','paired-linkage.iforge','--set','lift_R=30','--set','lift_L=-30','--set','slide_mm=35','--save','offset.iforge','--no-overwrite','--issues-only')
    $pose = Invoke-ForgeCheck @('inspect','offset.iforge','--query','@linkage-pose.json','--issues-only')
    if (!$offset.valid -or $pose.dof -ne 0 -or $pose.grounded_instances -ne 1 -or $pose.reported_instances -ne 9 -or
        $pose.measurement_counts.pass -ne 3 -or [math]::Abs($pose.measurement_summary[0].min-30) -gt 0.001 -or
        [math]::Abs($pose.measurement_summary[1].max+30) -gt 0.001) { throw 'Closed-chain rebuild or measurements failed' }
    $sweep = Invoke-ForgeCheck @('inspect','paired-linkage.iforge','--query','@linkage-motion.json','--issues-only')
    if ($sweep.measurement_summary[2].min -ge 0 -or $sweep.measurement_summary[2].max -le 0 -or
        $sweep.drives[1].to -ne 150 -or $sweep.passed -ne 18 -or $sweep.check_count -ne 18 -or $sweep.omitted.frames -ne 9 -or
        $sweep.measurement_counts.pass -ne 27 -or $sweep.measurement_counts.measured -ne 18 -or $sweep.measurement_counts.unchecked -ne 0 -or
        $sweep.measurement_counts.violation -ne 0 -or $null -ne $sweep.first_measurement_issue) { throw 'Coupled discrete linkage study failed' }
    Write-Host 'PASS parametric closed linkage, table fusion, solved measurements and coupled drives'
    foreach ($file in 'belt-drive.iforge','belt-interfaces.json','belt-closed.json','belt-open.json') {
        Copy-Item -LiteralPath "$Package/assets/studies/$file" -Destination $file
    }
    $drive = Invoke-ForgeCheck @('eval','belt-drive.iforge','--checks','@belt-interfaces.json','--require-pass','--fit','0.5',
        '--out','drive.step','--out','closed.png','--out','open.png','--preview','@belt-closed.json','--preview','@belt-open.json',
        '--receipt','drive.json','--issues-only')
    if (!$drive.gate_passed -or $drive.acceptance.passed -ne 48 -or $drive.acceptance.keepout_pairs -ne 2 -or
        !$drive.fit.resolved -or $drive.fit.selected -ne 44 -or $drive.fit.group_count -ne 1 -or $drive.fit.pairs.Count -ne 0 -or
        !$drive.exchange_checks[0].verified -or !$drive.exchange_checks[0].published -or $drive.exchange_checks[0].solids -ne 44 -or
        (Get-FileHash 'closed.png').Hash -eq (Get-FileHash 'open.png').Hash) { throw 'Belt drive or working-space check failed' }
    $raw = & $exe eval belt-drive.iforge --set belt_gap=0.2 --checks '@belt-interfaces.json' --require-pass --fit 0.5 --out loose.step --issues-only --json
    if ($LASTEXITCODE -ne 6 -or (Test-Path 'loose.step')) { throw 'Loose belt was not blocked' }
    $loose = $raw | ConvertFrom-Json
    if (!$loose.delivery_blocked -or $loose.fit.group_count -ne 1 -or ($loose.acceptance.results.id -join ',') -cne 'drive:2,drive:3') {
        throw 'Expected two missing contacts even with a single proximity group'
    }
    $raw = & $exe eval belt-drive.iforge --set slot_w=7 --checks '@belt-interfaces.json' --require-pass --out blocked.step --issues-only --json
    if ($LASTEXITCODE -ne 6 -or (Test-Path 'blocked.step')) { throw 'Narrow mounting slot was not blocked' }
    $narrow = $raw | ConvertFrom-Json
    if (!$narrow.delivery_blocked -or $narrow.acceptance.results[0].id -cne 'anchor_access' -or
        $narrow.acceptance.results[0].evidence.violations -ne 2) { throw 'Expected two interferences with mounting gauge' }
    Write-Host 'PASS tangent drive, contact chains, mounting gauge and blocked publication'
    $concept = [regex]::Match($skill, '(?s)```text\s+(.*?)```').Groups[1].Value
    if (!$concept) { throw 'Missing concept example in Skill entry' }
    [IO.File]::WriteAllText((Join-Path $PWD 'concept.iforge'), $concept, [Text.Encoding]::UTF8)
    $draft = Invoke-ForgeCheck @('eval','concept.iforge','--fit','0.5','--out','concept.step','--out','concept.png','--out','concept-side.png','--view','iso,right','--receipt','concept.json','--issues-only')
    if (!$draft.fit.resolved -or $draft.fit.selected -ne 3 -or $draft.fit.group_count -ne 1 -or
        $draft.fit.pair_counts.separated -ne 2 -or !$draft.exchange_checks[0].verified -or
        !$draft.exchange_checks[0].published -or !(Test-Path 'concept.png') -or
        (Get-FileHash 'concept.png').Hash -eq (Get-FileHash 'concept-side.png').Hash) { throw 'Skill static concept mismatch' }
    $mechanisms = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/references/core/mechanisms.md"
    $recipe = [regex]::Match($mechanisms, '(?ms)^## Quick path for fully dimensioned geometry\s+(.*?)(?=^## |\z)').Groups[1].Value
    $example = [regex]::Match($recipe, '(?s)```text\s+(.*?)```').Groups[1].Value
    $studyQuery = [regex]::Match($recipe, '(?s)```json\s+(.*?)```').Groups[1].Value
    if (!$example -or !$studyQuery) { throw 'Missing Skill fast path example' }
    [IO.File]::WriteAllText((Join-Path $PWD 'pads.iforge'), $example, [Text.Encoding]::UTF8)
    [IO.File]::WriteAllText((Join-Path $PWD 'pads.json'), $studyQuery, [Text.Encoding]::UTF8)
    $batch = Invoke-ForgeCheck @('inspect','pads.iforge','--query','@pads.json','--steps','.','--receipt','full-pads.json','--table','pads.csv','--issues-only')
    $full = Get-Content -Raw -Encoding UTF8 -LiteralPath 'full-pads.json' | ConvertFrom-Json
    $table = @(Import-Csv -Encoding UTF8 -LiteralPath 'pads.csv')
    if (!$batch.gate_passed -or $batch.exchange_passed -ne 2 -or $batch.completed_scans.pair_count -ne 2 -or
        $batch.omitted.cases -ne 2 -or $full.cases.Count -ne 2 -or $full.cases[0].measurements[0].value -ne 22 -or
        $table[0].'rigid.required' -ne '2' -or $table[0].'rigid.passed' -ne '2' -or $table[0].'scan.pairs' -ne '1' -or
        $table[0].'scan.complete' -ne 'true' -or $table[0].'scan.min_candidate_mm' -ne '' -or
        $table.Count -ne 2 -or $table[1].'check.gap' -ne '16.0' -or !(Test-Path low.step) -or !(Test-Path high.step)) { throw 'Batch evidence mismatch' }
    Write-Host 'PASS Skill example: gated STEP series, full receipt, observations and measured checks'
    $telescope = "$Package/assets/studies/telescoping.iforge"
    $cases = Invoke-ForgeCheck @('inspect',$telescope,'--query',"@$Package/assets/studies/telescoping-study.json")
    $issues = Invoke-ForgeCheck @('inspect',$telescope,'--query',"@$Package/assets/studies/telescoping-study.json",'--issues-only')
    if ($pose.coverage.instances -ne 9 -or $sweep.coverage.moved_from_saved -lt 2 -or
        !$cases.complete -or $cases.status -ne 'violation' -or $cases.counts.pass -ne 2 -or $cases.counts.violation -ne 2 -or
        $cases.cases[2].results[2].measured -ne -8 -or $cases.cases[2].results[6].status -ne 'pass' -or
        $cases.cases[2].measurements[0].value -ne 48 -or $issues.check_count -ne 28 -or $issues.passed -ne 25 -or
        $issues.cases[3].results[0].id -ne 'rigid:rod') { throw 'Attachment loss or length change escaped discrete verification' }
    Write-Host 'PASS independent extension, detachment and rigid-definition controls'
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
    if ($LASTEXITCODE -or $summary -notmatch 'first 8' -or $summary -notmatch '--json' -or $summary -notmatch '--save') { throw 'Truncated patch did not provide file-based CLI guidance' }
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
    $obj = Get-Content -Encoding UTF8 -LiteralPath "$batchRoot/obj/scene.obj"
    $faces = @($obj | Where-Object { $_ -like 'f *' })
    $colors = @(Get-Content -Encoding UTF8 -LiteralPath "$batchRoot/obj/scene.mtl" | Where-Object { $_ -like 'Kd *' })
    if ($faces.Count -ne ($handoff.objects | ForEach-Object { $_.triangles.Count } | Measure-Object -Sum).Sum -or
        @($obj | Where-Object { $_ -like 'vn *' }).Count -ne 3*$faces.Count -or
        @($faces | Where-Object { $_ -cne 'f -3//-3 -2//-2 -1//-1' }).Count -or
        $colors.Count -ne $handoff.objects.Count) { throw 'Renderer adapter mismatch' }
    $legacy = '{"schema":"fanshape.render_scene.v1","units":"mm","geometry_space":"world","up":"z","handedness":"right","objects":[{"name":"old","color_rgb":[128,1,0],"triangles":[[[0,0,0],[1,0,0],[0,1,0]]]}]}'
    $legacy | Set-Content -Encoding UTF8 -LiteralPath old.fscene
    & "$Package/scripts/Convert-SceneToObj.ps1" -Scene old.fscene -Destination "$batchRoot/legacy"
    if ((Get-Content -Encoding UTF8 -LiteralPath "$batchRoot/legacy/scene.obj")[-1] -cne 'f -3 -2 -1') { throw 'Legacy OBJ mismatch' }
    foreach ($bad in '[]','null','[[[0,0,0],[0,0,1],[0,0,1]]]','[[[0,0,1]]]') {
        $legacy.Replace('"triangles":', ('"normals":' + $bad + ',"triangles":')) | Set-Content -Encoding UTF8 -LiteralPath bad.fscene
        $rejected = $false
        try { & "$Package/scripts/Convert-SceneToObj.ps1" -Scene bad.fscene -Destination "$batchRoot/bad-$([guid]::NewGuid())" }
        catch { $rejected = $true }
        if (!$rejected) { throw 'Malformed normals were accepted' }
    }
    Write-Host "PASS skill: $($manifest.files.Count) checksums, CLI only, $($examples.Count) examples, recovery, assembly, OBJ/MTL and batch delivery. Output $work"
} finally {
    foreach ($key in $oldEnvironment.Keys) { [Environment]::SetEnvironmentVariable($key, $oldEnvironment[$key]) }
    Pop-Location
}
