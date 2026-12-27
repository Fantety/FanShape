#Requires -Version 5.1
# The bundled converter streams one world-space object at a time, including v1 without normals.
[CmdletBinding()]
param([Parameter(Mandatory)][string]$Scene, [Parameter(Mandatory)][string]$Destination, [string]$Cli)
$ErrorActionPreference = 'Stop'
$Cli = & "$PSScriptRoot/Resolve-FanShape.ps1" -Cli $Cli
$result = & $Cli obj $Scene $Destination --json
if ($LASTEXITCODE) { throw "FanShape OBJ conversion failed: $result" }
