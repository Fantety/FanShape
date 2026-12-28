#Requires -Version 5.1
# Optional batch example. The binary itself does not depend on PowerShell.
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string[]]$Source,
    [Parameter(Mandatory)][string]$Destination,
    [string]$Cli,
    [double[]]$EnvelopeMm
)
$ErrorActionPreference = 'Stop'
$Cli = & "$PSScriptRoot/Resolve-FanShape.ps1" -Cli $Cli
if ($PSBoundParameters.ContainsKey('EnvelopeMm') -and ($EnvelopeMm.Count -ne 3 -or
    @($EnvelopeMm | Where-Object { $_ -le 0 -or [double]::IsNaN($_) -or [double]::IsInfinity($_) }).Count)) {
    throw 'EnvelopeMm must be three positive finite world-axis limits in mm'
}
$inputs = foreach ($file in $Source) {
    $item = Get-Item -LiteralPath $file
    if ($item.PSIsContainer -or $item.Extension -ne '.iforge') { throw 'Expected .iforge sources' }
    $item.FullName
}
function Invoke-Design([string[]]$Arguments) {
    $result = & $Cli @Arguments --json
    if ($LASTEXITCODE) { throw "FanShape failed: $result" }
    $result | ConvertFrom-Json
}
# Never replace a previous run, even if two inputs share their filename.
$outputDir = (New-Item -ItemType Directory -Path $Destination).FullName
$queryFile = Join-Path $outputDir 'mesh-check.json'
[IO.File]::WriteAllText($queryFile, '{"kind":"export"}')
$check = "@$queryFile"
$i = 0
foreach ($file in $inputs) {
    $i++
    $folder = (New-Item -ItemType Directory -Path (Join-Path $outputDir ('design-{0:d3}' -f $i))).FullName
    $base = Join-Path $folder 'model'
    $build = Invoke-Design @('eval',$file,'--summary','--no-overwrite','--save',"$base.iforge",'--out',"$base.step",'--out',"$base.stl",'--out',"$base.png",'--out',"$base.fscene")
    if (!$build.valid -or $build.exports.Count -ne 5 -or !$build.exchange_checks[0].published -or !$build.exchange_checks[0].verified) { throw 'Incomplete output set' }
    $step = Invoke-Design @('inspect',"$base.step",'--against',"$base.iforge")
    if (!$step.verified -or !$step.checks.summary_match) { throw 'Saved source does not verify against STEP' }
    $stl = Invoke-Design @('inspect',"$base.stl",'--query',$check)
    $fit = 'unchecked'
    if ($EnvelopeMm -and $step.verified -and $step.summary.size.Count -eq 3) {
        $fit = 'within'
        for ($axis=0; $axis -lt 3; $axis++) {
            if ($step.summary.size[$axis] -gt $EnvelopeMm[$axis]) { $fit = 'exceeds' }
        }
    }
    $report = [ordered]@{source=$file; step=$step; stl=$stl; mesh_quality=$build.mesh_quality; envelope_mm=$EnvelopeMm; world_size_check=$fit}
    $report | ConvertTo-Json -Depth 30 | Set-Content -LiteralPath "$folder/checks.json" -Encoding UTF8
    @('# Design review', '', '![Orthographic views](model.png)', '',
        "- STEP vs [editable source](model.iforge): $($step.verification_scope) check $($step.status); local geometry and interface positions unchecked.",
        "- Binary STL: $($stl.status) ($($stl.mesh_class))",
        $(foreach ($mesh in $build.mesh_quality) {
            foreach ($warning in $mesh.warnings) { "- Mesh warning ($([IO.Path]::GetFileName($mesh.path))): $warning" }
        })
        "- World-axis size (mm): $($step.summary.size -join ' x ')",
        "- Requested envelope (mm): $($EnvelopeMm -join ' x ') ($fit)", '',
        'See [checks and limitations](checks.json). No process or physical-performance certification.') |
        Set-Content -LiteralPath "$folder/Review.md" -Encoding UTF8
    [pscustomobject]@{source=$file; folder=$folder; step=$step.status; stl=$stl.status; world_size_check=$fit}
}
