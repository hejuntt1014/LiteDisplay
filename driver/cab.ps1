[CmdletBinding()]
param([string]$Package="$PSScriptRoot\package",[string]$Symbols="$PSScriptRoot\..\target\LiteDisplay.pdb")
$ErrorActionPreference='Stop'
& "$PSScriptRoot\check-frozen.ps1" -Package $Package
$pin=Get-Content "$PSScriptRoot\frozen.json" -Raw|ConvertFrom-Json
if((Get-FileHash -LiteralPath $Symbols).Hash -ne $pin.pdb){throw 'Debug symbol mismatch'}
$target=Join-Path $PSScriptRoot '..\target'
$dir=New-Item -Type Directory -Path (Join-Path $target ('cab-'+[guid]::NewGuid().ToString('N')))
New-Item -Type Directory -Path "$dir\LiteDisplay","$dir\verify" |Out-Null
foreach($ext in 'dll','inf','cat'){Copy-Item -LiteralPath "$Package\LiteDisplay.$ext" -Destination "$dir\LiteDisplay\LiteDisplay.$ext"}
Copy-Item -LiteralPath $Symbols -Destination "$dir\LiteDisplay\LiteDisplay.pdb"
Push-Location $dir
try {
Copy-Item "$PSScriptRoot\driver.ddf" driver.ddf
makecab.exe /F driver.ddf |Out-Null
if($LASTEXITCODE){throw 'CAB generation failed'}
expand.exe -F:* Disk1\LiteDisplay.cab verify |Out-Null
if($LASTEXITCODE){throw 'CAB inspection failed'}
foreach($ext in 'dll','inf','cat','pdb'){
    $name="LiteDisplay\LiteDisplay.$ext"
    if((Get-FileHash $name).Hash -ne (Get-FileHash "verify\$name").Hash){throw "CAB mismatch $name"}
}
Copy-Item Disk1\LiteDisplay.cab "$target\LiteDisplay-unsigned.cab" -Force
Get-FileHash "$target\LiteDisplay-unsigned.cab" | Format-List Hash,Path
}finally{Pop-Location}
