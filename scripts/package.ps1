#Requires -Version 5.1
[CmdletBinding()]
param([ValidateSet('All','Portable','Skill')][string]$Package = 'All', [switch]$CheckOnly)

$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem
. "$PSScriptRoot/package-lib.ps1"
$root = Split-Path $PSScriptRoot
$stage = $null
$encoding = [Console]::OutputEncoding
Push-Location -LiteralPath $root
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $sdk = if ($env:FANSHAPE_OCCT_DIR) { $env:FANSHAPE_OCCT_DIR }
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
    $exe = if ($platform -eq 'windows-x64') { 'fanshape.exe' } else { 'fanshape' }
    $metadata = cargo metadata --locked --offline --format-version 1 --filter-platform $triple | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed' }
    $version = ($metadata.packages | Where-Object name -EQ 'fanshape-cli').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid release version' }
    $name = "FanShape-$version-$platform"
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
    # Only the native runtime and legal notices are common to the two products.
    $notices = @($assets | Where-Object { $_.Name -ceq 'LICENSE' -or $_.Directory.Name -ceq 'licenses' })
    Copy-ReleaseFiles $root $notices $common
    $used = @(cargo tree --color never --locked --offline -p fanshape-cli --target $triple --edges normal --prefix none --format '{p}' | ForEach-Object { ($_ -split ' ')[0..1] -join ' ' })
    if ($LASTEXITCODE) { throw 'Cannot identify runtime dependencies' }
    Copy-RustNotices ($metadata.packages | Where-Object { $used -contains "$($_.name) v$($_.version)" }) "$common/licenses"
    Copy-ReleaseCli $release $cli $exe
    $libraries = [IO.File]::ReadAllLines("$cli/runtime/libraries.txt", [Text.Encoding]::UTF8)
    Select-NativeNotices "$common/licenses" $libraries
    $occtSpec = if (Test-Path "$sdk/.fanshape-sdk") { 'occt-source.json' } else { 'occt.json' }
    $info = [ordered]@{
        name = 'FanShape'; version = $version; platform = $platform
        occt = Get-Content -LiteralPath "$PSScriptRoot/$occtSpec" -Encoding UTF8 -Raw | ConvertFrom-Json
        rustc = rustc --version
        libraries = $libraries
    }

    # Publish only after every selected archive passes its own extraction test.
    if ($Package -in 'All','Portable') {
        $portable = Join-Path $stage $name
        Copy-Item -LiteralPath $common -Destination $portable -Recurse
        $manuals = @('Agent.md','Design.md','ForgeScript.md','mcp-config.example.json')
        $portableAssets = @($assets | Where-Object { $_.Name -cin $manuals -or $_.Extension -in '.iforge','.ebnf' })
        Copy-ReleaseFiles $root $portableAssets $portable
        Copy-Item -LiteralPath "$root/docs/Portable.md" -Destination "$portable/README.md"
        Get-ChildItem -LiteralPath $cli | Copy-Item -Destination $portable -Recurse
        Write-ReleaseManifest $portable $info 'portable' $exe
        New-VerifiedArchive $stage $name $name 'portable' $root
    }
    if ($Package -in 'All','Skill') {
        $templateRoot = Join-Path $root 'skills/fanshape'
        $template = @(Get-SkillTemplate $templateRoot)
        & "$root/tests/skill.ps1" -Directory $templateRoot
        $source = Join-Path $stage "FanShape-$version-source.zip"
        New-ReleaseZip $root $source '' (Get-ProjectFiles $root $assets $template)
        $skill = Join-Path $stage 'fanshape'
        Copy-Item -LiteralPath $common -Destination $skill -Recurse
        Copy-ReleaseFiles $templateRoot $template $skill
        # A directly installed repository skill contains a minimal set of worked examples.
        # The offline edition also ships the full tested gallery and language grammar.
        foreach ($file in $assets | Where-Object Extension -EQ '.iforge') {
            $dest = Join-Path "$skill/assets/examples" $file.Name
            if (Test-Path -LiteralPath $dest) {
                if ((Get-FileHash -LiteralPath $file.FullName).Hash -ne (Get-FileHash -LiteralPath $dest).Hash) {
                    throw "Outdated Skill example: $($file.Name)"
                }
            } else { Copy-Item -LiteralPath $file.FullName -Destination $dest }
        }
        Copy-Item -LiteralPath "$root/grammar/ForgeScript.ebnf" -Destination "$skill/references"
        Copy-Item -LiteralPath $cli -Destination "$skill/bin" -Recurse
        Write-ReleaseManifest $skill $info 'skill' "bin/$exe"
        New-VerifiedArchive $stage 'fanshape' "$name-skill" 'skill' $root
        Test-SourceZip $root $source "$stage/check source"
    }
    if ($CheckOnly) {
        Write-Host 'Package checks passed. Existing distribution archives and installations were not replaced.'
        return
    }
    if ($Package -in 'All','Portable') { Publish-VerifiedDirectory $stage $dist 'portable' $name }
    if ($Package -in 'All','Skill') { Publish-VerifiedDirectory $stage $dist 'skill' 'fanshape' }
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
