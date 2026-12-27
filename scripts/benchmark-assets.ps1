#Requires -Version 7.3
param([ValidateRange(1,30)][int]$Samples = 3)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/benchmark-cli.ps1"
$root = Split-Path $PSScriptRoot
$exe = (Get-Item -LiteralPath "$root/target/dist/skills/fanshape/bin/fanshape.exe").FullName
$work = (New-Item -Type Directory -Path "$root/target/bench/assets-$([guid]::NewGuid().ToString('N'))" -Force).FullName
$rows = [Collections.Generic.List[object]]::new()
$stats = @{ id=0 }
function Measure-Model([string]$Label, [string]$Name, [hashtable]$Arguments) {
    $data = Invoke-BenchmarkCli $Name $Arguments $Label
    $rows.Add([ordered]@{
        sample=$sample; instances=$n; operation=$Label; elapsed_ms=$stats.elapsed
        structured_utf8_bytes=$stats.bytes
        snapshot_ms=$data.profile.asset_snapshot_ms; pinned_files=$data.profile.pinned_files
        source_io=$data.profile.asset_io; load=$data.profile.assets; layout_transfers=$data.profile.cad_transfers
        layout_meshes=$data.profile.meshes_loaded; rebuilt=$data.rebuilt
    })
    return $data
}
foreach ($height in 5,8) {
    $null = & $exe eval --code "part p=cyl(4,$height)|hole(d=3)" --out "$work/$height.step" --json
    if ($LASTEXITCODE) { throw 'Source export failed' }
}
$digest = (Get-FileHash -LiteralPath "$work/5.step").Hash.ToLowerInvariant()
$newDigest = (Get-FileHash -LiteralPath "$work/8.step").Hash.ToLowerInvariant()
foreach ($sample in 1..$Samples) {
    foreach ($n in 1,10,100) {
        $source = 'external pin=asset("5.step",member=1,sha256="'+$digest+'");param pitch=12;'
        foreach ($i in 1..$n) {
            $x = ($i-1)%10
            $y = [math]::Floor(($i-1)/10)
            $source += "instance i$i=place(pin,at=(pitch*$x,pitch*$y,0));"
        }
        $cache = "cache-$sample-$n"
        $cold = Measure-Model cold eval @{code=$source;profile=$true}
        $load = $cold.profile.assets
        if ($cold.profile.asset_io.files -ne 1 -or $load.catalogs -ne 1 -or $load.members -ne 1 -or $load.definitions -ne 1 -or $cold.parts.Count -ne $n) { throw 'Duplicate transfer or missing instances' }
        $move = Measure-Model move eval @{set=@{pitch=14};profile=$true}
        if ($move.parts.Count -ne $n -or $move.params.pitch -ne 14) { throw 'Incorrect parameter edit' }
        $null = Measure-Model preprocess eval @{code=$source;cache=$cache;profile=$true}
        $bom = Measure-Model quantity inspect @{query=@{kind='bom'}}
        if ($bom.quantity -ne $n -or $bom.items.Count -ne 1) { throw 'Wrong BOM' }
        $diff = Measure-Model trial inspect @{query=@{kind='asset_diff';name='pin';path='8.step';member=1}}
        if (!$diff.buildable -or $diff.candidate_sha256 -ne $newDigest) { throw 'Invalid candidate' }
        $null = Measure-Model refresh eval @{asset_updates=@{pin=@{path='8.step';sha256=$newDigest;member=1}};profile=$true}
        $restored = Measure-Model reopen inspect @{}
        if ($restored.parts.Count -ne $n -or [math]::Abs($restored.parts.i1.size[2]-8) -gt 0.001) { throw 'Incorrect saved design' }
        $layout = Measure-Model layout eval @{code=$source;cache=$cache;mode='layout';set=@{pitch=14}}
        $png = Measure-Model preview eval @{code=$source;cache=$cache;mode='layout';out=@('preview.png');size=512;view='iso'}
        if ($layout.verified -ne $false -or $layout.revision -ne 0 -or $layout.profile.meshes_loaded -ne 0 -or $png.profile.meshes_loaded -ne 1 -or $png.profile.cad_transfers -ne 0) { throw 'Unexpected layout capability or load' }
    }
}
$report = "$root/target/bench/assets.json"
[ordered]@{samples=$Samples;calls=$stats.id;work=$work;rows=$rows} | ConvertTo-Json -Depth 30 | Set-Content -Encoding utf8 -LiteralPath $report
Write-Host "PASS $($stats.id) calls: $report"
