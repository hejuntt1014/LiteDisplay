[CmdletBinding()]
param([string]$Package="$PSScriptRoot\package",[switch]$Signed,
    [string]$SignTool)
$ErrorActionPreference='Stop'
$pin=Get-Content -Raw -LiteralPath "$PSScriptRoot\frozen.json"|ConvertFrom-Json
$expected=@{'LiteDisplay.dll'=$pin.dll;'LiteDisplay.inf'=$pin.inf}
if(!$Signed){$expected['LiteDisplay.cat']=$pin.unsignedCat}
$items=@(Get-ChildItem -LiteralPath $Package -Force)
if($items.Count -ne 3 -or ($items | Where-Object { $_.PSIsContainer -or ($_.Attributes -band [IO.FileAttributes]::ReparsePoint) })){throw 'Expected exactly DLL, INF and CAT files'}
foreach($name in $expected.Keys){
    $path=Join-Path $Package $name
    if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $expected[$name]){throw "Driver freeze mismatch: $name. Stop and review."}
}
$cat=Join-Path $Package 'LiteDisplay.cat'
if($Signed){
    if((Get-FileHash -LiteralPath $cat).Hash -eq $pin.unsignedCat){throw 'The returned catalog is still unsigned'}
    if(!$SignTool){$SignTool=Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe'}
    & $SignTool verify /kp /v $cat
    if($LASTEXITCODE){throw 'Catalog policy verification failed'}
    foreach($name in $expected.Keys){
        & $SignTool verify /kp /v /c $cat (Join-Path $Package $name)
        if($LASTEXITCODE){throw "Catalog verification failed for $name"}
    }
}
"Driver $($pin.version) ABI $($pin.abi) frozen hashes match. Signed policy checked: $([bool]$Signed)"
