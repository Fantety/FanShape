#Requires -Version 5.1
# Return only the absolute CLI path. Never search the current directory or PATH.
[CmdletBinding()]
param([string]$Cli)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$windows = [IO.Path]::DirectorySeparatorChar -eq '\'
$exe = if ($windows) { 'fanshape.exe' } else { 'fanshape' }
$manifest = Join-Path $root 'manifest.json'
$bundled = (Test-Path -LiteralPath $manifest) -or (Test-Path -LiteralPath "$root/bin")
if ($bundled) {
    if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) { throw 'Incomplete FanShape installation: missing manifest.json' }
    $info = Get-Content -Encoding UTF8 -Raw -LiteralPath $manifest | ConvertFrom-Json
    if ($info.kind -cne 'skill' -or $info.cli -cne "bin/$exe") { throw 'Wrong platform or invalid FanShape runtime manifest' }
    $path = Join-Path $root "bin/$exe"
    if ($Cli -and $Cli -ne $path) { throw 'Use the CLI from this installation' }
} else {
    $path = if ($Cli) { $Cli } else { $env:FANSHAPE_CLI }
    if (!$path -or ($windows -and $path -notmatch '^[A-Za-z]:[\\/]') -or (!$windows -and !$path.StartsWith('/'))) {
        throw 'Specify a trusted absolute FanShape 0.3.x executable via -Cli or FANSHAPE_CLI, or use the full offline package'
    }
}
if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing FanShape program: $path" }
$path = (Get-Item -LiteralPath $path).FullName
$version = & $path --version
if ($LASTEXITCODE -or $version -cnotmatch '^fanshape 0\.3\.\d+$' -or ($bundled -and $version -cne "fanshape $($info.version)")) {
    throw "Expected a matching FanShape 0.3.x program, got $version"
}
$report = & $path doctor --json | ConvertFrom-Json
if ($LASTEXITCODE -or !$report.ok -or !$report.isolated -or ($bundled -and $report.platform -cne $info.platform)) {
    throw 'FanShape runtime check failed. Restore the matching installation and its libraries.'
}
$path
