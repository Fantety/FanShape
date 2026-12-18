#Requires -Version 7.2
param([ValidateRange(10,100000)][int]$Rounds=500)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$exe=Join-Path $root 'target/release/induforge.exe'
$info=[Diagnostics.ProcessStartInfo]::new($exe,'mcp')
$info.UseShellExecute=$false
$info.CreateNoWindow=$true
$info.RedirectStandardInput=$true
$info.RedirectStandardOutput=$true
$info.StandardInputEncoding=[Text.UTF8Encoding]::new($false)
$info.StandardOutputEncoding=[Text.UTF8Encoding]::new($false)
$client=[Diagnostics.Process]::Start($info)
$stats=@{ requests=0; samples=[Collections.Generic.List[object]]::new() }
function Invoke-SoakTool([string]$Name,[hashtable]$Arguments,[string]$ExpectedError='') {
    $stats.requests++
    $request=@{jsonrpc='2.0';id=$stats.requests;method='tools/call';params=@{name=$Name;arguments=$Arguments}}
    $client.StandardInput.WriteLine(($request | ConvertTo-Json -Compress -Depth 8))
    $response=$client.StandardOutput.ReadLine() | ConvertFrom-Json -AsHashtable -Depth 40
    if (!$response -or $response.id -ne $stats.requests -or $response.error) {throw "MCP failed at request $($stats.requests)"}
    $result=$response.result.structuredContent
    if (!$result -or [string]$result.error.code -ne $ExpectedError -or ($ExpectedError -and $result.state_changed)) {
        throw "Unexpected result at request $($stats.requests) $($result | ConvertTo-Json -Depth 8)"
    }
    return $result
}
function Get-SoakWorker {
    $child=Get-CimInstance Win32_Process -Filter "ParentProcessId=$($client.Id) AND Name='induforge.exe'"
    if (@($child).Count -ne 1 -or $child.ExecutablePath -ne $exe -or $child.CommandLine -notmatch '__worker') {throw 'Cannot identify test worker'}
    Get-Process -Id $child.ProcessId
}
function Add-SoakSample([int]$Round) {
    $worker.Refresh()
    $client.Refresh()
    $stats.samples.Add([ordered]@{round=$Round;worker=$worker.Id;worker_private=$worker.PrivateMemorySize64;worker_peak_working_set=$worker.PeakWorkingSet64;server_private=$client.PrivateMemorySize64})
}
$clock=[Diagnostics.Stopwatch]::StartNew()
try {
    $client.StandardInput.WriteLine('{"jsonrpc":"2.0","id":0,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"soak","version":"1"}}}')
    $null=$client.StandardOutput.ReadLine()
    $client.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
    $code="param d=4;part p=box(80,60,10)|fillet(vertical,3)|hole(d=d,at=grid(2,2,60,40),tag=mounts);part fixed=pipe(10,5,5)"
    $initial=Invoke-SoakTool eval @{code=$code}
    $worker=Get-SoakWorker
    Add-SoakSample 0
    for ($i=1;$i -le $Rounds;$i++) {
        $diameter=4+($i%7)*0.25
        $ok=Invoke-SoakTool eval @{set=@{d=$diameter}}
        $bad=Invoke-SoakTool eval @{set=@{d=-1}} E_TYPE
        $state=Invoke-SoakTool inspect @{lint=$true}
        $volume=48000-90*(4-[Math]::PI)-10*[Math]::PI*$diameter*$diameter
        if ($ok.revision -ne ($i+1) -or $bad.revision -ne $ok.revision -or $state.revision -ne $ok.revision -or
            $state.params.d -ne $diameter -or $state.parts.fixed.volume -ne $initial.parts.fixed.volume -or
            $ok.reused_features.p -ne 2 -or [Math]::Abs($state.parts.p.volume-$volume) -gt 1e-6*$volume) {
            throw "Geometry or transaction drift at round $i"
        }
        if ($i%10 -eq 0 -or $i -eq $Rounds) { Add-SoakSample $i }
        if ($i -eq [Math]::Floor($Rounds/2)) {
            # Only the verified child created above is intentionally stopped.
            $worker.Kill()
            $worker.WaitForExit()
            $null=Invoke-SoakTool eval @{set=@{d=8}} E_KERNEL
            $restored=Invoke-SoakTool inspect @{lint=$true}
            if ($restored.revision -ne $state.revision -or $restored.parts.p.volume -ne $state.parts.p.volume) {throw 'Unexpected recovery state'}
            $worker=Get-SoakWorker
            Add-SoakSample $i
        }
    }
} finally {
    $client.StandardInput.Close()
    if (!$client.WaitForExit(5000)) { $client.Kill($true) }
    $client.Dispose()
}
$stats.elapsed_seconds=$clock.Elapsed.TotalSeconds
$stats.rounds=$Rounds
$stats.recoveries=1
$stats | ConvertTo-Json -Depth 6
