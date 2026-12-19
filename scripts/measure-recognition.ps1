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
        @{name='stepped'; model='box(40,40,20)|hole(d=5,cbore=10,cbdepth=4)'; ambiguous=$true}
        @{name='tapered'; model='box(40,40,20)|hole(d=5,csink=10)'; ambiguous=$true}
    )
    $formats = 'native','step','brep'
    $labels = [ordered]@{}
    foreach ($label in 'through','blind','boss','linear','rectangular','circular') {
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
                $label = if ($f.type -eq 'boss') { 'boss' } else { $f.kind }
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
