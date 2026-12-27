# A fresh process per call. Only advance the input after --save succeeds.
# The caller supplies a private directory for the two alternating snapshots.
function Invoke-BenchmarkCli([string]$Name, [hashtable]$Arguments, [string]$Label) {
    $stats.id++
    $argv = @($Name)
    $next = $null
    if ($Name -eq 'eval') {
        if ($Arguments.code) { $argv += '--code', $Arguments.code } else { $argv += $stats.source }
        if ($Arguments.mode -ne 'layout') {
            $next = if ($stats.source -eq 'a.iforge') { 'b.iforge' } else { 'a.iforge' }
            $argv += '--save', $next
        }
        foreach ($key in $Arguments.set.Keys) { $argv += '--set', "$key=$($Arguments.set[$key])" }
        if ($Arguments.profile) { $argv += '--profile' }
    } else {
        $argv += if ($Arguments.file) { $Arguments.file } else { $stats.source }
    }
    foreach ($key in 'size','view','mode','cache','part','member','sha256','against') {
        if ($Arguments.ContainsKey($key)) { $argv += "--$key", [string]$Arguments[$key] }
    }
    foreach ($key in 'query','asset_updates') {
        if ($Arguments[$key]) { $argv += "--$($key.Replace('_','-'))", (ConvertTo-Json -InputObject $Arguments[$key] -Depth 64 -Compress) }
    }
    foreach ($path in $Arguments.out) { $argv += '--out', $path }
    Push-Location -LiteralPath $work
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        $response = & $exe @argv --json
        $timer.Stop()
        $status = $LASTEXITCODE
    } finally { Pop-Location }
    $data = $response | ConvertFrom-Json -AsHashtable -Depth 80
    if (!$data -or $data.error.code -eq 'E_KERNEL') { throw "CLI failure: $response" }
    if ($Label -eq 'invalid') {
        if (!$status -or !$data.error -or $data.state_changed) { throw 'Invalid design accepted' }
        $stats.expectedFailures++
    } elseif ($status -or $data.error) { throw "$Label failed: $response" }
    elseif ($next) {
        if ($next -notin $data.exports) { throw 'Updated source was not saved' }
        $stats.source = $next
    }
    $stats.elapsed = $timer.Elapsed.TotalMilliseconds
    $stats.bytes = [Text.Encoding]::UTF8.GetByteCount($response)
    return $data
}
