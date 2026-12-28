#requires -Version 7.3
# CPU/quality matrix. Only opt in to a private source by passing -Model.
[CmdletBinding()]
param([string]$Cli,[string]$Model,[string]$WarmCache,[ValidateRange(1,2147483647)][int]$Member=1,
      [ValidateRange(0,2147483647)][int]$DisplayOnlyMember=0,
      [int[]]$CheckMembers=@(),[ValidateRange(1,1800000)][int]$MemberTimeoutMs=1000,
      [ValidateRange(1,100)][int]$Samples=7,[ValidateRange(0,256)][int[]]$Jobs=@(1,0),
      [ValidateSet('native','tree','cold','hot','redraw','readback','strict','isolation','deep','limited','partial')][string[]]$Cases=@('native','tree','hot'),
      [string]$ReadbackDirectory,[string]$ReferencePngDirectory)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
if (!$Cli) { $Cli=Join-Path $root $(if ($IsWindows) {'target/release/fanshape.exe'} else {'target/release/fanshape'}) }
$Cli=(Resolve-Path -LiteralPath $Cli).Path
if ($Model) { $Model=(Resolve-Path -LiteralPath $Model).Path }
if ('isolation' -in $Cases -and (!$Model -or !$DisplayOnlyMember)) {
    throw 'For isolation supply -Model and -DisplayOnlyMember, a drawable occurrence known to fail exact verification'
}
if (('deep' -in $Cases -or 'limited' -in $Cases) -and (!$Model -or !$CheckMembers.Count -or $CheckMembers.Count -gt 64 -or @($CheckMembers|Where-Object {$_ -lt 1}).Count)) {
    throw 'For deep/limited supply -Model and 1..64 positive occurrence IDs in -CheckMembers'
}
$work=Join-Path $root "target/bench/pipeline-$([guid]::NewGuid().ToString('N'))"
$null=New-Item -ItemType Directory -Path $work
Write-Host "Report directory: $work"
$report=@(); $hashes=@{}; $checks=@{}
$png=Join-Path $work 'view.png'
$script:cache=$null
$phaseKeys=@('step_index_ms','step_index_hits','step_parsed_entities','step_partition_imbalance','step_subset_joins','step_subset_fallbacks','step_subset_rejections',
    'parse_ms','child_parse_ms','worker_cpu_ms','child_worker_cpu_ms','mesh_local_attempts','mesh_faces_rebuilt','mesh_faces_reused','mesh_local_fallbacks','mesh_quality_rejections','mesh_faces_short_circuited','mesh_error_analysis_ms','mesh_local_hits')
function Invoke-Sample([string[]]$Command,[string]$CaseName) {
    $options=@('--json','--profile','--no-update-check')
    if ($j) { $options+=@('--jobs',"$j") }
    if ($script:cache) { $options+=@('--cad-cache',$script:cache) }
    $clock=[Diagnostics.Stopwatch]::StartNew()
    $text=& $Cli @Command @options
    $clock.Stop()
    if ($LASTEXITCODE) { throw "$Command failed: $text" }
    $r=$text | ConvertFrom-Json -AsHashtable -Depth 100
    if (!$r.profile -or $r.error) { throw "missing profile: $Command" }
    if ($r.mode -eq 'tree' -and (!$r.total -or $r.geometry_loaded)) { throw 'invalid tree' }
    if ($r.mode -eq 'export_check' -and !$r.verified) { throw 'failed independent readback' }
    if ($r.mode -eq 'reference' -and $r.members[0].status -ne 'verified') { throw 'select a valid -Member for the detail benchmark' }
    if ($r.mode -eq 'preview' -and ($r.verified -or !($r.meshed+$r.partial) -or $r.meshed+$r.failures.Count -ne $r.selected -or $r.meshed+$r.partial+$r.undrawable -ne $r.selected -or ($r.partial -and ($r.complete -or $r.quality.met_target)))) { throw 'unaccounted occurrences' }
    $p=$r.profile; $m=$p.phases
    if ($Command -contains '--redraw' -and ($m.raster_hits -or !$m.raster_ms)) { throw 'expected a fresh render' }
    $row=[ordered]@{wall_ms=$clock.Elapsed.TotalMilliseconds;build_ms=$p.build_ms;peak_bytes=$m.worker_peak_rss_bytes;
        occluded_blocks=$m.occluded_blocks;edge_samples=$m.recovery_edge_samples;primary_partition_ms=$m.primary_partition_ms;longest_child_partition_ms=$m.longest_child_partition_ms;tree_cores=$m.process_tree_average_cores;child_peak_bytes=$m.child_peak_rss_bytes;step_readers=$m.step_readers;step_join_ms=$m.step_join_ms;step_fallbacks=$m.step_serial_fallbacks;
        self_intersection_ms=$m.self_intersection_ms;deep_check_ms=$m.deep_check_ms;member_timeouts=$m.member_timeouts;recovery_ms=$m.recovery_ms;recovery_passes=$m.recovery_passes;recovery_hits=$m.recovery_hits;
        jobs=$p.jobs;mesh_ms=$m.mesh_ms;mesh_pipeline_ms=$m.mesh_pipeline_ms;mesh_queue_ms=$m.mesh_queue_ms;root_transfer_ms=$m.root_transfer_ms;avg_cores=$m.worker_average_cores;raster_ms=$m.raster_ms;restore_ms=$m.mesh_restore_ms;mesh_hits=$m.mesh_hits;raster_hits=$m.raster_hits;deep_checks=$m.deep_checks;validation_reuses=$m.validation_reuses;mesh_passes=$m.mesh_passes;conversions=$m.conversions;cache_hits=$m.cache_hits;phases=$m}
    foreach ($key in $phaseKeys) { $row[$key]=$m[$key] }
    if ($CaseName -like 'strict-*') {
        if (!$r.asset.solids -or $r.members.Count -ne $r.asset.solids -or $m.step_readers) {throw 'strict map missing or using a browse partition'}
        for ($i=0;$i -lt $r.members.Count;$i++) {
            $memberRow=$r.members[$i]
            if ($memberRow.member -ne $i+1 -or !$memberRow.validation.self_intersection_checked -or $memberRow.summary.solids -ne 1) {throw "invalid strict member $i"}
        }
        # Check the entire ordered receipt without putting thousands of
        # summaries into every benchmark row. Compare only like formats.
        $proof=ConvertTo-Json -Depth 16 -InputObject $r.members -Compress
        if ($checks[$CaseName] -and $checks[$CaseName] -ne $proof) {throw "strict member mismatch in $CaseName"}
        $checks[$CaseName]=$proof
        $row.solids=$r.asset.solids
        $row.source_sha256=$r.asset.sha256
    }
    if ($Command -contains $png) {
        $row.png_sha256=(Get-FileHash -LiteralPath $png).Hash
        $row.quality=if ($r.mode -eq 'preview') { $r.quality } else { $r.mesh_quality[0] }
        if (!$row.quality -or $row.quality.target_mm -ne 0.05) { throw 'missing quality or unexpected mesh target' }
        if ($r.mode -eq 'preview') {
            $row.improved=$r.improved; $row.recovery_attempts=$r.quality.recovery_attempts; $row.diagnostics=$r.mesh_diagnostics
            foreach ($diag in $r.mesh_diagnostics) {
                # Older releases do not provide final candidate provenance.
                if (!$diag.Contains('final_mesh')) { continue }
                $final=$diag.final_mesh
                if ($final.source -notin 'ordinary','ordinary_local','recovery','none' -or
                    ($diag.selected -ne ($final.source -eq 'recovery')) -or
                    ($final.source -eq 'none' -and ($final.evidence -or $null -ne $final.estimated_mm))) {throw 'inconsistent final mesh source'}
                foreach ($face in $final.evidence.rebuilt) {
                    $a=$face.analysis
                    if ($face.triangles -le 0 -or $a.local_rounds -notin 1,2 -or $a.before_mm -le $face.estimated_mm -or
                        $null -eq $a.spatial_sample_mm -or $null -eq $a.uv_interpolation_mm -or $null -eq $face.estimated_mm -or
                        $face.estimated_mm -gt 0.05 -or $a.spatial_sample_mm -gt 0.05 -or $a.uv_interpolation_mm -gt 0.05) {throw 'unproven local mesh change'}
                }
            }
            $row.recovered=$r.recovered; $row.partial=$r.partial; $row.undrawable=$r.undrawable; $row.unmet=@($r.quality.unmet_members).Count
            $row.verified=$r.verified; $row.complete=$r.complete; $row.meshed=$r.meshed; $row.failed_members=@($r.failures | ForEach-Object {$_.member})
            $row.source_sha256=$r.asset.sha256; $row.selected=$r.selected; $row.total=$r.total
        }
    }
    if ($r.mode -eq 'batch' -and $CaseName -in 'deep','limited') {
        if ($r.results.Count -ne $CheckMembers.Count) {throw 'missing member checks'}
        $row.checks=@(for ($idx=0;$idx -lt $CheckMembers.Count;$idx++) {
            $entry=$r.results[$idx].members[0]
            if ($entry.member -ne $CheckMembers[$idx] -or !$entry.status -or ($entry.status -eq 'verified' -and !$entry.validation.self_intersection_checked)) {throw 'invalid check result'}
            if ($entry.error.code -eq 'E_CHECK_TIMEOUT' -and ($CaseName -ne 'limited' -or $entry.status -ne 'indeterminate' -or $entry.validation -or $entry.summary)) {throw 'unsafe timeout result'}
            if ($CaseName -eq 'deep' -and $entry.status -eq 'indeterminate') {throw 'strict check was indeterminate'}
            [ordered]@{member=$entry.member;status=$entry.status;code=$entry.error.code;summary=$entry.summary}
        })
        if ($CaseName -eq 'deep') {
            $proof=ConvertTo-Json -Depth 12 -InputObject $row.checks -Compress
            if ($checks.deep -and $proof -ne $checks.deep){throw 'serial and parallel exact check mismatch'}
            $checks.deep=$proof
        }
    } elseif ($r.mode -eq 'batch') {
        $valid=$r.results[0].members[0]; $bad=$r.results[1].members[0]
        if ($valid.status -ne 'verified' -or $valid.member -ne $Member -or $bad.status -ne 'unavailable' -or
            $bad.member -ne $DisplayOnlyMember -or $bad.error.code -ne 'E_INVALID_SOLID') { throw 'failed exact isolation gate' }
        $row.verified_member=$valid.member; $row.unverified_member=$bad.member; $row.rejection=$bad.error.code
    }
    $row
}
function Measure-Case([string]$Name,[string[]]$Command,[switch]$Cold,[switch]$Prime) {
    if ($Prime) { $null=Invoke-Sample $Command $Name }
    $runs=for ($i=0;$i -lt $Samples;$i++) {
        if ($Cold) { $script:cache=Join-Path $work "$Name-$j-$i" }
        $r=Invoke-Sample $Command $Name
        if ($Name -eq 'isolation-display' -and ($r.meshed -ne 2 -or $r.selected -ne 2 -or $r.verified)) { throw 'expected both selected occurrences to be drawable but not certified' }
        if ($Name -in 'preview-hot','local-hot' -and $r.raster_hits -ne 1) { throw "missing raster hit: $Name" }
        if ($r.png_sha256) {
            $group=if ($Name -like 'preview-*') {'preview'} elseif ($Name -like 'local-*') {'local'} else {$Name}
            if ($ReferencePngDirectory -and (Test-Path -LiteralPath "$ReferencePngDirectory/$Name.png")) {
                $baseline=(Get-FileHash -LiteralPath "$ReferencePngDirectory/$Name.png").Hash
                if ($baseline -ne $r.png_sha256) { throw "reference PNG mismatch: $Name" }
            }
            $quality=ConvertTo-Json -Depth 16 -Compress -InputObject @($r.source_sha256,$r.meshed,$r.complete,$r.failed_members,$r.quality,$r.diagnostics)
            if ($checks[$group] -and $checks[$group] -ne $quality) { throw "mesh receipt mismatch in $Name (run $i, jobs $j)" }
            $checks[$group]=$quality
            if ($hashes[$group] -and $hashes[$group] -ne $r.png_sha256) { throw "PNG mismatch in $Name (run $i, jobs $j)" }
            $hashes[$group]=$r.png_sha256
        }
        if ($Cold) { Write-Host ("{0} jobs={1} sample {2}/{3}: {4:N0} ms" -f $Name,$j,($i+1),$Samples,$r.wall_ms) }
        ConvertTo-Json -Depth 20 -Compress -InputObject $r | Add-Content -LiteralPath "$work/$Name-$j.jsonl" -Encoding utf8NoBOM
        $r
    }
    $row=[ordered]@{case=$Name;jobs=if($j){$j}else{'auto'};samples=$Samples}
    foreach ($key in $phaseKeys + @('wall_ms','build_ms','peak_bytes','child_peak_bytes','tree_cores','occluded_blocks','edge_samples','primary_partition_ms','longest_child_partition_ms','step_join_ms','step_readers','step_fallbacks','recovery_ms','recovery_passes','recovery_hits','self_intersection_ms','deep_check_ms','member_timeouts','recovered','improved','recovery_attempts','partial','undrawable','unmet','deep_checks','validation_reuses','mesh_passes','cache_hits','conversions','avg_cores','mesh_ms','mesh_pipeline_ms','mesh_queue_ms','root_transfer_ms','raster_ms','restore_ms','mesh_hits','raster_hits')) {
        $v=@($runs|ForEach-Object {$_[$key]}|Where-Object {$null -ne $_}|Sort-Object)
        if (!$v.Count) { continue }
        $mid=[int][Math]::Floor(($v.Count-1)/2)
        $row["${key}_median"]=($v[$mid]+$v[$v.Count-1-$mid])/2
        $row["${key}_p95"]=$v[[int][Math]::Ceiling($v.Count*0.95)-1]
    }
    if ($script:cache) { $row.cache_bytes=(Get-ChildItem -LiteralPath $script:cache -Recurse -File|Measure-Object Length -Sum).Sum }
    Write-Host ($row|ConvertTo-Json -Compress)
    $row.runs=@($runs); $script:report+=$row
    ConvertTo-Json -InputObject $script:report -Depth 20|Set-Content -LiteralPath "$work/report.json" -Encoding utf8NoBOM
}
foreach ($j in $Jobs) {
    $script:cache=$null
    if ('native' -in $Cases) {
        1..1000 | ForEach-Object {"part p$_=box($_,2,3)"} | Set-Content -LiteralPath "$work/distinct.iforge" -Encoding utf8NoBOM
        Measure-Case 'rotation' @('eval','--code','part p=cyl(4,1)|hole(d=3);instance arr=place_array(p,grid(25,40,240,390),frame=datum((0,0,0),(0.8,0.6,0),(-0.6,0.8,0)),fixed=true)','--summary')
        Measure-Case 'repeated' @('eval',"$root/examples/large-assembly.iforge",'--summary')
        Measure-Case 'distinct' @('export',"$work/distinct.iforge",'--out',$png)
        Measure-Case 'pattern' @('eval','--code','param radius=2;part p=box(120,100,10)|cut(cyl(radius,12),at=grid(7,5,100,80))','--summary')
        foreach ($modelName in 'function-ring','plate') { Measure-Case $modelName @('export',"$root/examples/$modelName.iforge",'--out',$png) }
        foreach ($modelName in 'plate','machined-insert') { Measure-Case "$modelName-analysis" @('inspect',"$root/examples/$modelName.iforge",'--query','{"kind":"structure","mode":"full"}') }
    }
    if ('readback' -in $Cases -or 'strict' -in $Cases) {
        if (!$ReadbackDirectory){ throw 'Supply -ReadbackDirectory with all.step and all.brep from benchmark-assembly.ps1' }
        foreach ($ext in 'step','brep') {
            $inspectFile=@('inspect',"$ReadbackDirectory/all.$ext")
            if ('readback' -in $Cases) {Measure-Case "readback-$ext" ($inspectFile+@('--query','{"kind":"export","limit":1}'))}
            if ('strict' -in $Cases) {Measure-Case "strict-$ext" $inspectFile}
        }
    }
    if (!$Model) {continue}
    $tree=@('inspect',$Model,'--query','{"kind":"tree"}')
    $draw=@('preview',$Model,'--out',$png)
    if ('tree' -in $Cases) {Measure-Case 'tree-cold' $tree -Cold; Measure-Case 'tree-hot' $tree}
    if ('cold' -in $Cases) {Measure-Case 'preview-cold' $draw -Cold}
    if ('hot' -in $Cases -or 'redraw' -in $Cases -or 'isolation' -in $Cases -or 'deep' -in $Cases -or 'limited' -in $Cases -or 'partial' -in $Cases) {
        if ($WarmCache) { $script:cache=$WarmCache } elseif ('cold' -notin $Cases) { $script:cache=Join-Path $work 'warm' }
        if ('deep' -in $Cases -or 'limited' -in $Cases) {
            $batch=ConvertTo-Json -Depth 6 -Compress -InputObject @{kind='batch';queries=@($CheckMembers|ForEach-Object {@{kind='reference';member=$_}})}
            $inspect=@('inspect',$Model,'--query',$batch)
            if ('deep' -in $Cases) {Measure-Case 'deep' $inspect -Prime}
            if ('limited' -in $Cases) {Measure-Case 'limited' ($inspect+@('--member-timeout-ms',"$MemberTimeoutMs")) -Prime}
        }
        if ('partial' -in $Cases) {Measure-Case 'partial' ($draw+@('--show-partial','--redraw')) -Prime}
        if ('isolation' -in $Cases) {
            $query=ConvertTo-Json -Depth 5 -Compress -InputObject @{kind='batch';queries=@(@{kind='reference';member=$Member},@{kind='reference';member=$DisplayOnlyMember})}
            Measure-Case 'isolation-check' @('inspect',$Model,'--query',$query) -Prime
            Measure-Case 'isolation-display' ($draw+@('--redraw','--view','iso','--selection',"member_$Member",'--selection',"member_$DisplayOnlyMember")) -Prime
        }
        if ('redraw' -in $Cases) {
            Measure-Case 'preview-redraw' ($draw+@('--redraw')) -Prime
            Measure-Case 'local-redraw' ($draw+@('--redraw','--selection',"member_$Member")) -Prime
        }
        if ('hot' -notin $Cases) { continue }
        Measure-Case 'preview-hot' $draw -Prime
        Measure-Case 'reference-hot' @('inspect',$Model,'--query',('{"kind":"reference","member":'+$Member+',"detail":{"kind":"features"}}')) -Prime
        Measure-Case 'local-hot' ($draw+@('--selection',"member_$Member")) -Prime
    }
}
