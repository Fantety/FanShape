#Requires -Version 7.2
param([ValidateRange(3,100)][int]$Samples = 7, [string]$StructureCorpus)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/measure-recognition.ps1"
. "$PSScriptRoot/measure-structure.ps1"
$root = Split-Path $PSScriptRoot
$work = (New-Item -Type Directory -Force -Path "$root/target/bench").FullName
$exe = "$root/target/release/fanshape.exe"
$archive = Get-Item -Path "$root/target/dist/FanShape-*-windows-x64.zip" | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$archive -or !(Test-Path -LiteralPath $exe)) { throw 'Run scripts/package.ps1 first' }
$zip = [IO.Compression.ZipFile]::OpenRead($archive.FullName)
try { $unpacked = ($zip.Entries | Measure-Object -Property Length -Sum).Sum } finally { $zip.Dispose() }
$sdk = if ($env:FANSHAPE_OCCT_DIR) { $env:FANSHAPE_OCCT_DIR } else { "$root/target/occt" }
$bytes = (Get-ChildItem $sdk -Recurse -File | Where-Object Extension -NE '.zip' | Measure-Object -Property Length -Sum).Sum
$plate = Get-Content -Raw -Encoding UTF8 "$root/examples/plate.iforge"
$sector = Get-Content -Raw -Encoding UTF8 "$root/examples/sketch-sector.iforge"
$tray = Get-Content -Raw -Encoding UTF8 "$root/examples/shell-tray.iforge"
$elbow = Get-Content -Raw -Encoding UTF8 "$root/examples/tapered-elbow.iforge"
$route = Get-Content -Raw -Encoding UTF8 "$root/examples/clearance-route.iforge"
$adapter = Get-Content -Raw -Encoding UTF8 "$root/examples/twin-reducer.iforge"
$insert = Get-Content -Raw -Encoding UTF8 "$root/examples/machined-insert.iforge"
$aperture = Get-Content -Raw -Encoding UTF8 "$root/examples/elliptic-aperture.iforge"
$cover = Get-Content -Raw -Encoding UTF8 "$root/examples/projected-cover.iforge"
$lever = Get-Content -Raw -Encoding UTF8 "$root/examples/indexing-lever.iforge"
$fixture = Get-Content -Raw -Encoding UTF8 "$root/examples/fixture.iforge"
$scene = $plate + "`n" + (Get-Content -Raw -Encoding UTF8 "$root/examples/enclosure.iforge")
$timings = [ordered]@{}
$reuse = [ordered]@{}
$messages = [ordered]@{}
$structuredBytes = [ordered]@{}
$stats = @{ id=0; expectedFailures=0 }
function Add-Timing([string]$Label, [double]$Milliseconds) {
    if (!$timings.Contains($Label)) { $timings[$Label] = @() }
    $timings[$Label] += [math]::Round($Milliseconds,3)
}
function Invoke-Protocol([string]$Method, [hashtable]$Parameters, [string]$Label) {
    $stats.id++
    $request = @{jsonrpc='2.0';id=$stats.id;method=$Method;params=$Parameters} | ConvertTo-Json -Depth 12 -Compress
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $client.StandardInput.WriteLine($request)
    $response = $client.StandardOutput.ReadLine()
    $timer.Stop()
    if ($Label) { Add-Timing $Label $timer.Elapsed.TotalMilliseconds }
    $data = $response | ConvertFrom-Json -AsHashtable -Depth 20
    if (!$data -or $data.id -ne $stats.id -or $data.error) { throw "MCP transport failure $response" }
    if ($Label -eq 'invalid') {
        if (!$data.result.isError -or $data.result.structuredContent.state_changed) { throw 'invalid design committed' }
        $stats.expectedFailures++
    } elseif ($data.result.isError) { throw $data.result.content[0].text }
    if ($Label -in 'firstEval','edit','invalid','featuresCold','featuresWarm','structureCold','structureWarm','structureFull','compoundSlot','adjacency','externalFeatures','referencePage','comparePinned','sketchDraft','sectorEdit','shellModel','loftPassages','sweepBuild','sweepEdit','pathFrames','reachPairs','assemblyBuild','assemblyEdit','assemblyInspect','motionPoses','motionPairs','coverBuild','coverEdit','coverMove','apertureBuild','apertureEdit','apertureInspect' -and !$messages.Contains($Label)) {
        $messages[$Label] = $data.result.content[0].text
        $structured = ConvertTo-Json -InputObject $data.result.structuredContent -Depth 20 -Compress
        $structuredBytes[$Label] = [Text.Encoding]::UTF8.GetByteCount($structured)
    }
    # Only rebuilt definitions contribute: unchanged parts/pose-only changes
    # are not zero-cost feature replays and must not inflate this denominator.
    if ($Label -in 'edit','coverEdit','coverMove','apertureEdit','sweepEdit','profileEdit') {
        $d = $data.result.structuredContent
        if (!$reuse.Contains($Label)) { $reuse[$Label] = [ordered]@{reused=0; total=0; rate=$null} }
        $row = $reuse[$Label]
        foreach ($part in $d.reused_features.Keys) {
            $n = $d.validation[$part].feature_count
            if (!$n -or $d.reused_features[$part] -gt $n) { throw "Invalid feature count: $Label $part" }
            $row.reused += $d.reused_features[$part]
            $row.total += $n
        }
        if ($row.total) { $row.rate = $row.reused / $row.total }
    }
    return $data.result
}
function Invoke-Tool([string]$Name,[hashtable]$Arguments,[string]$Label) {
    $result = Invoke-Protocol 'tools/call' @{name=$Name;arguments=$Arguments} $Label
    return $result.structuredContent
}
$start = [Diagnostics.ProcessStartInfo]::new($exe,'mcp')
$start.UseShellExecute = $false
$start.CreateNoWindow = $true
$start.WorkingDirectory = $work
$start.RedirectStandardInput = $true
$start.RedirectStandardOutput = $true
$start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
$start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
$client = [Diagnostics.Process]::Start($start)
try {
    $null = Invoke-Protocol 'initialize' @{protocolVersion='2025-11-25';capabilities=@{};clientInfo=@{name='bench';version='1'}} ''
    $client.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    $tools = Invoke-Protocol 'tools/list' @{} ''
    $messages.tools = ConvertTo-Json -InputObject $tools.tools -Depth 20 -Compress
    $null = Invoke-Tool eval @{code=$scene} firstEval
    $workerInfo = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($client.Id) AND Name = 'fanshape.exe'"
    $worker = Get-Process -Id $workerInfo.ProcessId
    $initialMemory = $worker.WorkingSet64
    for ($i=0; $i -lt $Samples; $i++) {
        $t = [Diagnostics.Stopwatch]::StartNew()
        $null = & $exe eval --code $scene --json
        if ($LASTEXITCODE) { throw 'CLI eval failed' }
        Add-Timing 'cliNewProcess' $t.Elapsed.TotalMilliseconds
        $null = Invoke-Tool tx @{action='reset'} ''
        $null = Invoke-Tool eval @{code=$scene} fullBuild
        $change = Invoke-Tool eval @{set=@{width=160}} edit
        if ($change.parts.Count -ne 1 -or $change.parts.plate.size[0] -ne 160) { throw 'unexpected rebuild set' }
        $null = Invoke-Tool eval @{set=@{width=-1}} invalid
        $null = Invoke-Tool export @{paths=@('scene.step')} stepExport
        $null = Invoke-Tool export @{paths=@('scene.png');size=1024;view='quad'} pngQuadInline
        $null = Invoke-Tool eval @{code='part solid=box(90,60,10)|cut(cyl(6,12))'} booleanModel
        $null = Invoke-Tool eval @{code='part solid=box(90,60,10)|fillet(vertical,4)'} filletModel
        $null = Invoke-Tool eval @{code='part solid=box(90,60,10)|hole(d=5,at=grid(4,3,70,40))'} arrayModel
        $q = @{part='solid';query=@{kind='features'}}
        $facts = Invoke-Tool inspect $q featuresCold
        if ($facts.counts.hole -ne 12 -or $facts.features[0].kind -ne 'rectangular') { throw 'array recognition failed' }
        $null = Invoke-Tool inspect $q featuresWarm
        $null = Invoke-Tool inspect @{part='solid';query=@{kind='adjacency';face=$facts.features[1].faces[0]}} adjacency
        $null = Invoke-Tool export @{paths=@('array.step')} ''
        $fromFile = Invoke-Tool inspect @{file='array.step';query=@{kind='features';type='pattern';unique=$true}} externalFeatures
        if ($fromFile.features[0]['count'] -ne 12 -or $fromFile.revision -ne $facts.revision) { throw 'STEP recognition or revision mismatch' }
        $page = Invoke-Tool inspect @{file='array.step';query=@{kind='reference';verify=$false;limit=1}} referencePage
        if ($page.members[0].status -ne 'unchecked' -or $page.asset.sha256 -ne $fromFile.asset.sha256 -or
            $page.revision -ne $facts.revision) { throw 'Reference metadata mismatch' }
        $objects = @(
            @{id='active';part='solid'}
            @{id='copy';file='array.step';sha256=$page.asset.sha256;member=1;to=@{origin=@(0,0,12)}}
        )
        $comparison = Invoke-Tool inspect @{query=@{kind='compare';objects=$objects;clearance=3}} comparePinned
        $pair = $comparison.pairs[0]
        if ($pair.state -ne 'separated' -or $pair.meets_clearance -ne $false -or $comparison.unresolved -ne 0 -or
            [math]::Abs($pair.distance-2) -gt 1e-6 -or $comparison.revision -ne $facts.revision) { throw 'Pinned comparison mismatch' }
        $draft = Invoke-Tool inspect @{query=@{kind='sketch';name='outline';code=$sector}} sketchDraft
        if (!$draft.ready -or $draft.dof -ne 0 -or $draft.rigid_groups.Count -ne 1 -or $draft.revision -ne $facts.revision -or
            [math]::Abs($draft.curves.rim['length']-48) -gt 1e-6) { throw 'Sketch diagnosis or revision mismatch' }
        $null = Invoke-Tool eval @{code=$sector} ''
        $modified = Invoke-Tool eval @{set=@{bearing=-35;travel=104}} sectorEdit
        $volume = 5 * (24 * 104 / 2 - 4 * [math]::PI)
        if ([math]::Abs($modified.parts.sector.volume / $volume - 1) -gt 1e-6) { throw 'Sector edit volume mismatch' }
        $built = Invoke-Tool eval @{code=$cover} coverBuild
        $edited = Invoke-Tool eval @{set=@{outlet=14;pitch=48}} coverEdit
        $moved = Invoke-Tool eval @{set=@{gap=12}} coverMove
        if ($built.sketch_solve.cover.solved_components -lt 1 -or $edited.sketch_solve.cover.reused_components -lt 1 -or
            $edited.sketch_solve.cover.solved_components -lt 1 -or $moved.sketch_solve.cover.reused_components -lt 1 -or
            $moved.sketch_solve.cover.solved_components -ne 0 -or $moved.parts.Count -ne 1 -or
            [math]::Abs($moved.parts.cover.volume/$edited.parts.cover.volume-1) -gt 1e-6) { throw 'Projected component reuse mismatch' }
        $null = Invoke-Tool eval @{code=$aperture} apertureBuild
        $tilted = Invoke-Tool eval @{set=@{tilt=60;bore=24;height=7}} apertureEdit
        $outline = Invoke-Tool inspect @{query=@{kind='sketch';name='outline'}} apertureInspect
        $volume = 7 * [math]::PI * (42*26 - 12*6 - 25)
        if (!$outline.ready -or !$outline.curves.ref.projected -or $outline.revision -ne $tilted.revision -or
            $tilted.sketch_solve.plate.reused_components -lt 1 -or [math]::Abs($outline.curves.window.major_radius-12) -gt 0.001 -or
            [math]::Abs($outline.curves.window.minor_radius-6) -gt 0.001 -or
            [math]::Abs($tilted.parts.plate.volume/$volume-1) -gt 1e-6) { throw 'Elliptic projection mismatch' }
        $housing = Invoke-Tool eval @{code=$tray} shellModel
        $cornerLoss = 4 - [math]::PI
        $net = (76*50 - $cornerLoss*49)*26 - (72*46 - $cornerLoss*25)*24
        if ([math]::Abs($housing.parts.tray.volume / $net - 1) -gt 1e-6) { throw 'Shell volume mismatch' }
        $body = Invoke-Tool eval @{code=$adapter} loftPassages
        $net = [math]::PI * 36/3 * ((24*24 + 24*18 + 18*18) - 2*(6*6 + 6*4 + 4*4))
        if ([math]::Abs($body.parts.reducer.volume / $net - 1) -gt 1e-6) { throw 'Loft volume mismatch' }
        $tube = Invoke-Tool eval @{code=$elbow} sweepBuild
        $resized = Invoke-Tool eval @{set=@{bend=36;outlet=6}} sweepEdit
        $unit = [math]::PI * [math]::PI * 1.5 / 2
        if ([math]::Abs($tube.parts.reducer.volume/($unit*32*12.5)-1) -gt 1e-6 -or
            [math]::Abs($resized.parts.reducer.volume/($unit*36*13.5)-1) -gt 1e-6) { throw 'Variable sweep volume mismatch' }
        $frames = Invoke-Tool inspect @{part='reducer';query=@{kind='path';samples=9;min_radius=37}} pathFrames
        if ($frames.revision -ne $resized.revision -or $frames.failed_segments[0] -ne 0 -or $frames.frames.Count -ne 9 -or
            [math]::Abs($frames['length']-18*[math]::PI) -gt 1e-6) { throw 'Path length or bend check mismatch' }
        $crossing = Invoke-Tool eval @{code=$route} ''
        $reach = Invoke-Tool inspect @{query=@{kind='reach';objects=@(@{id='a';part='traveler'},@{id='b';part='stop'});moving=@('a');clearance=0.5;
            trajectory=@{type='translate';delta=@(0,24,0);steps=7}}} reachPairs
        if ($reach.revision -ne $crossing.revision -or $reach.first_issue.index -ne 3 -or $reach.failed -ne 1 -or
            $reach.unresolved -ne 0 -or $reach.continuous_verified -ne $false) { throw 'Prescribed motion mismatch' }
        $placed = Invoke-Tool eval @{code=$fixture} assemblyBuild
        if ($placed.assembly.instances -ne 3 -or $placed.assembly.dof -ne 2 -or $placed.rebuilt.Count -ne 2) { throw 'Assembly definition/instance mismatch' }
        $lifted = Invoke-Tool eval @{set=@{lift=3}} assemblyEdit
        if ($lifted.rebuilt.Count -ne 0 -or $lifted.assembly.changed_instances.Count -ne 1 -or $lifted.assembly.changed_instances[0] -ne 'pin_b') { throw 'Placement rebuilt a definition or another instance' }
        $poses = Invoke-Tool inspect @{query=@{kind='assembly'}} assemblyInspect
        if ($poses.drift_dof -ne 0 -or $poses.revision -ne $lifted.revision -or [math]::Abs($poses.instances.pin_b.pose.origin[2]-3) -gt 0.001) { throw 'Solved instance mismatch' }
        $mechanism = Invoke-Tool eval @{code=$lever} ''
        $sweep = @{kind='motion'; steps=9; duration=2; instances=@('arm'); drives=@(@{joint='hinge';coordinate='angle';from=0;to=120})}
        $trajectory = Invoke-Tool inspect @{query=$sweep} motionPoses
        $sweep.pairs = ,@('arm','stop')
        $checks = Invoke-Tool inspect @{query=$sweep} motionPairs
        if ($trajectory.revision -ne $mechanism.revision -or $checks.revision -ne $mechanism.revision -or
            $trajectory.counts.unchecked -ne 9 -or $checks.first_issue.index -ne 5 -or $checks.counts.penetrating -ne 3 -or
            $checks.counts.separated -ne 6 -or [math]::Abs($checks.frames[5].poses.arm.u[0]-[math]::Cos(75*[math]::PI/180)) -gt 1e-6) {
            throw 'Read-only motion sample mismatch'
        }
        $model = Invoke-Tool eval @{code='part test=box(90,60,10)|hole(d=5,at=grid(4,3,70,40))'} ''
        $structure = Invoke-Tool inspect @{query=@{kind='structure'}} structureCold
        $warm = Invoke-Tool inspect @{query=@{kind='structure'}} structureWarm
        $full = Invoke-Tool inspect @{query=@{kind='structure';mode='full'}} structureFull
        if ($structure.hole_count -ne 12 -or $warm.thickness.status -ne 'unchecked' -or !$full.thickness.valid -or $full.revision -ne $model.revision) { throw 'Invalid structure result' }
        $plateFacts = Invoke-Tool eval @{code=$insert;out=@('insert.step')} ''
        $slot = Invoke-Tool inspect @{file='insert.step';query=@{kind='features';type='slot';subtype='obround';unique=$true;detail=$true}} compoundSlot
        if ($slot.revision -ne $plateFacts.revision -or $slot.counts.hole -ne 6 -or $slot.counts.pattern -ne 2 -or
            $slot.features[0].evidence.contour.Count -ne 4 -or [math]::Abs($slot.features[0]['length']-32) -gt 0.001) { throw 'Compound STEP query mismatch' }
    }
    $null = Invoke-Tool eval @{code=$scene} ''
    for($i=0; $i -lt 32; $i++){ $null = Invoke-Tool eval @{set=@{width=140+($i%2)}} warmEdit }
    $client.Refresh()
    $worker.Refresh()
    $memory = [ordered]@{workerInitial=$initialMemory; workerEnd=$worker.WorkingSet64; workerPeak=$worker.PeakWorkingSet64; serverPeak=$client.PeakWorkingSet64}
    # Opt-in diagnostics are separate from the original timing, byte and memory samples.
    $delivery = [ordered]@{stl=0;step=0;checks_per_format=$Samples}
    $batch = 'param radius=2;part p=box(120,100,10)|cut(cyl(radius,12),at=grid(7,5,100,80))'
    for ($i=0; $i -lt $Samples; $i++) {
        $null = Invoke-Tool tx @{action='reset'} ''
        $cold = Invoke-Tool eval @{code=$batch;profile=$true} profileBuild
        $hot = Invoke-Tool eval @{set=@{radius=3};profile=$true} profileEdit
        foreach ($item in @(@{label='cold';data=$cold;radius=2},@{label='edit';data=$hot;radius=3})) {
            $p = $item.data.profile
            $cut = @($p.definitions.p.features.rows | Where-Object op -eq 'cut')
            $expected = 120000 - 350 * [math]::PI * $item.radius * $item.radius
            if ($cut.Count -ne 1 -or $p.omitted_feature_calls -ne 0 -or
                [math]::Abs($item.data.parts.p.volume/$expected-1) -gt 1e-6) { throw 'Batch cut profile mismatch' }
            Add-Timing "worker.$($item.label).cut_self" $cut[0].self_ms
            foreach ($field in 'build_ms','geometry_ms','validation_ms') {
                if ($null -eq $p[$field]) { throw "Missing phase: $field" }
                Add-Timing "worker.$($item.label).$field" $p[$field]
            }
        }
        if ($hot.profile.definitions.p.reused_features -ne 1) { throw 'Batch stock not reused' }
        $written = Invoke-Tool eval @{code=$plate;out=@('delivery.step','delivery.stl');profile=$true} ''
        Add-Timing 'worker.stl.triangulation' $written.profile.outputs[1].triangulation_ms
        $mesh = Invoke-Tool inspect @{file='delivery.stl';query=@{kind='export'}} exportCheckStl
        $exact = Invoke-Tool inspect @{file='delivery.step';query=@{kind='export';compare=@{}}} exportCheckExact
        if (!$mesh.verified -or !$exact.verified -or !$exact.checks.source_match -or
            $mesh.revision -ne $written.revision -or $exact.revision -ne $written.revision) { throw 'Delivery check mismatch' }
        $delivery.stl++
        $delivery.step++
    }
    # Score a fixed corpus outside the timing and working-set samples.
    $timedRequests = $stats.id
    $quality = Measure-Recognition
    $quality.requests = $stats.id - $timedRequests
    $synthetic = Measure-Structure (Get-StructureLabels)
    $independent = $null
    if ($StructureCorpus) {
        $cases = @(Get-Content -Raw -Encoding UTF8 -LiteralPath $StructureCorpus | ConvertFrom-Json -AsHashtable)
        if (!$cases.Count -or @($cases | Where-Object { !$_.file }).Count) { throw 'Expected independent file labels' }
        $independent = Measure-Structure $cases
    }
} finally {
    $client.StandardInput.Close()
    if (!$client.WaitForExit(4000)) { $client.Kill($true) }
    $client.Dispose()
}
$metrics = [ordered]@{}
foreach ($label in $timings.Keys) {
    $values = @($timings[$label] | Sort-Object)
    $metrics[$label] = [ordered]@{n=$values.Count;median=$values[[math]::Ceiling($values.Count/2)-1];p95=$values[[math]::Ceiling(0.95*$values.Count)-1]}
}
$messages | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 "$work/messages.json"
$lengths = [ordered]@{}
foreach ($label in $messages.Keys) { $lengths[$label] = [Text.Encoding]::UTF8.GetByteCount($messages[$label]) }
$tokens = $null
if ((Test-Path -LiteralPath "$work/node_modules/gpt-tokenizer") -and (Get-Command node.exe -ErrorAction SilentlyContinue)) {
    Push-Location -LiteralPath $work
    try {
        $tokens = node.exe -e 'const {encode}=require("gpt-tokenizer/encoding/o200k_base"); const messages=require("./messages.json"); console.log(JSON.stringify(Object.fromEntries(Object.entries(messages).map(([k,v])=>[k,encode(v).length]))))' | ConvertFrom-Json
        if ($LASTEXITCODE) { throw 'Token measurement failed' }
    } finally { Pop-Location }
}
$report = [ordered]@{
    version=(& $exe --version); archive_sha256=(Get-FileHash -LiteralPath $archive.FullName).Hash.ToLowerInvariant()
    cpu=(Get-CimInstance Win32_Processor | Select-Object -First 1 -ExpandProperty Name); os=[Environment]::OSVersion.VersionString
    bytes=[ordered]@{sdk=$bytes; zip=$archive.Length;unpacked=$unpacked}; working_set_bytes=$memory
    cover_components=[ordered]@{build=$built.sketch_solve.cover;edit=$edited.sketch_solve.cover;move=$moved.sketch_solve.cover}
    structure=[ordered]@{synthetic=$synthetic;independent=$independent}
    delivery_verified=$delivery
    ms=$metrics; feature_reuse=$reuse; messages_utf8_bytes=$lengths; messages_o200k_base=$tokens; structured_utf8_bytes=$structuredBytes
    requests=$stats.id;expected_rejections=$stats.expectedFailures;unexpected_errors=0;recognition=$quality
}
$report | ConvertTo-Json -Depth 6 | Tee-Object -FilePath "$work/report.json" -Encoding UTF8
if ($quality.failures.Count) { throw "Recognition regressions: $($quality.failures -join ', ')" }

if ($synthetic.failures.Count -or $independent.failures.Count) { throw "Structure regression: $($synthetic.failures) $($independent.failures)" }
