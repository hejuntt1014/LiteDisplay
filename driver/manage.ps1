[CmdletBinding()]
param(
    [Parameter(Mandatory)][ValidateSet('diagnose','sign','install','repair','remove')][string]$Action,
    [string]$Package="$PSScriptRoot\package",
    [string]$Devcon="$PSScriptRoot\..\target\deps\c\tools\10.0.26100.0\x64\devcon.exe",
    [string]$SignTool="${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.0.26100.0\x64\signtool.exe",
    [string]$Thumbprint,
    [switch]$Lab
)
$ErrorActionPreference='Stop'
$hwid='Root\LiteDisplay'
function Get-LiteDevices {
    Get-PnpDevice -Class Display -ErrorAction Stop | Where-Object { $_.HardwareID -contains $hwid }
}
function Invoke-Devcon([string[]]$Arguments){
    & $Devcon @Arguments
    if($LASTEXITCODE -eq 1){throw 'Restart the lab VM before continuing'}
    if($LASTEXITCODE -ne 0){throw "DevCon failed $LASTEXITCODE"}
}
if($Action -eq 'diagnose'){
    Get-LiteDevices | Format-List FriendlyName,Status,InstanceId,Problem,HardwareID
    Get-CimInstance Win32_PnPSignedDriver | Where-Object DeviceName -eq 'LiteDisplay Device' |
        Format-Table DeviceName,DriverVersion,InfName,IsSigned
    return
}
if(!$Lab){throw 'Lab operation requires -Lab'}
if(!([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){throw 'Administrator required'}
$cat=Join-Path $Package 'LiteDisplay.cat'
$inf=Join-Path $Package 'LiteDisplay.inf'
if($Action -eq 'sign'){
    if($Thumbprint -notmatch '^[a-fA-F0-9]{40}$'){throw 'Specify a lab certificate thumbprint'}
    & $SignTool sign /sm /sha1 $Thumbprint /fd SHA256 $cat
    if($LASTEXITCODE){throw 'Catalog signing failed'}
    return
}
$nodes=@(Get-LiteDevices)
if($nodes.Count -gt 1){throw 'Multiple LiteDisplay adapters'}
if($Action -eq 'remove'){
    if($nodes.Count){
        $node=$nodes[0]
        $oem=(Get-PnpDeviceProperty -InstanceId $node.InstanceId -KeyName DEVPKEY_Device_DriverInfPath).Data
        if($oem -notmatch '^oem\d+\.inf$' -or !(Select-String -LiteralPath "$env:windir\INF\$oem" -SimpleMatch $hwid)){throw 'Unrecognized driver package'}
        Invoke-Devcon @('remove',"@$($node.InstanceId)")
        pnputil.exe /delete-driver $oem
        if($LASTEXITCODE){throw 'Package removal incomplete'}
    }
    return
}
foreach($member in $inf,(Join-Path $Package 'LiteDisplay.dll')){
    & $SignTool verify /pa /c $cat $member
    if($LASTEXITCODE){throw 'Untrusted or mismatched package'}
}
if(!(Select-String -LiteralPath $inf -SimpleMatch $hwid)){throw 'Unexpected hardware ID'}
if(!$nodes.Count){Invoke-Devcon @('install',$inf,$hwid)}
elseif($Action -eq 'repair'){
    Invoke-Devcon @('update',$inf,$hwid)
    Invoke-Devcon @('restart',"@$($nodes[0].InstanceId)")
}
Start-Sleep -Seconds 2
$active=@(Get-LiteDevices)
if($active.Count -ne 1 -or $active[0].Status -ne 'OK'){throw 'Device unavailable'}
$active | Format-Table Status,FriendlyName,InstanceId
