param([string]$Archive)
$ErrorActionPreference='Stop'
$root=Split-Path $PSScriptRoot
$spec=Get-Content -Encoding UTF8 "$PSScriptRoot/occt.json"|ConvertFrom-Json
$cache=New-Item -ItemType Directory -Force "$root/target/cache"
$dest=if($env:INDUFORGE_OCCT_DIR){(Resolve-Path $env:INDUFORGE_OCCT_DIR).Path}else{"$root/target/occt"}
if(!$env:INDUFORGE_OCCT_DIR -and !(Test-Path "$dest/.ready-$($spec.tag)")) {
    if(!$Archive){
        $Archive="$cache/occt.zip"
        if(!(Test-Path $Archive) -or (Get-FileHash $Archive).Hash -ne $spec.sha256){
            curl.exe -fL --retry 3 --connect-timeout 20 --output "$Archive.partial" $spec.url
            if($LASTEXITCODE){throw 'Download failed; use -Archive with a local combined SDK zip'}
            Move-Item -LiteralPath "$Archive.partial" -Destination $Archive -Force
        }
    }
    if((Get-FileHash -LiteralPath $Archive).Hash -ne $spec.sha256){throw 'OCCT archive failed SHA-256 verification'}
    New-Item -ItemType Directory -Force $dest|Out-Null
    tar.exe -xf $Archive -C $dest
    if($LASTEXITCODE){throw 'Could not unpack OCCT archive'}
    $inner="$dest/opencascade-8.0.2-vc14-64-combined.zip"
    if(Test-Path $inner){tar.exe -xf $inner -C $dest; if($LASTEXITCODE){throw 'Nested SDK extraction failed'}}
}
$header=Get-ChildItem $dest -Recurse -File -Filter Standard_Version.hxx |Select-Object -First 1
if(!$header){throw 'SDK missing headers'}
if(!(Get-ChildItem $dest -Recurse -Filter TKernel.lib)){throw 'No MSVC import libraries'}
if(!$env:INDUFORGE_OCCT_DIR){$spec.sha256|Set-Content -Encoding ascii "$dest/.ready-$($spec.tag)"}
Write-Host "OCCT SDK: $dest"

