# Called by benchmark.ps1 with its live MCP client. Labels are independent of
# topology IDs and evaluated against each solid, never pooled before matching.
function Measure-Recognition {
    $samples = @(
        @{name='split'; model='box(40,40,10)|cut(extrude(profile([(3,0),arc((0,3),(-3,0)),arc((0,-3),(3,0))]),16,z0=-8))'; through=1}
        @{name='turned'; model='box(60,50,14)|add(cyl(4,6,z0=6)|move(12,0,0))|cut(cyl(2.5,8,z0=1))|mirror(x)|rotate(y,46)|rotate(z,31)'; blind=1; boss=1}
        @{name='line'; model='box(80,50,10)|hole(d=3,at=linear(4,step=(9,0)))'; through=4; linear=1}
        @{name='grid'; model='box(70,50,10)|hole(d=4,depth=5,at=grid(3,2,36,20))|rotate(x,37)'; blind=6; rectangular=1}
        @{name='circle'; model='cyl(35,13)|hole(d=5,at=radial(7,r=21,angle=17))|mirror(y)'; through=7; circular=1}
        @{name='irregular'; model='box(50,50,8)|hole(d=2,at=[(0,0),(5,0),(10,0),(15.02,0)])'; through=4}
        @{name='bare-cylinder'; model='cyl(7,25)'}
        @{name='crossing'; model='box(40,40,20)|hole(d=8)|cut(cyl(4,50)|rotate(y,90))'; ambiguous=$true}
        @{name='open-wall'; model='box(40,40,20)|cut(cyl(5,30,at=(20,0,0)))'; ambiguous=$true}
        @{name='stepped'; model='box(40,40,20)|hole(d=5,cbore=10,cbdepth=4)'; counterbore=1}
        @{name='tapered'; model='box(40,40,20)|hole(d=5,csink=10,angle=82,depth=14)|rotate(y,43)'; countersink=1}
        @{name='heads'; model='box(80,60,12)|hole(d=5,cbore=9,cbdepth=5,at=grid(3,2,40,30))|mirror(z)'; counterbore=6; rectangular=1}
        @{name='eccentric'; model='box(40,40,20)|hole(d=4)|cut(cyl(6,6,at=(1,0,8)))'; ambiguous=$true}
        @{name='multilevel'; model='box(40,40,20)|hole(d=4,cbore=9,cbdepth=6)|cut(cyl(6,6,z0=7))'; ambiguous=$true}
        @{name='both-ends'; model='box(50,40,20)|hole(d=4,cbore=8,cbdepth=4)|cut(cyl(4,5,z0=-11))'; ambiguous=$true}
        @{name='no-bore'; model='box(40,40,20)|cut(cone(2,5,30))'}
        @{name='guide'; model='box(50,32,12)|slot(26,8,depth=6)|mirror(x)|rotate(z,24)'; slot_obround=1}
        @{name='guide-through'; model='box(44,32,12)|slot(18,6)|rotate(x,76)'; slot_obround=1}
        @{name='key'; model='box(50,32,12)|pocket(rect(24,9),5)'; slot_rectangular=1}
        @{name='groove'; model='box(40,40,10)|cut(box(10,42,10,z0=0))|mirror(z)'; slot_rectangular=1}
        @{name='interrupted-guide'; model='box(50,30,10)|slot(24,8,depth=4)|cut(cyl(2,20,at=(8,4,0)))'; ambiguous=$true}
        @{name='seat'; model='box(50,40,10)|pocket(polygon([(-9,-5),(3,-5),(9,2),(5,8),(-5,8)]),5)|rotate(y,23)'; pocket_polygonal=1}
        @{name='round-corners'; model='box(50,40,10)|cut(box(16,16,10,z0=0)|fillet(vertical,3))'; pocket_profile=1}
        @{name='ledge'; model='box(52,32,18)|cut(box(26,40,12,at=(14,0,9)))|rotate(y,73)'; step_linear=1}
        @{name='shoulder'; model='cyl(15,12)|add(cyl(8,20,z0=4))'; step_shoulder=1; boss=1}
    )
    $formats = 'native','step','brep'
    $labels = [ordered]@{}
    foreach ($label in 'through','blind','counterbore','countersink','boss','linear','rectangular','circular','slot_obround','slot_rectangular','pocket_polygonal','pocket_profile','step_linear','step_shoulder') {
        $labels[$label] = [ordered]@{tp=0;fp=0;fn=0}
    }
    $walls = [ordered]@{standard=@{total=0;uncertain=0};ambiguous=@{total=0;uncertain=0}}
    $failures = @()
    $correct = 0
    foreach ($case in $samples) {
        $null = Invoke-Tool eval @{code="part sample=$($case.model)";out=@('recognition.step','recognition.brep')} ''
        foreach ($format in $formats) {
            $before = $failures.Count
            $argsForInspect = @{query=@{kind='features';limit=128;detail=$true}}
            if ($format -ne 'native') { $argsForInspect.file = "recognition.$format" }
            $page = Invoke-Tool inspect $argsForInspect ''
            if ($page.total -ne $page.features.Count) { throw 'Incomplete recognition corpus page' }
            $seen = @{}
            $bucket = if ($case.ambiguous) { $walls.ambiguous } else { $walls.standard }
            foreach ($f in $page.features) {
                if ($f.type -eq 'plane') { continue }
                if ($f.type -eq 'cylinder') {
                    $bucket.total++
                    if ($f.classification -eq 'uncertain') {
                        $bucket.uncertain++
                        if (!$f.evidence.uncertain_reason) { throw 'Missing uncertainty evidence' }
                    }
                    continue
                }
                $label = if ($f.type -in 'slot','pocket','step') { "$($f.type)_$($f.kind)" }
                    elseif ($f.type -eq 'boss') { 'boss' } else { $f.kind }
                if (!$labels.Contains($label)) { throw "Unknown recognition label $label" }
                $seen[$label]++
            }
            foreach ($label in $labels.Keys) {
                $want = [int]$case[$label]
                $got = [int]$seen[$label]
                $hits = [math]::Min($want,$got)
                $labels[$label].tp += $hits
                $labels[$label].fp += $got - $hits
                $labels[$label].fn += $want - $hits
                if ($want -ne $got) { $failures += "$($case.name)/$format/$label expected $want got $got" }
            }
            $uncertain = @($page.features | Where-Object classification -EQ 'uncertain').Count
            if ([bool]$case.ambiguous -ne ($uncertain -gt 0)) { $failures += "$($case.name)/$format/uncertainty" }
            if ($before -eq $failures.Count) { $correct++ }
        }
    }
    foreach ($m in $labels.Values) {
        $m.precision = if ($m.tp + $m.fp) { $m.tp / ($m.tp + $m.fp) }
        $m.recall = if ($m.tp + $m.fn) { $m.tp / ($m.tp + $m.fn) }
    }
    foreach ($w in $walls.Values) { $w.rate = if ($w.total) { $w.uncertain / $w.total } }
    $total = $samples.Count * $formats.Count
    return [ordered]@{synthetic_models=$samples.Count;formats=$formats;correct=$correct;total=$total;accuracy=($correct/$total);by_label=$labels;cylinders=$walls;failures=$failures}
}
