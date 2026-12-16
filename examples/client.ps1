param([string]$Exe='litedisplay.exe',[string]$OutputPath='frame.png',[switch]$Demo)
$ErrorActionPreference='Stop'
$p=[Diagnostics.Process]::new()
$p.StartInfo.FileName=(Resolve-Path $Exe).Path
$p.StartInfo.Arguments=if($Demo){'serve --demo'}else{'serve --virtual'}
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.RedirectStandardInput=$true
$p.StartInfo.RedirectStandardOutput=$true
[void]$p.Start()
function Invoke-DisplayRequest($Request){
    $Request.v=1
    $p.StandardInput.WriteLine(($Request|ConvertTo-Json -Compress))
    $response=$p.StandardOutput.ReadLine()|ConvertFrom-Json
    if(!$response.ok -and $response.error -ne 'TIMEOUT'){throw $response.error}
    if(!$response.ok){Write-Host 'TIMEOUT';return}
    $response.data
}
try {
    $result=Invoke-DisplayRequest @{op='open';mode=1}
    if(!$Demo -and (!$result.screen -or $result.screen.primary -or $result.screen.mirrored)){throw 'No extension'}
    $result.screen
    Invoke-DisplayRequest @{op='next'}
    Invoke-DisplayRequest @{op='change';rect=@{x=60;y=40;width=100;height=50};timeout_ms=1500}
    $shot=Invoke-DisplayRequest @{op='png'}
    if(!$shot.png){throw 'No frame'}
    $out=[IO.File]::Open($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputPath),'CreateNew')
    try{$bytes=[Convert]::FromBase64String($shot.png);$out.Write($bytes,0,$bytes.Length)} finally {$out.Dispose()}
    Invoke-DisplayRequest @{op='close'}
} finally {
    $p.StandardInput.Close()
    if(!$p.WaitForExit(5000)){$p.Kill()}
    $p.Dispose()
}

