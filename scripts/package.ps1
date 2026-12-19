#Requires -Version 5.1
[CmdletBinding()]
param([ValidateSet('All','Portable','Skill')][string]$Package = 'All')

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
. "$PSScriptRoot/package-lib.ps1"
$root = Split-Path $PSScriptRoot
$stage = $null
$encoding = [Console]::OutputEncoding
Push-Location -LiteralPath $root
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $sdk = if ($env:INDUFORGE_OCCT_DIR) { $env:INDUFORGE_OCCT_DIR }
           elseif (Test-Path -LiteralPath "$root/target/occt") { "$root/target/occt" }
           else { "$root/target/occt-source-sdk" }
    if (!(Test-Path -LiteralPath $sdk -PathType Container)) { throw 'Run scripts/build-occt.ps1 first; see docs/Build.md' }
    $triple = ((rustc -vV) -match '^host: ') -replace '^host: ',''
    $platform = switch ($triple) {
        'x86_64-pc-windows-msvc' { 'windows-x64' }
        'x86_64-unknown-linux-gnu' { 'linux-x64' }
        'x86_64-apple-darwin' { 'macos-x64' }
        'aarch64-apple-darwin' { 'macos-arm64' }
        default { throw "Unsupported native target: $triple" }
    }
    $exe = if ($platform -eq 'windows-x64') { 'induforge.exe' } else { 'induforge' }
    $metadata = cargo metadata --locked --offline --format-version 1 --filter-platform $triple | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed' }
    $version = ($metadata.packages | Where-Object name -EQ 'induforge-cli').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid release version' }
    $name = "InduForge-$version-$platform"
    $release = Join-Path $metadata.target_directory 'release'
    cargo test --locked --workspace --offline
    if ($LASTEXITCODE) { throw 'Regression tests failed' }
    cargo build --locked --release --offline --target-dir $metadata.target_directory
    if ($LASTEXITCODE) { throw 'Release build failed' }
    & "$release/$exe" doctor --json
    if ($LASTEXITCODE) { throw 'Doctor failed' }

    $dist = (New-Item -ItemType Directory -Force -Path "$root/target/dist").FullName
    $stage = (New-Item -ItemType Directory -Path (Join-Path $dist ([guid]::NewGuid().ToString('N')))).FullName
    $common = Join-Path $stage 'common'
    $cli = Join-Path $stage 'cli'
    $assets = @(Get-ReleaseAssets $root)
    $templateRoot = Join-Path $root 'skills/induforge'
    $template = @(Get-SkillTemplate $templateRoot)
    Copy-ReleaseFiles $root $assets $common
    Copy-ReleaseFiles $templateRoot $template $common
    Copy-Item -LiteralPath "$root/tests/verify.ps1" -Destination $common
    $used = @(cargo tree --color never --locked --offline -p induforge-cli --target $triple --edges normal --prefix none --format '{p}' | ForEach-Object { ($_ -split ' ')[0..1] -join ' ' })
    if ($LASTEXITCODE) { throw 'Cannot identify runtime dependencies' }
    Copy-RustNotices ($metadata.packages | Where-Object { $used -contains "$($_.name) v$($_.version)" }) "$common/licenses"
    Copy-ReleaseCli $release $cli $exe
    $libraries = [IO.File]::ReadAllLines("$cli/runtime/libraries.txt", [Text.Encoding]::UTF8)
    Select-NativeNotices "$common/licenses" $libraries
    $occtSpec = if (Test-Path "$sdk/.induforge-sdk") { 'occt-source.json' } else { 'occt.json' }
    $info = [ordered]@{
        name = 'InduForge'; version = $version; platform = $platform
        occt = Get-Content -LiteralPath "$PSScriptRoot/$occtSpec" -Encoding UTF8 -Raw | ConvertFrom-Json
        rustc = rustc --version
        libraries = $libraries
    }

    # Publish only after every selected archive passes its own extraction test.
    if ($Package -in 'All','Portable') {
        $portable = Join-Path $stage $name
        Copy-Item -LiteralPath $common -Destination $portable -Recurse
        Get-ChildItem -LiteralPath $cli | Copy-Item -Destination $portable -Recurse
        Write-ReleaseManifest $portable $info 'portable' $exe
        New-VerifiedArchive $stage $name $name 'portable' $root
    }
    if ($Package -in 'All','Skill') {
        $source = Join-Path $stage "InduForge-$version-source.zip"
        New-ReleaseZip $root $source '' (Get-ProjectFiles $root $assets $template)
        $skill = Join-Path $stage 'induforge'
        Copy-Item -LiteralPath $common -Destination $skill -Recurse
        Copy-Item -LiteralPath $cli -Destination "$skill/bin" -Recurse
        Write-ReleaseManifest $skill $info 'skill' "bin/$exe"
        New-VerifiedArchive $stage 'induforge' "$name-skill" 'skill' $root
        Test-SourceZip $root $source "$stage/check source"
        Publish-SkillDirectory $stage $dist
    }
    foreach ($archive in Get-ChildItem -LiteralPath $stage -File | Where-Object Name -Match '\.(zip|tar\.gz)$') {
        $digest = (Get-FileHash -LiteralPath $archive.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        $outputPath = Join-Path $dist $archive.Name
        Move-Item -LiteralPath $archive.FullName -Destination $outputPath -Force
        "$digest  $($archive.Name)" | Set-Content -LiteralPath "$outputPath.sha256" -Encoding ascii
        Write-Host "Verified $outputPath  SHA256 $digest"
    }
} finally {
    [Console]::OutputEncoding = $encoding
    Pop-Location
    # Only clean this invocation's random, direct staging child of target/dist.
    if ($stage -and (Test-Path -LiteralPath $stage)) {
        $resolved = (Resolve-Path -LiteralPath $stage).Path
        if ((Split-Path $resolved) -eq $dist -and (Split-Path $resolved -Leaf) -match '^[0-9a-f]{32}$' -and !(Get-Item -LiteralPath $resolved).LinkType) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
