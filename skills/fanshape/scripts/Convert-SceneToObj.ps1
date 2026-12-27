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
    if ($Values -isnot [array] -or $Values.Count -ne 3) { throw 'Expected a triple' }
    $length2 = 0.0
    $row = foreach ($value in $Values) {
        if ($null -eq $value -or $value -is [string] -or $value -is [bool]) { throw 'Expected numeric components' }
        $number = [double]$value / $Divisor
        if ([double]::IsNaN($number) -or [double]::IsInfinity($number) -or
            ($Key -eq 'Kd' -and ($number -lt 0 -or $number -gt 1))) { throw 'Invalid component' }
        if ($Key -eq 'vn') { $length2 += $number * $number }
        $number.ToString('R', [Globalization.CultureInfo]::InvariantCulture)
    }
    if ($Key -eq 'vn' -and [math]::Abs($length2 - 1) -gt 0.00001) { throw 'Expected a unit normal' }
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
            $shaded = $null -ne $item.PSObject.Properties['normals']
            if ($shaded -and ($item.normals -isnot [array] -or $item.normals.Count -ne $item.triangles.Count)) {
                throw 'Mesh and normal counts differ'
            }
            for ($i=0; $i -lt $item.triangles.Count; $i++) {
                $triangle = $item.triangles[$i]
                if ($triangle.Count -ne 3) { throw 'Expected triangle' }
                foreach ($point in $triangle) { Write-Triple $obj 'v' $point 1 }
                if ($shaded) {
                    $corners = $item.normals[$i]
                    if ($corners -isnot [array] -or $corners.Count -ne 3) { throw 'Expected three corner normals' }
                    foreach ($normal in $corners) { Write-Triple $obj 'vn' $normal 1 }
                    $obj.WriteLine('f -3//-3 -2//-2 -1//-1')
                } else {
                    $obj.WriteLine('f -3 -2 -1')
                }
            }
        }
    } finally { $mtl.Dispose() }
} finally { $obj.Dispose() }
