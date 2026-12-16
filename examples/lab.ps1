param([string]$Exe='.\litedisplay.exe',[int]$Cycles=26,[int]$PauseMs=0)
$ErrorActionPreference='Stop'
$exePath=(Resolve-Path $Exe).Path
function Start-ReaderProcess {
    $client=[Diagnostics.Process]::new()
    $client.StartInfo.FileName=$exePath
    $client.StartInfo.Arguments='serve --virtual'
    $client.StartInfo.UseShellExecute=$false
    $client.StartInfo.RedirectStandardInput=$true
    $client.StartInfo.RedirectStandardOutput=$true
    [void]$client.Start()
    return $client
}
function Invoke-LabRequest($c,$op,$fields=@{}){
    $fields.v=1
    $fields.op=$op
    $c.StandardInput.WriteLine(($fields|ConvertTo-Json -Compress))
    $line=$c.StandardOutput.ReadLineAsync()
    if(!$line.Wait(12000)){throw "blocked $op"}
    $r=$line.Result|ConvertFrom-Json
    if(!$r.ok){throw "$op $($r.error)"}
    $r.data
}
function Get-Baseline {
    $text=& $exePath screens
    if($LASTEXITCODE){throw 'screen query failed'}
    ($text -join '')
}
$before=Get-Baseline
$clients=@()
try {
    for($i=0;$i -lt 5;$i++){$clients+=Start-ReaderProcess}
    $c=$clients[0]
    foreach($i in 0..($Cycles-1)){
        $mode=$i%13
        $s=Invoke-LabRequest $c open @{mode=$mode}
        $f=Invoke-LabRequest $c next
        if($s.screen.primary -or $s.screen.mirrored -or !$f.seq){throw 'no extended frame'}
        "cycle=$i slot=$($s.slot) mode=$mode actual=$($s.screen.width)x$($s.screen.height) transport=$($f.backend)"
        [void](Invoke-LabRequest $c close)
        if($PauseMs){Start-Sleep -Milliseconds $PauseMs}
    }
    for($i=0;$i -lt 4;$i++){
        $s=Invoke-LabRequest $clients[$i] open @{mode=1}
        "client=$i slot=$($s.slot) id=$($s.screen.id)"
    }
    $denied=$false
    try{[void](Invoke-LabRequest $clients[4] open @{mode=1})}catch{$denied=$true; "fifth=$_"}
    if(!$denied){throw 'unexpected capacity'}
    $c.StandardInput.WriteLine('{"v":1,"op":"png"}')
    Start-Sleep -Milliseconds 800
    $other=Invoke-LabRequest $clients[3] png @{width=120}
    "concurrent PNG bytes=$([Convert]::FromBase64String($other.png).Length)"
    $c.Kill()
    $c.WaitForExit()
    Start-Sleep -Milliseconds 700
    $new=Invoke-LabRequest $clients[4] open @{mode=1}
    "reused=$($new.slot)"
    foreach($j in 1..4){
        $f=Invoke-LabRequest $clients[$j] next
        "survived=$($f.slot) seq=$($f.seq)"
    }
}finally{
    foreach($p in $clients){if(!$p.HasExited){$p.StandardInput.Close();if(!$p.WaitForExit(3000)){$p.Kill()}};$p.Dispose()}
    Start-Sleep -Milliseconds 1200
    $after=Get-Baseline
    "baseline_restored=$($before -eq $after)"
    if($before -ne $after){throw 'topology mismatch'}
}
