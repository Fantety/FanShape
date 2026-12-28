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
    $base = $root
    $kind = 'skill'
    $relative = "bin/$exe"
    if (!(Test-Path -LiteralPath $manifest)) {
        # Repository installs have a self-contained runtime per OS and CPU.
        $os = if ($windows) { 'windows' } elseif ($IsMacOS) { 'macos' } elseif ($IsLinux) { 'linux' } else { throw 'Unsupported FanShape OS' }
        $arch = [Runtime.InteropServices.RuntimeInformation]::OSArchitecture.ToString().ToLowerInvariant()
        $platform = "$os-$arch"
        $base = Join-Path $root "bin/$platform"
        $manifest = Join-Path $base 'manifest.json'
        $kind = 'runtime'
        $relative = $exe
    }
    if (!(Test-Path -LiteralPath $manifest -PathType Leaf)) { throw "Missing FanShape manifest: $manifest" }
    $info = Get-Content -Encoding UTF8 -Raw -LiteralPath $manifest | ConvertFrom-Json
    if ($info.kind -cne $kind -or $info.cli -cne $relative -or ($kind -eq 'runtime' -and $info.platform -cne $platform)) {
        throw 'Wrong platform or invalid FanShape runtime manifest'
    }
    $path = Join-Path $base $relative
    if ($Cli -and $Cli -ne $path) { throw 'Use the CLI from this installation' }
} else {
    $path = if ($Cli) { $Cli } else { $env:FANSHAPE_CLI }
    if (!$path -or ($windows -and $path -notmatch '^[A-Za-z]:[\\/]') -or (!$windows -and !$path.StartsWith('/'))) {
        throw 'Specify a trusted absolute FanShape 0.4.x executable via -Cli or FANSHAPE_CLI, or use the full offline package'
    }
}
if (!(Test-Path -LiteralPath $path -PathType Leaf)) { throw "Missing FanShape program: $path" }
$path = (Get-Item -LiteralPath $path).FullName
try {
    $version = & $path --version
} catch {
    if ($windows -and $_.Exception.Message -match 'pipe.+dotnet_') {
        throw "PowerShell could not capture native output. Run this trusted CLI directly without a pipeline or redirection: & '$path' --version ; & '$path' doctor --no-update-check --json. Verify both before modeling."
    }
    throw
}
if ($LASTEXITCODE -or $version -cnotmatch '^fanshape 0\.4\.\d+$' -or ($bundled -and $version -cne "fanshape $($info.version)")) {
    throw "Expected a matching FanShape 0.4.x program, got $version"
}
$report = & $path doctor --json | ConvertFrom-Json
if ($LASTEXITCODE -or !$report.ok -or !$report.isolated -or ($bundled -and $report.platform -cne $info.platform)) {
    throw 'FanShape runtime check failed. Restore the matching installation and its libraries.'
}
if ($report.update_available) {
    # Keep the success stream reserved for the resolved path.
    $notice = $report.update_available
    [Console]::Error.WriteLine("FanShape update available: $($notice.current_version) -> $($notice.latest_version). $($notice.message) $($notice.release_url)")
}
$path
