# Offline checks for FanShape's source, repository and bundled skill layouts. The
# reference validator is run separately; this also checks local resource closure.
param([string]$Directory = "$PSScriptRoot/../skills/fanshape", [switch]$Bundled)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path -LiteralPath $Directory).Path
if ((Split-Path $root -Leaf) -cne 'fanshape') { throw 'Skill directory must be named fanshape' }
$allowed = @('SKILL.md','agents','scripts','references','assets','bin')
if ($Bundled) { $allowed += 'manifest.json','LICENSE','licenses' }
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
} elseif (Test-Path -LiteralPath "$root/bin") {
    $platforms = @('linux-x64','macos-arm64','macos-x64','windows-x64')
    $actual = @(Get-ChildItem -LiteralPath "$root/bin" -Force -Name | Sort-Object)
    if (($actual -join ',') -cne ($platforms -join ',')) { throw "Unexpected repository runtime set: $actual" }
    foreach ($platform in $platforms) {
        $exe = if ($platform -eq 'windows-x64') { 'fanshape.exe' } else { 'fanshape' }
        $prefix = "bin/$platform"
        $info = Get-Content -LiteralPath "$root/$prefix/manifest.json" -Raw -Encoding UTF8 | ConvertFrom-Json
        if ($info.kind -cne 'runtime' -or $info.platform -cne $platform -or $info.cli -cne $exe) { throw "Invalid manifest: $platform" }
        foreach ($file in $exe,'runtime/libraries.txt','LICENSE','licenses/cargo.json') {
            if ("$prefix/$file" -cnotin $paths) { throw "Missing repository component: $prefix/$file" }
        }
    }
}
foreach ($file in 'SKILL.md','agents/openai.yaml','references/core/editing.md','references/core/modeling.md','references/core/delivery.md',
    'references/core/reconstruction.md','references/core/visual-review.md','references/core/quality.md','references/core/parts.md',
    'references/engineering/index.md','references/engineering/manufacturing/index.md','references/domains/index.md',
    'references/domains/frc-robotics/index.md','references/domains/enclosures/index.md',
    'references/core/mechanisms.md','assets/studies/paired-linkage.iforge','assets/studies/linkage-motion.json','assets/studies/linkage-pose.json',
    'assets/studies/belt-drive.iforge','assets/studies/belt-interfaces.json','assets/studies/belt-closed.json','assets/studies/belt-open.json',
    'assets/studies/telescoping.iforge','assets/studies/telescoping-study.json',
    'assets/studies/port-fit.iforge','assets/studies/roller-gap.iforge',
    'assets/studies/engagement.iforge','assets/studies/engagement-reach.json','assets/studies/engagement-trial.json',
    'assets/studies/service.iforge','assets/studies/service-reach.json','assets/studies/members.json',
    'assets/studies/reference.json','assets/studies/mixed-reference.brep','assets/studies/fixture-cutaway.json',
    'scripts/Publish-Design.ps1','scripts/Resolve-FanShape.ps1','scripts/Convert-SceneToObj.ps1','assets/examples/incremental-base.iforge',
    'assets/examples/relative_datums.iforge','assets/examples/bound_interfaces.iforge','assets/examples/fixture.iforge','assets/examples/function-spring.iforge',
    'assets/examples/lighten-plate.iforge') {
    if ($file -cnotin $paths) { throw "Missing skill file: $file" }
}
$guide = Get-Content -LiteralPath "$root/SKILL.md" -Raw -Encoding UTF8
if ($guide -cnotmatch '\A---\r?\nname: fanshape\r?\ndescription: [^\r\n]{1,1024}\r?\n---\r?\n' -or
    $guide -notmatch '--patch' -or $guide -notmatch '--against' -or $guide -notmatch 'FANSHAPE_CLI') { throw 'Invalid FanShape skill entry' }
foreach ($term in '--checks','--require-pass','contact_chain','keepouts','wrap(','--fit','fit.groups','--steps','update_available','FANSHAPE_NO_UPDATE_CHECK=1','--no-update-check') {
    if (!$guide.Contains($term)) { throw "Missing entry guidance: $term" }
}
$ui = Get-Content -LiteralPath "$root/agents/openai.yaml" -Raw -Encoding UTF8
$parts = Get-Content -LiteralPath "$root/references/core/parts.md" -Raw -Encoding UTF8
foreach ($cmd in 'library add','library list','parts search','parts prepare','library remove') {
    if (!$parts.Contains($cmd) -or ($cmd -notin 'parts prepare','library remove' -and !$guide.Contains($cmd))) {
        throw "Missing local library workflow: $cmd"
    }
}
if ($ui -cnotmatch '(?m)^  default_prompt: "[^"\r\n]*\$fanshape\b' -or $ui -match '(?m)^dependencies:') { throw 'Unexpected skill UI or dependencies' }
$links = 0
$outgoing = @{}
foreach ($path in $paths) {
    if ($path -match '^(bin|licenses)/' -or $path -notmatch '\.(md|ya?ml|ps1|iforge|ebnf|json|svg)$') { continue }
    $file = Join-Path $root $path
    $text = Get-Content -LiteralPath $file -Raw -Encoding UTF8
    if ($text -match '\b(base_revision)\b|\btx (checkpoint|rollback|undo|reset)\b') {
        throw "Session-only instruction in $path : $($Matches[0])"
    }
    if ($text -match '[\u3400-\u9fff\uF900-\uFAFF]') { throw "Untranslated skill resource: $path" }
    if ($path -match '\.svg$') {
        $diagram = [xml]$text
        if (!$diagram.svg.title -or !$diagram.svg.desc -or $text -match 'href\s*=\s*["''][^#]') {
            throw "Diagram needs a local title, description and self-contained artwork: $path"
        }
    }
    if ($path -notmatch '\.md$') { continue }
    $outgoing[$path] = @()
    foreach ($link in [regex]::Matches($text, '\]\(([^)#]+)(?:#[^)]*)?\)')) {
        $target = $link.Groups[1].Value
        if ($target -match '^[/\\]|:') { throw "Non-local skill reference in $path : $target" }
        $resolved = [IO.Path]::GetFullPath([IO.Path]::Combine((Split-Path $file), $target))
        if (!$resolved.StartsWith($root + [IO.Path]::DirectorySeparatorChar, [StringComparison]::Ordinal) -or
            $resolved.Substring($root.Length+1).Replace('\','/') -cnotin $paths) { throw "Broken skill reference in $path : $target" }
        $outgoing[$path] += $resolved.Substring($root.Length+1).Replace('\','/')
        $links++
    }
}
# A closed cycle of pages can have entirely valid links but no route from the skill.
$seen = @{}
$frontier = @('SKILL.md')
while ($frontier.Count) {
    $next = @()
    foreach ($page in $frontier) {
        if ($seen[$page]) { continue }
        $seen[$page] = $true
        if ($outgoing[$page]) { $next += $outgoing[$page] }
    }
    $frontier = $next
}
if (!$seen['assets/examples/lighten-plate.iforge'] -or !$guide.Contains('lighten')) {
    throw 'Missing plate lightening workflow'
}
$delivery = Get-Content -LiteralPath "$root/references/core/delivery.md" -Raw -Encoding UTF8
foreach ($token in '"kind":"tree"','"kind":"node"','"kind":"batch"','fanshape preview','--cad-cache','--jobs 1','--quick','--redraw','--show-partial','--member-timeout-ms','E_CHECK_TIMEOUT','mesh_diagnostics','unverified','met_target') {
    if (!$delivery.Contains($token)) { throw "Missing CAD preview workflow: $token" }
}
if (!$guide.Contains('--cad-cache')) { throw 'Missing large CAD entry point' }
$catalog = 'references/domains/index.md'
foreach ($entry in $catalog,'references/engineering/index.md') {
    if ($entry -cnotin $outgoing['SKILL.md']) { throw "Missing skill entry point: $entry" }
}
foreach ($path in $paths) {
    if ($path -match '^(references/.+\.(md|svg)|assets/studies/.+\.(iforge|brep|json))$' -and !$seen[$path]) {
        throw "Unreachable skill resource: $path"
    }
    if ($path -match '^references/domains/([^/]+)/') {
        $entry = "references/domains/$($Matches[1])/index.md"
        if ($entry -cnotin $outgoing[$catalog]) { throw "Unregistered design domain: $entry" }
    }
}
Write-Host "PASS local skill resources: $links links; bundled=$Bundled"
