# Structural recognition uses independent labels, never feature/face numbers
# from another read. Each annotation describes one expected group or absence.
function Measure-Structure([array]$Cases) {
    $scores = [ordered]@{}
    $failures = @()
    $reads = 0
    foreach ($case in $Cases) {
        $type = $case.type
        if ($type -notin 'coaxial','symmetry','hole_system','repetition','thickness') { throw 'Unknown relation type' }
        if (!$scores.Contains($type)) {
            $scores[$type] = [ordered]@{tp=0;fp=0;fn=0;observed=0;uncertain=0;members=0;matched=0;max_error_mm=0.0}
        }
        $m = $scores[$type]
        if ($case.file) {
            $formats = @('external')
        } else {
            $code = Get-Content -Raw -Encoding UTF8 -LiteralPath "$root/examples/$($case.name).iforge"
            $null = Invoke-Model eval @{code=$code;out=@('structure.step','structure.brep')} ''
            $formats = 'native','step','brep'
        }
        foreach ($format in $formats) {
            $reads++
            $request = @{query=@{kind='relations';type=$type;detail=$true;limit=128}}
            if ($type -eq 'symmetry') { $request.query.mode = 'full' }
            if ($format -eq 'external') {
                $request.file = (Resolve-Path -LiteralPath $case.file).Path
                if ($case.member) { $request.member = $case.member }
                if ($case.sha256) { $request.sha256 = $case.sha256 }
            } elseif ($format -ne 'native') { $request.file = "structure.$format" }
            $rows = @()
            do {
                $page = Invoke-Model inspect $request ''
                $rows += $page.relations
                if ($page.asset) { $request.sha256 = $page.asset.sha256 }
                $request.query.offset = $page.next_offset
            } while ($null -ne $page.next_offset)
            if ($case.kind) { $rows = @($rows | Where-Object kind -EQ $case.kind) }
            if ($case.feature) { $rows = @($rows | Where-Object feature_type -EQ $case.feature) }
            if ($type -eq 'symmetry') { $rows = @($rows | Where-Object scope -EQ 'feature_group') }
            $m.observed += $rows.Count
            $m.uncertain += @($rows | Where-Object { $_.status -eq 'uncertain' -or $_.solid_check -eq 'uncertain' }).Count
            $want = if ($case.absent) { 0 } else { 1 }
            $matched = $false
            foreach ($r in $rows) {
                $m.max_error_mm = [math]::Max($m.max_error_mm,[double]$r.max_error_mm)
                if ($type -eq 'thickness') {
                    if ($r.status -ne 'verified') { continue }
                    $m.members++
                    $predicted = 0.0
                    for ($j=0;$j -lt 3;$j++) { $predicted += [math]::Abs($r.direction[$j])*$case.size[$j] }
                    $errorMm = [math]::Abs($r.thickness-$predicted)
                    $m.max_error_mm = [math]::Max($m.max_error_mm,$errorMm)
                    if ($errorMm -le 0.001) { $m.matched++; $matched=$true }
                    continue
                }
                if ($matched -or $r.status -ne 'verified' -or !$want) { continue }
                if ($type -eq 'symmetry' -and ($r.order -ne $case.order -or $r.solid_check -ne $case.solid)) { continue }
                $points = @()
                switch ($type) {
                    'coaxial' { foreach ($seg in $r.outer_segments) { $points += ,@($seg.range[0],$seg.range[1],$seg.diameter) } }
                    'hole_system' { foreach ($h in $r.members) { $points += ,@($h.center[0],$h.center[1],$h.diameter) } }
                    'repetition' { $points = $r.evidence.anchors }
                    'symmetry' {
                        $pairs = $r.evidence.mapping
                        $left = @($pairs | ForEach-Object { $_[0] } | Sort-Object -Unique)
                        $right = @($pairs | ForEach-Object { $_[1] } | Sort-Object -Unique)
                        $m.members += $case.members
                        if ($pairs.Count -eq $case.members -and $left.Count -eq $pairs.Count -and !(Compare-Object $left $right) -and !(Compare-Object $left $r.members)) {
                            $m.matched += $pairs.Count; $matched = $true
                        }
                    }
                }
                if ($type -eq 'symmetry') { continue }
                $m.members += [math]::Max($case.points.Count,$points.Count)
                $used = @{}
                foreach ($expected in $case.points) {
                    for ($j=0;$j -lt $points.Count;$j++) {
                        if ($used.ContainsKey($j)) { continue }
                        $delta = 0.0
                        for ($c=0;$c -lt 3;$c++) { $delta=[math]::Max($delta,[math]::Abs($points[$j][$c]-$expected[$c])) }
                        if ($delta -le 0.001) {
                            $used[$j]=$true; $m.matched++; $m.max_error_mm=[math]::Max($delta,$m.max_error_mm); break
                        }
                    }
                }
                $matched = $used.Count -eq $points.Count -and $used.Count -eq $case.points.Count
            }
            $hits = [int]$matched
            $got = if ($type -eq 'thickness') { [int]($rows.Count -gt 0) } else { $rows.Count }
            $m.tp+=$hits; $m.fp+=($got-$hits); $m.fn+=($want-$hits)
            if ($hits -ne $want -or $got -ne $want) { $failures += "$($case.name)/$format/$type" }
        }
    }
    foreach ($m in $scores.Values) {
        $m.precision = if ($m.tp+$m.fp) { $m.tp/($m.tp+$m.fp) }
        $m.recall = if ($m.tp+$m.fn) { $m.tp/($m.tp+$m.fn) }
        $m.uncertain_rate = if ($m.observed) { $m.uncertain/$m.observed }
        $m.member_accuracy = if ($m.members) { $m.matched/$m.members }
        if ($m.members -ne $m.matched -or $m.max_error_mm -gt 0.001) { $failures += 'member or residual mismatch' }
    }
    return [ordered]@{cases=$Cases.Count;reads=$reads;by_type=$scores;failures=$failures}
}
function Get-StructureLabels {
    @(
        @{name='shaft';type='coaxial';kind='stepped_shaft';points=@(@(0,20,20),@(20,55,30),@(55,90,20))}
        @{name='keyed-flange';type='symmetry';kind='rotational';order=6;solid='rejected';members=6}
        @{name='flange';type='symmetry';kind='rotational';order=6;solid='verified';members=6}
        @{name='mixed-mount';type='hole_system';points=@(@(-22,25,6),@(0,25,6),@(22,25,6),@(-26,-25,6),@(0,-25,6),@(26,-25,6),@(-42,0,5),@(42,0,5),@(15,2,3))}
        @{name='repeated-bosses';type='repetition';feature='boss';points=@(@(-24,12,4),@(0,12,4),@(24,12,4))}
        @{name='repeated-bosses';type='repetition';feature='patch';points=@(@(-24,-12,4),@(0,-12,4),@(24,-12,4))}
        @{name='repeated-seats';type='repetition';feature='slot';points=@(@(-26,12,5),@(0,12,5),@(26,12,5))}
        @{name='mixed-mount';type='coaxial';kind='stepped_shaft';absent=$true}
        @{name='mixed-mount';type='repetition';feature='boss';absent=$true}
        @{name='wall-block';type='thickness';size=@(40,30,6)}
    )
}
