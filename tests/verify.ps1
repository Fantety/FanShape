# Portable smoke check. Works from an unrelated, writable working directory.
param([string]$Package = $PSScriptRoot, [string]$Output)
$ErrorActionPreference = 'Stop'
$Package = (Resolve-Path -LiteralPath $Package).Path
$manifest = Get-Content -Raw -Encoding UTF8 -LiteralPath "$Package/manifest.json" | ConvertFrom-Json
foreach ($item in $manifest.files) {
    $actual = Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $Package $item.path)
    if ($actual.Hash -ne $item.sha256) { throw "Checksum mismatch for $($item.path)" }
}
if (!$Output) { $Output = Join-Path ([IO.Path]::GetTempPath()) ("InduForge-" + [Guid]::NewGuid().ToString('N')) }
$work = (New-Item -ItemType Directory -Force -Path $Output).FullName
$exe = Join-Path $Package 'induforge.exe'
function Invoke-ForgeCheck([string[]]$Arguments) {
    $response = & $exe @Arguments --json
    if ($LASTEXITCODE -ne 0) { throw "InduForge exited $LASTEXITCODE $response" }
    $response | ConvertFrom-Json
}
$oldEnvironment = @{}
Push-Location -LiteralPath $work
try {
    foreach ($key in 'PATH','INDUFORGE_OCCT_DIR','INDUFORGE_TIMEOUT_MS','CASROOT','CSF_STEPDefaults','CSF_XSMessage','CSF_UnitsLexicon','CSF_UnitsDefinition','PYTHONHOME','PYTHONPATH') {
        $oldEnvironment[$key] = [Environment]::GetEnvironmentVariable($key)
        [Environment]::SetEnvironmentVariable($key, $null)
    }
    $env:Path = "$env:SystemRoot\System32;$env:SystemRoot"
    $probe = Invoke-ForgeCheck @('doctor')
    if (!$probe.ok -or $probe.roundtrip.Count -ne 2) { throw 'Missing STEP/BREP readback' }
    $examples = @(Get-ChildItem -LiteralPath "$Package/examples" -File -Filter '*.iforge')
    if ($examples.Count -lt 5) { throw 'Incomplete example set' }
    foreach ($example in $examples) {
        $lint = Invoke-ForgeCheck @('lint', $example.FullName)
        if (!$lint.lint) { throw "Lint failed for $example" }
        $base = $example.BaseName
        $result = Invoke-ForgeCheck @('eval',$example.FullName,'--out',"$base.step",'--out',"$base.brep",'--out',"$base.stl",'--out',"$base.png",'--out',"$base.iforge")
        if (!$result.valid -or $result.exports.Count -ne 5) { throw "Export failed for $base" }
        foreach ($path in $result.exports) { if ((Get-Item -LiteralPath $path).Length -lt 16) { throw "Empty file $path" } }
        $rebuilt = Invoke-ForgeCheck @('inspect',"$base.iforge")
        foreach ($part in $result.parts.PSObject.Properties) {
            $restored = $rebuilt.parts.($part.Name)
            if ($restored.solids -ne 1 -or [math]::Abs($restored.volume/$part.Value.volume-1) -gt 1e-6) { throw "Roundtrip failed for $base" }
        }
        Write-Host "PASS $base"
    }
    $update = Invoke-ForgeCheck @('eval','plate.iforge','--set','width=160','--save','plate-v2.iforge','--out','plate-v2.step')
    $reload = Invoke-ForgeCheck @('inspect','plate-v2.iforge')
    if (!$update.valid -or [math]::Abs($reload.parts.plate.size[0]-160) -gt 0.001) { throw 'Parameter update failed' }
    # Exercise the released stdio transport, not only the development test executable.
    $messages = @(
        '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"verify","version":"1"}}}'
        '{"jsonrpc":"2.0","method":"notifications/initialized"}'
        '{"jsonrpc":"2.0","id":2,"method":"tools/list"}'
        '{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"eval","arguments":{"file":"plate.iforge","out":["rpc.png","rpc.step"],"size":256}}}'
        '{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"tx","arguments":{"action":"checkpoint","tag":"initial"}}}'
        '{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"width":180}}}}'
        '{"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"eval","arguments":{"set":{"width":-1}}}}'
        '{"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"inspect","arguments":{"part":"plate"}}}'
        '{"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"tx","arguments":{"action":"rollback","tag":"initial"}}}'
        '{"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"export","arguments":{"paths":["rpc.iforge"]}}}'
    )
    $replies = @($messages | & $exe mcp | ForEach-Object { $_ | ConvertFrom-Json })
    if ($LASTEXITCODE -or $replies.Count -ne 9) { throw 'MCP transport failure' }
    for ($i=0; $i -lt $replies.Count; $i++) {
        $reply = $replies[$i]
        if ($reply.id -ne $i+1 -or $reply.error -or ($reply.result.isError -and $reply.id -ne 6)) { throw "MCP request $($i+1) failed" }
    }
    if ($replies[1].result.tools.Count -ne 4 -or $replies[2].result.content[1].data -notlike 'iVBOR*') { throw 'MCP tools or inline preview missing' }
    if (!$replies[5].result.isError -or $replies[5].result.structuredContent.state_changed -or $replies[6].result.structuredContent.params.width -ne 180) { throw 'Failed edit changed state' }
    if ((Get-FileHash -LiteralPath 'rpc.iforge').Hash -ne (Get-FileHash -LiteralPath 'plate.iforge').Hash) { throw 'Checkpoint restoration failed' }
    Write-Host "PASS $($manifest.files.Count) checksums, doctor, $($examples.Count) examples, parameter replay, MCP. Output $work"
} finally {
    foreach ($key in $oldEnvironment.Keys) { [Environment]::SetEnvironmentVariable($key, $oldEnvironment[$key]) }
    Pop-Location
}
