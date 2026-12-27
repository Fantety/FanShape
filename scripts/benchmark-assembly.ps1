#requires -Version 7.3
# Cold-process release benchmark. Each case must pass its structural assertions.
[CmdletBinding()]
param([string]$Cli, [ValidateRange(1,100)][int]$Samples = 7, [string]$Budget, [switch]$BuildOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
if (!$Cli) { $Cli = Join-Path $root $(if ($IsWindows) { 'target/release/fanshape.exe' } else { 'target/release/fanshape' }) }
$Cli = (Resolve-Path -LiteralPath $Cli).Path
$policy = @()
if ($Budget) { $policy = @('--budget', (Resolve-Path -LiteralPath $Budget).Path) }
$work = Join-Path $root "target/bench/assembly-$([Guid]::NewGuid().ToString('N'))"
$null = New-Item -ItemType Directory -Path $work
Write-Host "Benchmark output: $work"
function Invoke-Model([string[]]$Arguments) {
    $text = & $Cli @Arguments @policy --json
    if ($LASTEXITCODE) { throw "FanShape $Arguments failed: $text" }
    $text | ConvertFrom-Json -AsHashtable
}
function Save-Model($Name, $Lines) {
    $file = Join-Path $work "$Name.iforge"
    Set-Content -LiteralPath $file -Value $Lines -Encoding utf8NoBOM
    $file
}
function Measure-Model($Name, $Path, $Count, $Unique, $Dof = 0) {
    $times = for ($i=0; $i -lt $Samples; $i++) {
        $clock = [Diagnostics.Stopwatch]::StartNew()
        $text = & $Cli eval $Path --summary --profile --json @policy
        $clock.Stop()
        if ($LASTEXITCODE) { throw "Build failed: $Name $text" }
        $report = $text | ConvertFrom-Json -AsHashtable
        $p = $report.profile
        if (!$report.valid -or $report.parts -or $report.part_count -ne $Count -or $p.occurrences -ne $Count -or
            $p.unique_geometry -ne $Unique -or $p.worker_build_peak_rss_bytes -le 0 -or
            ($report.assembly -and $report.assembly.dof -ne $Dof)) { throw "Invalid build/profile: $Name $text" }
        [pscustomobject]@{wall=$clock.Elapsed.TotalMilliseconds; build=$p.build_ms; rss=$p.worker_build_peak_rss_bytes}
    }
    $wall = @($times.wall | Sort-Object); $build = @($times.build | Sort-Object)
    $median = [int][math]::Floor(($Samples-1)/2); $other = $Samples-1-$median
    $p95 = [int][math]::Ceiling(0.95*$Samples)-1
    $row = [pscustomobject]@{case=$Name; occurrences=$Count; unique=$Unique; definitions_built=$p.definitions_built;
        wall_median_ms=[math]::Round(($wall[$median]+$wall[$other])/2,2); wall_p95_ms=[math]::Round($wall[$p95],2);
        build_median_ms=[math]::Round(($build[$median]+$build[$other])/2,2); build_p95_ms=[math]::Round($build[$p95],2);
        max_build_peak_mib=[math]::Round(($times.rss | Measure-Object -Maximum).Maximum/1MB,2)}
    Write-Host ($row | ConvertTo-Json -Compress)
    $row
}
$doctor = Invoke-Model @('doctor')
$rows = @(
    foreach ($n in 100,1000,5000,10000,12000) {
        $case = "repeat-$n"
        $path = Save-Model $case "part p=box(4,6,2);instance set1=place_array(p,linear($n,(10,0)),fixed=true)"
        Measure-Model $case $path $n 1
    }
    $path = Save-Model 'fasteners' 'part washer=cyl(4,1)|hole(d=3);instance fasteners=place_array(washer,grid(100,100,990,990),fixed=true)'
    Measure-Model 'fasteners' $path 10000 1
    $path = Save-Model 'distinct' (1..1000 | ForEach-Object { "part p$_=box($_,2,3)" })
    Measure-Model 'distinct' $path 1000 1000
    $path = Save-Model 'mates' (@('part p=box(1,1,1);instance pieces=place_array(p,linear(10000,(2,0)))') + (1..10000 | ForEach-Object { "mate g$_=ground(pieces_$_)" }))
    Measure-Model 'mates' $path 10000 1
    $path = Save-Model 'chain' (@('part p=box(1,1,1);instance links=place_array(p,linear(101,(1,0)));mate g=ground(links_1)') + (1..100 | ForEach-Object { "mate joint$_=mate_point(links_$_,links_$($_+1),pa=(2,0,0))" }))
    Measure-Model 'chain' $path 101 1 300
    $child = Save-Model 'child' 'part p=box(1,1,1);instance cells=place_array(p,linear(100,(2,0)),fixed=true)'
    $digest = (Get-FileHash -LiteralPath $child -Algorithm SHA256).Hash.ToLowerInvariant()
    $path = Save-Model 'modules' "external unit=asset(`"child.iforge`",assembly=true,sha256=`"$digest`");instance units=place_array(unit,linear(100,(0,2)),fixed=true)"
    Measure-Model 'modules' $path 10000 1
)
$results = [ordered]@{samples=$Samples; platform=$doctor.platform; budget=$doctor.budget; results=$rows}
$results | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8NoBOM -LiteralPath "$work/results.json"
if ($BuildOnly) { return }
$model = Join-Path $root 'examples/large-assembly.iforge'
$scene = Invoke-Model @('inspect',$model,'--query','{"kind":"scene","limit":1,"interference":true}')
if ($scene.total -ne 10000 -or $scene.interference.selected -ne 10000 -or $scene.interference.candidate_count -ne 0) { throw 'BVH mismatch' }
$local = Invoke-Model @('inspect',$model,'--query','{"kind":"scene","bounds":[[-496,-496,-2],[-494,-494,2]]}')
if ($local.objects.Count -ne 1 -or !$local.objects.tiles_1_1) { throw 'Spatial query mismatch' }
$bom = Invoke-Model @('inspect',$model,'--selection','tiles','--query','{"kind":"bom"}')
if ($bom.quantity -ne 10000 -or $bom.items.Count -ne 1) { throw 'BOM mismatch' }
$base = Join-Path $work 'all'
$build = Invoke-Model @('eval',$model,'--summary','--profile','--cache',"$work/cache",'--out',"$base.step",'--out',"$base.brep",'--out',"$base.png",'--out',"$base.fscene",'--out',"$base.stl")
if ($build.exports.Count -ne 5 -or $build.mesh_quality.Count -ne 3) { throw 'Incomplete delivery' }
foreach ($q in $build.mesh_quality) { if ($q.unique_meshes -ne 1 -or $q.triangles -ne 120000) { throw 'Mesh reuse mismatch' } }
$layout = Invoke-Model @('eval',$model,'--summary','--mode','layout','--cache',"$work/cache",'--out',"$work/layout.png")
if ($layout.verified -ne $false -or $layout.profile.cad_transfers -ne 0 -or $layout.profile.meshes_loaded -ne 1) { throw 'Layout reused exact CAD or reread meshes' }
$obj = Invoke-Model @('obj',"$base.fscene","$work/obj")
if ($obj.objects -ne 10000 -or $obj.triangles -ne 120000) { throw 'OBJ mismatch' }
$stl = Invoke-Model @('inspect',"$base.stl",'--query','{"kind":"export"}')
if (!$stl.checks.edge_topology -or $stl.connected_components -ne 10000 -or $stl.triangles -ne 120000) { throw 'STL mismatch' }
foreach ($ext in 'step','brep') {
    $check = Invoke-Model @('inspect',"$base.$ext",'--against',$model,'--query','{"kind":"export","offset":9999,"limit":2}')
    if (!$check.verified -or !$check.checks.summary_match -or $check.occurrences -ne 10000 -or $check.members.Count -ne 1 -or $check.comparison.pairs.Count -ne 1) { throw "$ext readback mismatch" }
    $ref = Invoke-Model @('inspect',"$base.$ext",'--sha256',$check.asset.sha256,'--query','{"kind":"reference","offset":9999,"limit":2}')
    if ($ref.members.Count -ne 1) { throw "$ext reference mismatch" }
    Write-Host "PASS $ext readback ($($check.occurrences) occurrences)"
}
$asset = Save-Model 'imported' "external group1=asset(`"all.brep`",assembly=true,sha256=`"$($check.asset.sha256)`");instance installed=place(group1)"
$group = Invoke-Model @('eval',$asset,'--summary')
if (!$group.valid -or $group.part_count -ne 10000) { throw 'Whole external assembly import mismatch' }
# Separate checks exceed the historical 1M-facet and 32 MiB adapter thresholds.
$washers = Invoke-Model @('eval',"$work/fasteners.iforge",'--summary','--out',"$work/washers.stl")
$facets = Invoke-Model @('inspect',"$work/washers.stl",'--query','{"kind":"export"}')
if ($washers.mesh_quality[0].unique_meshes -ne 1 -or $facets.triangles -le 1000000 -or
    $facets.triangles -ne $washers.mesh_quality[0].triangles -or $facets.connected_components -ne 10000 -or
    !$facets.checks.edge_topology) { throw 'Large STL mismatch' }
$wide = Invoke-Model @('eval',$model,'--set','columns=160','--summary','--out',"$work/wide.fscene")
$size = (Get-Item -LiteralPath "$work/wide.fscene").Length
$converted = Invoke-Model @('obj',"$work/wide.fscene","$work/wide-obj")
if ($size -le 32MB -or $converted.objects -ne 16000 -or $converted.triangles -ne $wide.mesh_quality[0].triangles) { throw 'Large OBJ mismatch' }
$results.large_outputs = [ordered]@{stl_triangles=$facets.triangles; stl_components=$facets.connected_components; scene_bytes=$size; obj_objects=$converted.objects; obj_triangles=$converted.triangles}
$results.delivery = $build.profile.outputs
$results.layout = $layout.profile
$results | ConvertTo-Json -Depth 8 | Set-Content -Encoding utf8NoBOM -LiteralPath "$work/results.json"
Write-Host "PASS assembly delivery: $work/results.json"
