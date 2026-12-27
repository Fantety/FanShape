#Requires -Version 7.3
param([ValidateRange(10,100000)][int]$Rounds=500)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/benchmark-cli.ps1"
$root = Split-Path $PSScriptRoot
$exe = Join-Path $root 'target/dist/skills/fanshape/bin/fanshape.exe'
$work = (New-Item -Type Directory -Path "$root/target/bench/soak-$([guid]::NewGuid().ToString('N'))" -Force).FullName
$stats = @{id=0;expectedFailures=0}
$clock = [Diagnostics.Stopwatch]::StartNew()
$code = 'param d=4;part p=box(80,60,10)|fillet(vertical,3)|hole(d=d,at=grid(2,2,60,40),tag=mounts);part fixed=pipe(10,5,5)'
$initial = Invoke-BenchmarkCli eval @{code=$code} initial
for ($i=1; $i -le $Rounds; $i++) {
    $diameter = 4+($i%7)*0.25
    $null = Invoke-BenchmarkCli eval @{set=@{d=$diameter}} edit
    $saved = Join-Path $work $stats.source
    $hash = (Get-FileHash -LiteralPath $saved).Hash
    $bad = Invoke-BenchmarkCli eval @{set=@{d=-1}} invalid
    $state = Invoke-BenchmarkCli lint @{} lint
    $volume = 48000-90*(4-[Math]::PI)-10*[Math]::PI*$diameter*$diameter
    if ($bad.error.code -ne 'E_TYPE' -or (Get-FileHash -LiteralPath $saved).Hash -ne $hash -or !$state.lint -or
        $state.params.d -ne $diameter -or $state.parts.fixed.volume -ne $initial.parts.fixed.volume -or
        [Math]::Abs($state.parts.p.volume-$volume) -gt 1e-6*$volume) { throw "Geometry or file drift at round $i" }
}
[ordered]@{rounds=$Rounds;calls=$stats.id;rejections=$stats.expectedFailures;elapsed_seconds=$clock.Elapsed.TotalSeconds} | ConvertTo-Json
