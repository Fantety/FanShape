#Requires -Version 5.1
param([Parameter(Mandatory)][string]$Cli, [Parameter(Mandatory)][string]$Output)
$ErrorActionPreference = 'Stop'
$program = (Resolve-Path -LiteralPath $Cli).Path
$work = (New-Item -ItemType Directory -Path $Output).FullName
$encoding = [Console]::OutputEncoding
$old = $env:FANSHAPE_NO_UPDATE_CHECK
$env:FANSHAPE_NO_UPDATE_CHECK = '1'
function Invoke-Json([string[]]$Arguments, [int]$Expected = 0) {
    $receipt = & $program @Arguments --json
    if ($LASTEXITCODE -ne $Expected) { throw "Exit $LASTEXITCODE for $Arguments : $receipt" }
    $receipt | ConvertFrom-Json
}
Push-Location -LiteralPath $work
try {
    [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
    $bom = [Text.UTF8Encoding]::new($true)
    $stem = 'input ' + [char]0x6D4B + [char]0x8BD5
    $q = Join-Path $work "$stem.json"
    [IO.File]::WriteAllText((Join-Path $work "$stem.iforge"), 'part block=box(6,5,4)', $bom)
    [IO.File]::WriteAllText($q, '{"labels":false,"colors":{"block":[1,2,3]}}', $bom)
    $b = Invoke-Json @('eval',"$stem.iforge",'--out','render.png','--out','part.brep','--preview',"@$stem.json",'--issues-only')
    if (!$b.exchange_checks[0].verified) { throw 'Unverified exact output' }
    [IO.File]::WriteAllText($q, '{"kind":"reference","member":1}', $bom)
    $r = Invoke-Json @('inspect','part.brep','--query',"@$stem.json")
    if (!$r.members[0].forge_script) { throw 'No pinned declaration' }
    [IO.File]::WriteAllText((Join-Path $work 'pinned.iforge'), ($r.members[0].forge_script + "`ninstance installed=place(component_1)"), $bom)
    Copy-Item -LiteralPath 'part.brep' -Destination 'moved part.brep'
    [IO.File]::WriteAllText($q, '{"component_1":{"path":"moved part.brep"}}', $bom)
    $updated = Invoke-Json @('eval','pinned.iforge','--asset-updates',"@$stem.json",'--save','moved.iforge')
    if (!$updated.valid -or (Get-Content -LiteralPath 'moved.iforge' -Encoding UTF8 -Raw) -notmatch 'moved part') { throw 'Asset update failed' }
    foreach ($bad in '{', '{"kind":"scene","kind":"faces"}') {
        [IO.File]::WriteAllText($q, $bad, $bom)
        $r = Invoke-Json @('inspect',"$stem.iforge",'--query',"@$stem.json") 2
        if (!$r.error.reason.Contains($stem) -or $r.error.reason -notmatch '--query.*line .*column') { throw "Missing input context: $($r.error.reason)" }
    }
    Write-Host "PASS structured file input on PowerShell $($PSVersionTable.PSVersion)"
} finally {
    Pop-Location
    [Console]::OutputEncoding = $encoding
    $env:FANSHAPE_NO_UPDATE_CHECK = $old
}
