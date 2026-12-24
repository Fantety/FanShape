#Requires -Version 7.2
# Separate Windows worker processes for cold exact and cold layout measurements.
param([ValidateRange(1,30)][int]$Samples = 3)
$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Worker peak working-set collection requires Windows.' }
$root = Split-Path $PSScriptRoot
$exe = (Get-Item -LiteralPath "$root/target/release/fanshape.exe").FullName
$work = (New-Item -Type Directory -Path "$root/target/bench/assets-$([guid]::NewGuid().ToString('N'))" -Force).FullName
$rows = [Collections.Generic.List[object]]::new()
$stats = @{ id=0; calls=0 }
function Invoke-Rpc([string]$Method, [hashtable]$Params, [string]$Label) {
    $stats.id++
    $request = @{jsonrpc='2.0';id=$stats.id;method=$Method;params=$Params} | ConvertTo-Json -Depth 15 -Compress
    $timer = [Diagnostics.Stopwatch]::StartNew()
    $client.StandardInput.WriteLine($request)
    $response = $client.StandardOutput.ReadLine()
    $timer.Stop()
    $msg = $response | ConvertFrom-Json -AsHashtable -Depth 80
    if (!$msg -or $msg.id -ne $stats.id -or $msg.error) { throw "Protocol failure $response" }
    if (!$Label) { return }
    $stats.calls++
    $data = $msg.result.structuredContent
    if ($Label -eq 'workerLost') {
        if ($data.error.code -ne 'E_KERNEL') { throw 'Expected isolated worker failure' }
    } elseif ($msg.result.isError) { throw $msg.result.content[0].text }
    $structured = ConvertTo-Json -InputObject $data -Depth 80 -Compress
    $rows.Add([ordered]@{
        sample=$sample; instances=$n; operation=$Label; elapsed_ms=$timer.Elapsed.TotalMilliseconds
        structured_utf8_bytes=[Text.Encoding]::UTF8.GetByteCount($structured)
        snapshot_ms=$data.profile.asset_snapshot_ms; pinned_files=$data.profile.pinned_files
        source_io=$data.profile.asset_io; load=$data.profile.assets; layout_transfers=$data.profile.cad_transfers
        layout_meshes=$data.profile.meshes_loaded; rebuilt=$data.rebuilt
        worker_peak_bytes=$null; worker_working_set_bytes=$null
    })
    return $data
}
function Invoke-Tool([string]$Label,[string]$Name,[hashtable]$Arguments) {
    Invoke-Rpc 'tools/call' @{name=$Name;arguments=$Arguments} $Label
}
function Get-BenchWorker {
    $workers = @(Get-CimInstance Win32_Process -Filter "ParentProcessId = $($client.Id) AND Name = 'fanshape.exe'")
    if ($client.HasExited -or $workers.Count -ne 1 -or $workers[0].CommandLine -notmatch '__worker') { throw 'Missing unique benchmark worker' }
    $proc = Get-Process -Id $workers[0].ProcessId
    if ($proc.Path -ne $exe) { throw 'Unexpected child executable' }
    $rows[-1].worker_peak_bytes = $proc.PeakWorkingSet64
    $rows[-1].worker_working_set_bytes = $proc.WorkingSet64
    return $proc
}
function Invoke-Client([scriptblock]$Run) {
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
        Invoke-Rpc 'initialize' @{protocolVersion='2025-11-25';capabilities=@{};clientInfo=@{name='asset-bench';version='1'}} ''
        $client.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
        & $Run
    } finally {
        $client.StandardInput.Close()
        if (!$client.WaitForExit(10000)) { $client.Kill($true) }
        $client.Dispose()
    }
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
        Invoke-Client {
            $cold = Invoke-Tool cold eval @{code=$source;profile=$true}
            $null = Get-BenchWorker
            $load = $cold.profile.assets
            if ($cold.profile.asset_io.files -ne 1 -or $load.catalogs -ne 1 -or $load.members -ne 1 -or $load.definitions -ne 1 -or $cold.parts.Count -ne $n) { throw 'Duplicate transfer or missing instances' }
            $warm = Invoke-Tool warm eval @{code=$source;profile=$true}
            $move = Invoke-Tool move eval @{set=@{pitch=14};profile=$true}
            if ($move.profile.asset_io.files -ne 0 -or $warm.rebuilt.Count -or $move.rebuilt.Count -or $move.profile.assets.catalogs -ne 0) { throw 'Unexpected definition rebuild' }
            $null = Invoke-Tool preprocess eval @{code=$source;cache=$cache;profile=$true}
            $bom = Invoke-Tool quantity inspect @{query=@{kind='bom'}}
            if ($bom.quantity -ne $n -or $bom.items.Count -ne 1) { throw 'Wrong BOM' }
            $diff = Invoke-Tool trial inspect @{query=@{kind='asset_diff';name='pin';path='8.step';member=1}}
            if (!$diff.buildable -or $diff.candidate_sha256 -ne $newDigest) { throw 'Invalid candidate' }
            $null = Invoke-Tool refresh eval @{asset_updates=@{pin=@{path='8.step';sha256=$newDigest;member=1}};profile=$true}
            $worker = Get-BenchWorker
            $worker.Kill()
            $worker.WaitForExit()
            $null = Invoke-Tool workerLost inspect @{}
            $restored = Invoke-Tool recovery inspect @{}
            # The supervisor may already replay before returning E_KERNEL.
            $rows[-1].recovery_total_ms = $rows[-2].elapsed_ms + $rows[-1].elapsed_ms
            if ($restored.parts.Count -ne $n -or [math]::Abs($restored.parts.i1.size[2]-8) -gt 0.001) { throw 'Incorrect replay' }
        }
        Invoke-Client {
            $layout = Invoke-Tool layout eval @{code=$source;cache=$cache;mode='layout';set=@{pitch=14}}
            $null = Get-BenchWorker
            $png = Invoke-Tool preview eval @{code=$source;cache=$cache;mode='layout';out=@('preview.png');size=512;view='iso'}
            $null = Get-BenchWorker
            if ($layout.verified -ne $false -or $layout.revision -ne 0 -or $layout.profile.meshes_loaded -ne 0 -or $png.profile.meshes_loaded -ne 1 -or $png.profile.cad_transfers -ne 0) { throw 'Unexpected layout capability or load' }
        }
    }
}
$report = "$root/target/bench/assets.json"
[ordered]@{samples=$Samples;calls=$stats.calls;work=$work;rows=$rows} | ConvertTo-Json -Depth 30 | Set-Content -Encoding utf8 -LiteralPath $report
Write-Host "PASS $($stats.calls) calls: $report"
