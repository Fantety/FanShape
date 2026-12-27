# File lists are relative to the workspace. Never archive the working tree, SDK or target wholesale.
function Get-ReleaseAssets($Root) {
    Get-Item -LiteralPath "$Root/LICENSE", "$Root/README.md", "$Root/README.zh-CN.md", "$Root/mcp-config.example.json"
    Get-ChildItem -LiteralPath "$Root/examples" -File -Filter '*.iforge'
    Get-ChildItem -LiteralPath "$Root/docs" -Recurse -File | Where-Object Extension -In '.md', '.png'
    Get-ChildItem -LiteralPath "$Root/grammar" -File -Filter '*.ebnf'
    Get-ChildItem -LiteralPath "$Root/licenses" -File | Where-Object Name -Match '\.(md|txt|LGPLv2\.1)$'
}

function Get-SkillTemplate($Directory) {
    Get-Item -LiteralPath "$Directory/SKILL.md"
    # Only skill resources, never a previous installation's bin, manifest or source archive.
    foreach ($folder in 'agents','assets','references','scripts') {
        if (Test-Path -LiteralPath "$Directory/$folder" -PathType Container) {
            Get-ChildItem -LiteralPath "$Directory/$folder" -Recurse -File |
                Where-Object Name -Match '\.(md|ya?ml|json|ps1|py|iforge|png|svg)$'
        }
    }
}

function Get-ProjectFiles($Root, $Assets, $Template) {
    $Assets
    $Template
    Get-Item -Force -LiteralPath "$Root/.gitattributes", "$Root/.gitignore", "$Root/AGENTS.md", "$Root/Cargo.toml", "$Root/Cargo.lock"
    Get-ChildItem -LiteralPath "$Root/scripts", "$Root/tests", "$Root/npm", "$Root/.github/workflows" -File | Where-Object Name -Match '\.(ps1|sh|cmake|json|mjs|cjs|yml|md)$'
    Get-ChildItem -LiteralPath "$Root/benchmarks" -File | Where-Object Name -Match '\.(md|json)$'
    # Only the shipped evaluator and its audited pilot; never include local drivers or other run logs.
    foreach ($name in 'README.md','tasks.mjs','checks.mjs','metrics.mjs','mcp.mjs','run.mjs',
                       'pilot-windows-x64/before.json','pilot-windows-x64/after.json','pilot-windows-x64/spatial.json') {
        Get-Item -LiteralPath "$Root/benchmarks/agent/$name"
    }
    # No study output, private submissions or reviewers' records in the source kit.
    foreach ($name in 'README.md','cases.mjs','grade.mjs','review.mjs','run.mjs',
                       'module.iforge','pipe.iforge','tray.iforge','envelope.iforge') {
        Get-Item -LiteralPath "$Root/benchmarks/reconstruction/$name"
    }
    Get-ChildItem -LiteralPath "$Root/crates", "$Root/native" -File -Recurse | Where-Object {
        $_.Name -match '^(Cargo\.toml|CMakeLists\.txt|.+\.(rs|h|hxx|hpp|cpp|inc|cmake))$' -and
        $_.FullName.Substring($Root.Length) -notmatch '[/\\](target|out|\.git|CMakeFiles)[/\\]'
    }
}

function Copy-ReleaseFiles($Root, $Assets, $Destination) {
    foreach ($file in $Assets) {
        $path = Join-Path $Destination $file.FullName.Substring($Root.Length + 1)
        [void][IO.Directory]::CreateDirectory((Split-Path $path))
        Copy-Item -LiteralPath $file.FullName -Destination $path
    }
}

function Copy-ReleaseCli($Release, $Destination, $Exe) {
    $runtime = Join-Path $Release 'runtime'
    $libraries = @(Get-Content -LiteralPath "$runtime/libraries.txt" -Encoding UTF8)
    New-Item -ItemType Directory -Path "$Destination/runtime/bin" | Out-Null
    Copy-Item -LiteralPath "$runtime/libraries.txt" -Destination "$Destination/runtime"
    foreach ($lib in $libraries) {
        if ($lib -notmatch '^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*\.(dll|dylib|so(\.\d+)*)$') { throw "Invalid library $lib" }
        Copy-Item -LiteralPath "$runtime/bin/$lib" -Destination "$Destination/runtime/bin"
    }
    Copy-Item -LiteralPath "$Release/$Exe" -Destination $Destination
    if ($Exe -eq 'fanshape.exe') {
        # The EXE imports the CRT before the private bridge loader can run.
        Copy-Item -LiteralPath "$runtime/bin/VCRUNTIME140.dll" -Destination $Destination
    } else {
        chmod 755 "$Destination/$Exe"
        if ($LASTEXITCODE) { throw 'Cannot mark CLI executable' }
        if ($IsMacOS) {
            codesign --force --sign - "$Destination/$Exe"
            if ($LASTEXITCODE) { throw 'Signing CLI failed' }
            codesign --verify --strict "$Destination/$Exe"
            if ($LASTEXITCODE) { throw 'Invalid CLI signature' }
        }
    }
}

function Select-NativeNotices($Directory, $Libraries) {
    # The combined Windows development SDK pulls in additional redistributables.
    # Only include their notices when the corresponding library is actually present.
    $components = [ordered]@{
        'ffmpeg-*' = 'avcodec-*.dll'; 'freeimage-*' = 'FreeImage.dll'; 'freetype-*' = 'freetype.dll'
        'openvr-*' = 'openvr_api.dll'; 'oneTBB-*' = 'tbb*.dll'; 'jemalloc-*' = 'jemalloc.dll'
    }
    foreach ($pattern in $components.Keys) {
        if (!($Libraries -like $components[$pattern])) {
            Get-ChildItem -LiteralPath $Directory -File -Filter $pattern | Remove-Item
        }
    }
    $notices = Get-Content -LiteralPath "$Directory/README.md" -Encoding UTF8 | Where-Object {
        if ($_ -match '^\| `([^`]+)` ') { [bool]($Libraries -like $Matches[1]) } else { $true }
    }
    [IO.File]::WriteAllLines("$Directory/README.md", [string[]]$notices)
}

function Copy-RustNotices($Packages, $Licenses) {
    $rustLicenses = (New-Item -ItemType Directory -Path "$Licenses/rust").FullName
    $rust = foreach ($pkg in $Packages | Where-Object source) {
        $id = "$($pkg.name)-$($pkg.version)"
        $notices = @(Get-ChildItem -LiteralPath (Split-Path $pkg.manifest_path) -File | Where-Object Name -Match '^(LICEN[SC]E|UNLICENSE|COPYING|NOTICE|COPYRIGHT)')
        if (!$notices.Count) { throw "Review licenses of $id" }
        foreach ($notice in $notices) { Copy-Item -LiteralPath $notice.FullName -Destination "$rustLicenses/$id-$($notice.Name)" }
        [ordered]@{name=$pkg.name;version=$pkg.version;license=$pkg.license;source="https://crates.io/crates/$($pkg.name)/$($pkg.version)"}
    }
    if (!$rust) { throw 'Empty Rust license inventory' }
    [IO.File]::WriteAllText("$Licenses/cargo.json", (ConvertTo-Json -InputObject @($rust) -Depth 4))
}

function Write-ReleaseManifest($Directory, $Info, $Kind, $Cli) {
    if ($Kind -eq 'portable') {
        $config = Get-Content -LiteralPath "$Directory/mcp-config.example.json" -Encoding UTF8 -Raw | ConvertFrom-Json
        $base = if ($Cli.EndsWith('.exe')) { 'C:/path/to' } else { '/path/to' }
        $config.mcpServers.fanshape.command = "$base/$(Split-Path $Directory -Leaf)/$Cli"
        $config.mcpServers.fanshape.args = @('mcp')
        [IO.File]::WriteAllText("$Directory/mcp-config.example.json", ($config | ConvertTo-Json -Depth 5))
    }
    $files = foreach ($file in Get-ChildItem -LiteralPath $Directory -File -Recurse | Sort-Object FullName) {
        $entry = [ordered]@{
            path = $file.FullName.Substring($Directory.Length + 1).Replace('\','/')
            bytes = $file.Length
            sha256 = (Get-FileHash -LiteralPath $file.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
        }
        if ($file.Extension -eq '.dll') { $entry.file_version = $file.VersionInfo.FileVersion }
        $entry
    }
    $manifest = $Info + [ordered]@{kind=$Kind; cli=$Cli; files=$files}
    [IO.File]::WriteAllText("$Directory/manifest.json", ($manifest | ConvertTo-Json -Depth 6))
}

function New-ReleaseZip($Directory, $Archive, $Prefix, $Files = (Get-ChildItem -LiteralPath $Directory -File -Recurse)) {
    $zip = [IO.Compression.ZipFile]::Open($Archive, [IO.Compression.ZipArchiveMode]::Create)
    try {
        foreach ($file in $Files | Sort-Object FullName) {
            $name = $Prefix + $file.FullName.Substring($Directory.Length + 1).Replace('\','/')
            $entry = $zip.CreateEntry($name)
            # Avoid local timestamps and pre-1980 dates in Cargo's license files.
            $entry.LastWriteTime = [DateTimeOffset]::new(2000, 1, 1, 0, 0, 0, [TimeSpan]::Zero)
            $stream = $entry.Open()
            try {
                $source = $file.OpenRead()
                try { $source.CopyTo($stream) } finally { $source.Dispose() }
            } finally { $stream.Dispose() }
        }
    } finally { $zip.Dispose() }
}

function New-VerifiedArchive($Stage, $Folder, $Name, $Kind, $Root) {
    $destination = Join-Path $Stage "check $Kind"
    if ([IO.Path]::DirectorySeparatorChar -eq '\') {
        $archive = "$Stage/$Name.zip"
        New-ReleaseZip "$Stage/$Folder" $archive "$Folder/"
        [IO.Compression.ZipFile]::ExtractToDirectory($archive, $destination)
    } else {
        $archive = "$Stage/$Name.tar.gz"
        New-Item -ItemType Directory -Path $destination | Out-Null
        $oldCopyfile = $env:COPYFILE_DISABLE
        try {
            $env:COPYFILE_DISABLE = '1'
            tar -czf $archive -C $Stage $Folder
            if ($LASTEXITCODE) { throw "Creating $archive failed" }
        } finally { $env:COPYFILE_DISABLE = $oldCopyfile }
        tar -xzf $archive -C $destination
        if ($LASTEXITCODE) { throw "Extracting $archive failed" }
    }
    if (@(Get-ChildItem -LiteralPath $destination -Force).Count -ne 1) { throw "Unexpected layout: $archive" }
    $extracted = Join-Path $destination $Folder
    & "$Root/tests/verify.ps1" -Package $extracted -Output "$Root/target/acceptance/$Kind"
}

function Test-SourceZip($Root, $Archive, $Destination) {
    [IO.Compression.ZipFile]::ExtractToDirectory($Archive, $Destination)
    foreach ($path in 'LICENSE','README.md','README.zh-CN.md','Cargo.lock','scripts/build-occt.ps1','scripts/occt-config.cmake','scripts/runtime-unix.sh','npm/cli.cjs','scripts/npm.mjs','scripts/package.ps1','scripts/package-lib.ps1','scripts/setup-occt.ps1','scripts/agent-incremental.mjs','crates/fanshape-lang/src/parser/patch.rs','crates/fanshape-core/src/session/delta.rs','tests/verify.ps1','tests/skill.ps1','docs/AgentInterfaces.md','docs/SkillDomains.md','docs/FRCDesign.md','docs/EnclosureDesign.md','docs/Portable.md','native/occt-bridge/CMakeLists.txt','skills/fanshape/SKILL.md') {
        if (!(Test-Path -LiteralPath "$Destination/$path" -PathType Leaf)) { throw "Missing source file: $path" }
    }
    & "$Root/tests/skill.ps1" -Directory "$Destination/skills/fanshape"
    # Cargo metadata does not notice a missing module, include or fixture. Check tracked project
    # files when building from Git, but keep the source bundle rebuildable without a checkout.
    if ((Test-Path -LiteralPath "$Root/.git") -and (Get-Command git -ErrorAction SilentlyContinue)) {
        $tracked = git -C $Root -c core.quotepath=false ls-files -- .github/workflows npm crates native scripts tests benchmarks docs examples grammar licenses skills/fanshape
        if ($LASTEXITCODE) { throw 'Cannot check the source inventory' }
        foreach ($path in $tracked) {
            if ((Test-Path -LiteralPath "$Root/$path" -PathType Leaf) -and !(Test-Path -LiteralPath "$Destination/$path" -PathType Leaf)) {
                throw "Tracked project file missing from source.zip. Review the packaging file list: $path"
            }
        }
    }
    cargo metadata --manifest-path "$Destination/Cargo.toml" --no-deps --locked --offline --format-version 1 | Out-Null
    if ($LASTEXITCODE) { throw 'Invalid source workspace' }
}

function Publish-VerifiedDirectory($Stage, $Dist, [ValidateSet('portable','skill')]$Kind, $Folder) {
    $relative = if ($Kind -eq 'skill') { 'skills/fanshape' } else { 'portable' }
    $destination = Join-Path $Dist $relative
    $parent = Split-Path $destination
    if (!(Test-Path -LiteralPath $parent)) { New-Item -ItemType Directory -Path $parent | Out-Null }
    $extracted = Join-Path $Stage "check $Kind/$Folder"
    $backup = Join-Path $Stage "previous-$Kind"
    if ($Folder -notmatch '^[A-Za-z0-9][A-Za-z0-9.-]*$' -or (Get-Item -LiteralPath $parent).LinkType -or
        (Resolve-Path -LiteralPath $extracted).Path -ne $extracted -or (Get-Item -LiteralPath $extracted).LinkType -or
        (Get-Content -LiteralPath "$extracted/manifest.json" -Encoding UTF8 -Raw | ConvertFrom-Json).kind -cne $Kind) {
        throw "Unexpected $Kind staging path"
    }
    # Swap only our generated folder. Never overlay stale binaries or replace an unrelated directory.
    if (Test-Path -LiteralPath $destination) {
        $previous = Get-Item -LiteralPath $destination -Force
        if ($previous.LinkType -or $previous.FullName -ne (Join-Path $Dist $relative) -or
            (Get-Content -LiteralPath "$destination/manifest.json" -Encoding UTF8 -Raw | ConvertFrom-Json).kind -cne $Kind) {
            throw "Not a generated $Kind directory: $destination"
        }
        if (Get-ChildItem -LiteralPath $destination -Recurse -Force -Attributes ReparsePoint) {
            throw "Refusing to replace a directory containing links: $destination"
        }
        Move-Item -LiteralPath $destination -Destination $backup
    }
    try { Move-Item -LiteralPath $extracted -Destination $destination }
    catch {
        if (Test-Path -LiteralPath $backup) { Move-Item -LiteralPath $backup -Destination $destination }
        throw
    }
    Write-Host "Ready to install: $destination"
}
