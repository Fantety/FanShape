#Requires -Version 7.2
[CmdletBinding()]
param([string]$Destination = $env:FANSHAPE_OCCT_DIR, [string]$Archive, [switch]$SourceOnly)
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$spec = Get-Content -Raw -Encoding UTF8 "$PSScriptRoot/occt-source.json" | ConvertFrom-Json
$config = "$PSScriptRoot/occt-config.cmake"
$stamp = "$($spec.commit) $($spec.sha256) $((Get-FileHash $config).Hash)"
if (!$Destination) { $Destination = "$root/target/occt-source-sdk" }
$Destination = [IO.Path]::GetFullPath($Destination)
$marker = "$Destination/.fanshape-sdk"
# Reuse pre-rename SDKs only when the source and CMake configuration still match.
$legacy = "$Destination/.induforge-sdk"
if (!$SourceOnly -and !(Test-Path $marker) -and (Test-Path $legacy) -and (Get-Content $legacy -Encoding UTF8) -eq $stamp) {
    Set-Content -LiteralPath $marker -Value $stamp -Encoding ascii
}
if (!$SourceOnly -and (Test-Path $marker) -and (Get-Content $marker -Encoding UTF8) -eq $stamp) {
    Write-Host "Using cached OCCT: $Destination"
    return
}
$cache = (New-Item -ItemType Directory -Force "$root/target/cache").FullName
$tarball = "$cache/OCCT-$($spec.version)-source.tar.gz"
if (!(Test-Path $tarball) -or (Get-FileHash $tarball).Hash -ne $spec.sha256) {
    if ($Archive) {
        Copy-Item -LiteralPath $Archive -Destination "$tarball.part" -Force
    } else {
        $url = "https://codeload.github.com/Open-Cascade-SAS/OCCT/tar.gz/$($spec.commit)"
        curl -fsSL --retry 3 --connect-timeout 30 --output "$tarball.part" $url
        if ($LASTEXITCODE) { throw 'OCCT download failed; use -Archive with the verified tarball' }
    }
    if ((Get-FileHash "$tarball.part").Hash -ne $spec.sha256) { throw 'Wrong OCCT source SHA-256' }
    Move-Item -LiteralPath "$tarball.part" -Destination $tarball -Force
}
if ($SourceOnly) { Write-Host "Verified source: $tarball"; return }
# Start from a fresh extraction, keeping the unmodified tarball for redistribution.
$work = (New-Item -ItemType Directory -Path "$root/target/occt-$([guid]::NewGuid().ToString('N').Substring(0,8))").FullName
$src = (New-Item -ItemType Directory -Path "$work/src").FullName
$build = "$work/build"
tar -xzf $tarball --strip-components=1 -C $src
if ($LASTEXITCODE) { throw 'OCCT extraction failed' }
$options = @('-S', $src, '-B', $build, '-C', $config, '-DCMAKE_BUILD_TYPE=Release', "-DINSTALL_DIR=$Destination")
if ($IsWindows) { $options += @('-A', 'x64') } else { $options += @('-G','Ninja') }
cmake @options
if ($LASTEXITCODE) { throw 'OCCT configure failed' }
cmake --build $build --config Release --parallel ([Math]::Min(8,[Environment]::ProcessorCount))
if ($LASTEXITCODE) { throw 'OCCT compilation failed' }
cmake --install $build --config Release
if ($LASTEXITCODE -or !(Test-Path "$Destination/include/opencascade/Standard_Version.hxx")) { throw 'OCCT install failed' }
Set-Content -Encoding ascii -LiteralPath $marker -Value $stamp
Write-Host "OCCT SDK: $Destination"
