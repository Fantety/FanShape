#Requires -Version 5.1
# Minimal external renderer adapter. The JSON vertices are already world-space mm.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Scene, [Parameter(Mandatory)][string]$Destination)
$ErrorActionPreference = 'Stop'
$file = Get-Item -LiteralPath $Scene
if ($file.Extension -ne '.fscene' -or $file.Length -gt 32MB) { throw 'Expected .fscene up to 32 MiB for this adapter' }
$data = Get-Content -LiteralPath $file.FullName -Encoding UTF8 -Raw | ConvertFrom-Json
if ($data.schema -cnotin 'fanshape.render_scene.v1','fanshape.render_scene.v2' -or $data.units -cne 'mm' -or $data.geometry_space -cne 'world' -or
    $data.up -cne 'z' -or $data.handedness -cne 'right' -or !$data.objects.Count) { throw 'Unsupported scene' }
function Write-Triple($Stream, $Key, $Values, $Divisor) {
    if ($Values.Count -ne 3) { throw 'Expected a triple' }
    $row = foreach ($value in $Values) {
        if ($null -eq $value -or $value -is [string] -or $value -is [bool]) { throw 'Expected numeric components' }
        $number = [double]$value / $Divisor
        if ([double]::IsNaN($number) -or [double]::IsInfinity($number) -or
            ($Key -eq 'Kd' -and ($number -lt 0 -or $number -gt 1))) { throw 'Invalid component' }
        $number.ToString('R', [Globalization.CultureInfo]::InvariantCulture)
    }
    $Stream.WriteLine("$Key $($row -join ' ')")
}
$dir = (New-Item -ItemType Directory -Path $Destination).FullName
$utf8 = [Text.UTF8Encoding]::new($false)
$obj = [IO.StreamWriter]::new("$dir/scene.obj",$false,$utf8)
try {
    $mtl = [IO.StreamWriter]::new("$dir/scene.mtl",$false,$utf8)
    try {
        $obj.WriteLine('mtllib scene.mtl')
        $index = 0
        foreach ($item in $data.objects) {
            $index++
            $label = [regex]::Replace([string]$item.name,'[^a-zA-Z0-9_-]','_')
            $obj.WriteLine("o ${index}_$label")
            $obj.WriteLine("usemtl material_$index")
            $mtl.WriteLine("newmtl material_$index")
            Write-Triple $mtl 'Kd' $item.color_rgb 255
            if (!$item.triangles.Count) { throw 'Empty mesh' }
            foreach ($triangle in $item.triangles) {
                if ($triangle.Count -ne 3) { throw 'Expected triangle' }
                foreach ($point in $triangle) { Write-Triple $obj 'v' $point 1 }
                $obj.WriteLine('f -3 -2 -1')
            }
        }
    } finally { $mtl.Dispose() }
} finally { $obj.Dispose() }
