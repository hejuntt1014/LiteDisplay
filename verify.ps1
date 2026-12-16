[CmdletBinding()]
param([switch]$Demo)
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath $PSScriptRoot).Path
$manifest=Join-Path $root 'SHA256SUMS'
if(!(Test-Path -LiteralPath $manifest)){throw 'Run this check from the extracted release archive'}
$seen=@{}
foreach($entry in Get-Content -LiteralPath $manifest){
    if($entry -notmatch '^([0-9A-Fa-f]{64})  ([A-Za-z0-9_.\-/]+)$'){throw 'Malformed release manifest'}
    $expected=$Matches[1]
    $relative=$Matches[2]
    if($seen.ContainsKey($relative)){throw "Duplicate entry $relative"}
    $seen[$relative]=$true
    $path=[IO.Path]::GetFullPath((Join-Path $root $relative))
    if(!$path.StartsWith($root+'\',[StringComparison]::OrdinalIgnoreCase)){throw 'Path outside package'}
    if((Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash -ne $expected){throw "Hash mismatch $relative"}
}
foreach($item in 'litedisplay.exe','driver/package/LiteDisplay.dll','driver/package/LiteDisplay.inf','driver/package/LiteDisplay.cat','Cargo.lock'){
    if(!$seen.ContainsKey($item)){throw "Missing entry $item"}
}
"Verified $($seen.Count) files"
if($Demo){
    $exe=Join-Path $root 'litedisplay.exe'
    $responses='{"v":1,"op":"open"}','{"v":1,"op":"next"}','{"v":1,"op":"change","timeout_ms":500}','{"v":1,"op":"observe","max_side":80}','{"v":1,"op":"close"}' | & $exe serve --demo
    if($LASTEXITCODE -ne 0 -or $responses.Count -ne 5){throw 'Protocol check failed'}
    $rows=@($responses|ForEach-Object {$_|ConvertFrom-Json})
    foreach($row in $rows){if(!$row.ok){throw $row.error}}
    $area=$rows[2].data.dirty
    if($area.x -ne 60 -or $area.y -ne 40 -or $area.width -ne 100 -or $area.height -ne 50){throw 'Unexpected damage'}
    $png=[Convert]::FromBase64String($rows[3].data.png)
    if($png.Length -lt 32 -or [BitConverter]::ToString($png,0,8) -ne '89-50-4E-47-0D-0A-1A-0A'){throw 'Invalid PNG'}
    'Demo protocol, changed area and PNG verified'
}
