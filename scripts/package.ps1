#Requires -Version 7.2
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
Push-Location -LiteralPath $root
try {
    $spec = Get-Content -LiteralPath "$PSScriptRoot/occt.json" -Encoding UTF8 -Raw | ConvertFrom-Json
    $sdk = if ($env:INDUFORGE_OCCT_DIR) { (Resolve-Path -LiteralPath $env:INDUFORGE_OCCT_DIR).Path } else { "$root/target/occt" }
    if (!(Test-Path -LiteralPath $sdk)) { throw 'Run scripts/setup-occt.ps1 first' }
    $metadata = cargo metadata --locked --offline --format-version 1 --filter-platform x86_64-pc-windows-msvc | ConvertFrom-Json
    if ($LASTEXITCODE) { throw 'Cargo metadata failed' }
    $version = ($metadata.packages | Where-Object name -EQ 'induforge-cli').version
    if ($version -notmatch '^\d+\.\d+\.\d+$') { throw 'Invalid release version' }
    $name = "InduForge-$version-windows-x64"
    $release = Join-Path $metadata.target_directory 'release'
    $dist = (New-Item -ItemType Directory -Force -Path "$root/target/dist").FullName
    cargo test --locked --workspace --offline
    if ($LASTEXITCODE) { throw 'Regression tests failed' }
    cargo build --locked --release --offline --target-dir $metadata.target_directory
    if ($LASTEXITCODE) { throw 'Release build failed' }
    & "$release/induforge.exe" doctor --json
    if ($LASTEXITCODE) { throw 'Doctor failed' }
    # Fresh staging for each run. Never overlay old DLLs into the archive.
    $stage = (New-Item -ItemType Directory -Path (Join-Path $dist ([guid]::NewGuid().ToString('N')))).FullName
    $bundle = Join-Path $stage $name
    New-Item -ItemType Directory -Path "$bundle/runtime/bin" | Out-Null
    Copy-Item -LiteralPath "$release/induforge.exe",'README.md','mcp-config.example.json','tests/verify.ps1' -Destination $bundle
    foreach ($folder in 'examples','skills','docs','grammar','licenses') {
        Copy-Item -LiteralPath $folder -Destination $bundle -Recurse
    }
    $runtime = "$release/runtime"
    $dlls = @(Get-Content "$runtime/dlls.txt" -Encoding UTF8)
    Copy-Item -LiteralPath "$runtime/dlls.txt" -Destination "$bundle/runtime"
    foreach ($dll in $dlls) {
        if ($dll -notmatch '^[\w.-]+\.dll$') { throw "Invalid DLL $dll" }
        Copy-Item -LiteralPath "$runtime/bin/$dll" -Destination "$bundle/runtime/bin"
    }
    # The EXE imports the CRT before the private bridge loader can run.
    Copy-Item -LiteralPath "$runtime/bin/VCRUNTIME140.dll" -Destination $bundle
    $rustLicenses = (New-Item -ItemType Directory -Path "$bundle/licenses/rust").FullName
    $rust = foreach ($pkg in $metadata.packages | Where-Object source) {
        $id = "$($pkg.name)-$($pkg.version)"
        $notices = @(Get-ChildItem -LiteralPath (Split-Path $pkg.manifest_path) -File | Where-Object Name -Match '^(LICEN[SC]E|UNLICENSE|COPYING|NOTICE|COPYRIGHT)')
        if (!$notices.Count) { throw "Review licenses of $id" }
        foreach ($notice in $notices) { Copy-Item -LiteralPath $notice.FullName -Destination "$rustLicenses/$id-$($notice.Name)" }
        [ordered]@{name=$pkg.name;version=$pkg.version;license=$pkg.license;source="https://crates.io/crates/$($pkg.name)/$($pkg.version)"}
    }
    $rust | ConvertTo-Json -Depth 4 | Set-Content -Encoding UTF8 "$bundle/licenses/cargo.json"
    $files = foreach ($file in Get-ChildItem -LiteralPath $bundle -File -Recurse | Sort-Object FullName) {
        if ($file.LastWriteTime.Year -lt 1980) { $file.LastWriteTime = [datetime]'1980-01-02' }
        $entry = [ordered]@{path=[IO.Path]::GetRelativePath($bundle,$file.FullName).Replace('\','/');bytes=$file.Length;sha256=(Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()}
        if ($file.Extension -eq '.dll') { $entry.file_version = $file.VersionInfo.FileVersion }
        $entry
    }
    [ordered]@{name='InduForge';version=$version;platform='windows-x64';occt=$spec;rustc=(rustc --version);dlls=$dlls;files=$files} | ConvertTo-Json -Depth 6 | Set-Content -Encoding UTF8 "$bundle/manifest.json"
    $archive = Join-Path $stage "$name.zip"
    Compress-Archive -LiteralPath $bundle -DestinationPath $archive -CompressionLevel Optimal
    $unpack = Join-Path $stage 'unpacked'
    Expand-Archive -LiteralPath $archive -DestinationPath $unpack
    $extracted = Join-Path $unpack $name
    & "$extracted/verify.ps1" -Package $extracted -Output "$root/target/acceptance"
    $digest = (Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash.ToLowerInvariant()
    Copy-Item -LiteralPath $archive -Destination "$dist/$name.zip" -Force
    "$digest  $name.zip" | Set-Content -Encoding ascii "$dist/$name.zip.sha256"
    Write-Host "Verified $dist/$name.zip  SHA256 $digest"
} finally {
    Pop-Location
    # Only clean this invocation's random, direct staging child of target/dist.
    if ($stage -and (Test-Path -LiteralPath $stage)) {
        $resolved = (Resolve-Path -LiteralPath $stage).Path
        if ((Split-Path $resolved) -eq $dist -and (Split-Path $resolved -Leaf) -match '^[0-9a-f]{32}$' -and !(Get-Item -LiteralPath $resolved).LinkType) {
            Remove-Item -LiteralPath $resolved -Recurse -Force
        }
    }
}
