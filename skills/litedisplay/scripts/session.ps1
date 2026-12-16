[CmdletBinding()]
param([Parameter(Mandatory)][scriptblock]$Task,[string]$Mode='1280x720',[switch]$Demo,[string]$Exe)
$ErrorActionPreference='Stop'
if(!$Exe){
    $receipt=Join-Path $PSScriptRoot '../installation.json'
    if(Test-Path -LiteralPath $receipt){
        $record=Get-Content -Raw -Encoding UTF8 -LiteralPath $receipt|ConvertFrom-Json
        $Exe=$record.exe
        if((Get-FileHash -LiteralPath $Exe).Hash -ne $record.sha256){throw 'Installed binary changed. Check the package and reconnect.'}
        if($record.demo){$Demo=$true}
    }else{$Exe=Join-Path $PSScriptRoot '../../../litedisplay.exe'}
}
$process=[Diagnostics.Process]::new()
$process.StartInfo.FileName=(Resolve-Path -LiteralPath $Exe).Path
$process.StartInfo.Arguments=if($Demo){'serve --demo'}else{'serve --virtual'}
$process.StartInfo.CreateNoWindow=$true
$process.StartInfo.UseShellExecute=$false
$process.StartInfo.RedirectStandardInput=$true
$process.StartInfo.RedirectStandardOutput=$true
$process.StartInfo.StandardOutputEncoding=[Text.Encoding]::UTF8
[void]$process.Start()
$send={
    param([hashtable]$Request)
    $Request.v=1
    $process.StandardInput.WriteLine(($Request|ConvertTo-Json -Depth 16 -Compress))
    $read=$process.StandardOutput.ReadLineAsync()
    if(!$read.Wait(36000)){throw 'Server timeout'}
    $reply=$read.Result|ConvertFrom-Json
    if(!$reply.ok){throw "LiteDisplay $($reply.error)"}
    $reply.data
}.GetNewClosure()
try{
    $lease=& $send @{op='open';mode=$Mode;timeout_ms=7000}
    if(!$Demo -and (!$lease.screen -or $lease.screen.primary -or $lease.screen.mirrored)){throw 'No safe extension'}
    & $Task $send $lease.screen
}finally{
    try{if(!$process.HasExited){$process.StandardInput.Close();if(!$process.WaitForExit(3000)){$process.Kill()}}}finally{$process.Dispose()}
}
