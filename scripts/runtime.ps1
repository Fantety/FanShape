param([string]$Sdk,[string]$Runtime)
$ErrorActionPreference='Stop'
$vswhere="${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
$vs=& $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
$dump=(Get-ChildItem "$vs/VC/Tools/MSVC/*/bin/Hostx64/x64/dumpbin.exe" |Sort-Object FullName -Descending |Select-Object -First 1).FullName
$crt=Get-ChildItem "$vs/VC/Redist/MSVC/*/x64/Microsoft.*.CRT" -Directory|Sort-Object FullName -Descending|Select-Object -First 1
$files=@{}
Get-ChildItem $Sdk -Recurse -File -Filter *.dll | Where-Object FullName -NotMatch '[/\\](debug|bind|x86|ia32)[/\\]' | ForEach-Object {$files[$_.Name]=$_.FullName}
if($crt){Get-ChildItem $crt.FullName -Filter *.dll|ForEach-Object {$files[$_.Name]=$_.FullName}}
$bin="$Runtime/bin"
$deps=[Collections.Generic.Queue[string]]::new()
$deps.Enqueue('forge_occt.dll'); $seen=@{}
while($deps.Count){
    $item=$deps.Dequeue(); if($seen[$item]){continue}; $seen[$item]=$true
    if($files[$item]) {Copy-Item -LiteralPath $files[$item] -Destination "$bin/$item" -Force}
    $lines=& $dump /NOLOGO /DEPENDENTS "$bin/$item"
    if($LASTEXITCODE){throw "dumpbin failed: $item"}
    foreach($line in $lines){
        $name=$line.Trim()
        if($name -notmatch '^[a-zA-Z0-9._-]+\.dll$'){continue}
        if($files[$name]){$deps.Enqueue($name)}
        elseif($name -notmatch '^(api-ms-|ext-ms-)' -and !(Test-Path "$env:SystemRoot/System32/$name")){throw "Missing DLL: $name required by $item"}
    }
}
$seen.Keys|Sort-Object|Set-Content "$Runtime/libraries.txt" -Encoding ascii
