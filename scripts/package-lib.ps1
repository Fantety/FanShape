# File lists are relative to the workspace. Never archive the working tree, SDK or target wholesale.
function Get-ReleaseAssets($Root) {
    Get-Item -LiteralPath "$Root/README.md", "$Root/mcp-config.example.json"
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
    Get-Item -LiteralPath "$Root/.gitignore", "$Root/AGENTS.md", "$Root/Cargo.toml", "$Root/Cargo.lock"
    Get-ChildItem -LiteralPath "$Root/scripts", "$Root/tests" -File | Where-Object Name -Match '\.(ps1|json)$'
    Get-ChildItem -LiteralPath "$Root/benchmarks" -File | Where-Object Name -Match '\.(md|json)$'
    Get-ChildItem -LiteralPath "$Root/crates", "$Root/native" -File -Recurse | Where-Object {
        $_.Name -match '^(Cargo\.toml|CMakeLists\.txt|.+\.(rs|h|hxx|hpp|cpp|inc|cmake))$' -and
        $_.FullName.Substring($Root.Length) -notmatch '[/\\](target|out|\.git|CMakeFiles)[/\\]'
    }
}

function Copy-ReleaseFiles($Root, $Assets, $Destination) {
    foreach ($file in $Assets) {
        $path = Join-Path $Destination $file.FullName.Substring($Root.Length + 1)
        [void][IO.Directory]::CreateDirectory((Split-Path $path))
        if ($file.Extension -eq '.md' -and $file.Name -ne 'SKILL.md') {
            # The skill entry point moves from the repository template to the release root.
            $text = [IO.File]::ReadAllText($file.FullName, [Text.Encoding]::UTF8)
            [IO.File]::WriteAllText($path, $text.Replace('skills/induforge/SKILL.md)', 'SKILL.md)'))
        } else {
            Copy-Item -LiteralPath $file.FullName -Destination $path
        }
    }
}

function Copy-ReleaseCli($Release, $Destination) {
    $runtime = Join-Path $Release 'runtime'
    $dlls = @(Get-Content -LiteralPath "$runtime/dlls.txt" -Encoding UTF8)
    if ($dlls -notcontains 'forge_occt.dll' -or $dlls -notcontains 'VCRUNTIME140.dll') { throw 'Incomplete runtime DLL list' }
    New-Item -ItemType Directory -Path "$Destination/runtime/bin" | Out-Null
    Copy-Item -LiteralPath "$runtime/dlls.txt" -Destination "$Destination/runtime"
    foreach ($dll in $dlls) {
        if ($dll -notmatch '^[\w.-]+\.dll$') { throw "Invalid DLL $dll" }
        Copy-Item -LiteralPath "$runtime/bin/$dll" -Destination "$Destination/runtime/bin"
    }
    # The EXE imports the CRT before the private bridge loader can run.
    Copy-Item -LiteralPath "$Release/induforge.exe", "$runtime/bin/VCRUNTIME140.dll" -Destination $Destination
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
    [IO.File]::WriteAllText("$Licenses/cargo.json", ($rust | ConvertTo-Json -Depth 4))
}

function Write-ReleaseManifest($Directory, $Info, $Kind, $Cli) {
    $config = Get-Content -LiteralPath "$Directory/mcp-config.example.json" -Encoding UTF8 -Raw | ConvertFrom-Json
    $config.mcpServers.induforge.command = "C:/path/to/$(Split-Path $Directory -Leaf)/$Cli"
    [IO.File]::WriteAllText("$Directory/mcp-config.example.json", ($config | ConvertTo-Json -Depth 5))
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

function Test-ReleaseZip($Archive, $Destination, $Folder, $OutputDirectory) {
    [IO.Compression.ZipFile]::ExtractToDirectory($Archive, $Destination)
    $extracted = Join-Path $Destination $Folder
    if (@(Get-ChildItem -LiteralPath $Destination -Force).Count -ne 1) { throw "Unexpected ZIP layout: $Archive" }
    & "$extracted/verify.ps1" -Package $extracted -Output $OutputDirectory
}

function Test-SourceZip($Root, $Archive, $Destination) {
    [IO.Compression.ZipFile]::ExtractToDirectory($Archive, $Destination)
    foreach ($path in 'Cargo.lock','scripts/package.ps1','scripts/package-lib.ps1','scripts/setup-occt.ps1','tests/verify.ps1','native/occt-bridge/CMakeLists.txt','skills/induforge/SKILL.md') {
        if (!(Test-Path -LiteralPath "$Destination/$path" -PathType Leaf)) { throw "Missing source file: $path" }
    }
    # Cargo metadata does not notice a missing module, include or fixture. Check tracked project
    # files when building from Git, but keep the source bundle rebuildable without a checkout.
    if ((Test-Path -LiteralPath "$Root/.git") -and (Get-Command git.exe -ErrorAction SilentlyContinue)) {
        $tracked = git.exe -C $Root -c core.quotepath=false ls-files -- crates native scripts tests benchmarks docs examples grammar licenses skills/induforge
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

function Publish-SkillDirectory($Stage, $Dist) {
    $parent = (New-Item -ItemType Directory -Force -Path "$Dist/skills").FullName
    $destination = Join-Path $parent 'induforge'
    $extracted = Join-Path $Stage 'check skill/induforge'
    if ((Get-Item -LiteralPath $parent).LinkType -or (Resolve-Path -LiteralPath $extracted).Path -ne "$Stage\check skill\induforge" -or
        (Get-Item -LiteralPath $extracted).LinkType) {
        throw 'Unexpected skill staging path'
    }
    # Swap only our generated folder. Never overlay stale binaries or replace an unrelated directory.
    if (Test-Path -LiteralPath $destination) {
        $previous = Get-Item -LiteralPath $destination -Force
        if ($previous.LinkType -or $previous.FullName -ne "$Dist\skills\induforge" -or
            (Get-Content -LiteralPath "$destination/manifest.json" -Encoding UTF8 -Raw | ConvertFrom-Json).kind -ne 'skill') {
            throw "Not a generated skill: $destination"
        }
        if (Get-ChildItem -LiteralPath $destination -Recurse -Force -Attributes ReparsePoint) {
            throw "Refusing to replace a directory containing links: $destination"
        }
        Move-Item -LiteralPath $destination -Destination "$Stage/previous"
    }
    try { Move-Item -LiteralPath $extracted -Destination $destination }
    catch {
        if (Test-Path -LiteralPath "$Stage/previous") { Move-Item -LiteralPath "$Stage/previous" -Destination $destination }
        throw
    }
    Write-Host "Ready to install: $destination"
}
