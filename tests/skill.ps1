# Offline checks for FanShape's specific source and bundled skill layouts. The
# reference validator is run separately; this also checks local resource closure.
param([string]$Directory = "$PSScriptRoot/../skills/fanshape", [switch]$Bundled)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Directory).Path
if ((Split-Path $root -Leaf) -cne 'fanshape') { throw 'Skill directory must be named fanshape' }
$allowed = @('SKILL.md','agents','scripts','references','assets')
if ($Bundled) { $allowed += 'manifest.json','LICENSE','licenses','bin' }
foreach ($entry in Get-ChildItem -Force -LiteralPath $root) {
    if ($entry.Name -cnotin $allowed) { throw "Unexpected skill root entry: $($entry.Name)" }
}
if (Get-ChildItem -LiteralPath $root -Force -Recurse -Attributes ReparsePoint) { throw 'Skill must not rely on links' }
$paths = @(Get-ChildItem -LiteralPath $root -Force -File -Recurse | ForEach-Object { $_.FullName.Substring($root.Length+1).Replace('\','/') })
if ($Bundled) {
    $exe = if ([IO.Path]::DirectorySeparatorChar -eq '\') { 'fanshape.exe' } else { 'fanshape' }
    foreach ($file in 'manifest.json','LICENSE',"bin/$exe",'bin/runtime/libraries.txt','references/ForgeScript.ebnf') {
        if ($file -cnotin $paths) { throw "Missing offline component: $file" }
    }
}
foreach ($file in 'SKILL.md','agents/openai.yaml','references/editing.md','references/modeling.md','references/delivery.md',
    'references/reconstruction.md','references/visual-review.md','references/quality.md',
    'scripts/Publish-Design.ps1','scripts/Resolve-FanShape.ps1','scripts/Convert-SceneToObj.ps1','assets/examples/incremental-base.iforge',
    'assets/examples/relative_datums.iforge','assets/examples/bound_interfaces.iforge','assets/examples/fixture.iforge','assets/examples/function-spring.iforge') {
    if ($file -cnotin $paths) { throw "Missing skill file: $file" }
}
$guide = Get-Content -LiteralPath "$root/SKILL.md" -Raw -Encoding UTF8
if ($guide -cnotmatch '\A---\r?\nname: fanshape\r?\ndescription: [^\r\n]{1,1024}\r?\n---\r?\n' -or
    $guide -notmatch '--patch' -or $guide -notmatch '--against' -or $guide -notmatch 'FANSHAPE_CLI') { throw 'Invalid FanShape skill entry' }
$ui = Get-Content -LiteralPath "$root/agents/openai.yaml" -Raw -Encoding UTF8
if ($ui -cnotmatch '(?m)^  default_prompt: "[^"\r\n]*\$fanshape\b' -or $ui -match '(?m)^dependencies:') { throw 'Unexpected skill UI or dependencies' }
$links = 0
foreach ($path in $paths) {
    if ($path -match '^(bin|licenses)/' -or $path -notmatch '\.(md|ya?ml|ps1|iforge|ebnf|json)$') { continue }
    $file = Join-Path $root $path
    $text = Get-Content -LiteralPath $file -Raw -Encoding UTF8
    if ($text -match '\b(mcp|mcpservers|base_revision|structuredcontent|isError|tools/call|tools/list|jsonrpc)\b|\btx (checkpoint|rollback|undo|reset)\b') {
        throw "Protocol dependency in $path : $($Matches[0])"
    }
    if ($path -notmatch '\.md$') { continue }
    foreach ($link in [regex]::Matches($text, '\]\(([^)#]+)(?:#[^)]*)?\)')) {
        $target = $link.Groups[1].Value
        if ($target -match '^[/\\]|:') { throw "Non-local skill reference in $path : $target" }
        $resolved = [IO.Path]::GetFullPath([IO.Path]::Combine((Split-Path $file), $target))
        if (!$resolved.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::Ordinal) -or
            $resolved.Substring($root.Length+1).Replace('\','/') -cnotin $paths) { throw "Broken skill reference in $path : $target" }
        $links++
    }
}
if (!$links) { throw 'Expected discoverable local examples and references' }
Write-Host "PASS local skill resources: $links links; bundled=$Bundled"
