param([string]$Exe='.\litedisplay.exe',[switch]$Lab)
$ErrorActionPreference='Stop'
if(!$Lab){throw 'Disposable guest required'}
$p=[Diagnostics.Process]::new()
$p.StartInfo.FileName=(Resolve-Path $Exe).Path
$p.StartInfo.Arguments='serve --virtual'
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.CreateNoWindow=$true
$p.StartInfo.RedirectStandardOutput=$true
$p.StartInfo.RedirectStandardInput=$true
[void]$p.Start()
function Invoke-Screen([string]$Op,$Params=@{},[string]$Expected=''){
    $Params.v=1
    $Params.op=$Op
    $Params.timeout_ms=6000
    $p.StandardInput.WriteLine(($Params|ConvertTo-Json -Depth 12 -Compress))
    $line=$p.StandardOutput.ReadLineAsync()
    if(!$line.Wait(12000)){throw 'unresponsive server'}
    $r=$line.Result|ConvertFrom-Json
    if($Expected){
        if($r.ok -or $r.error -ne $Expected){throw "expected $Expected"}
        return
    }
    if(!$r.ok){throw "$Op returned $($r.error)"}
    return $r.data
}
try{
    $base=Invoke-Screen open @{mode='1280x720'}
    $plan=Invoke-Screen tiles
    if(!$plan.parts -or $plan.delivery -ne 'baseline'){throw 'Expected baseline'}
    $serial=$plan.revision
    foreach($mode in '1920x1080@60','1920x1080@30','1280x720@60'){
        $status=Invoke-Screen resize @{mode=$mode}
        if($status.slot -ne $base.slot -or $status.screen.id -ne $base.screen.id){throw 'Lease changed'}
        Invoke-Screen check @{since=$serial} 'STALE_OBSERVATION'
        $next=Invoke-Screen next
        $serial=$next.revision
        "mode=$mode slot=$($status.slot) w=$($status.screen.width) h=$($status.screen.height) hz=$($status.screen.hz)"
    }
    $quiet=Invoke-Screen watch @{rect=@{x=100;y=100;width=300;height=200};watch=@{quiet_ms=300;tolerance=2;max_changed_bp=8}}
    if($quiet.watch.outcome -ne 'quiet'){throw 'No quiet region'}
    [void](Invoke-Screen close)
    $roi=@{x=107;y=225;width=191;height=91}
    $status=Invoke-Screen open @{mode=1;region=$roi}
    $crop=Invoke-Screen png
    if($crop.width -ne 191 -or $crop.height -ne 91 -or $crop.backend -ne 'region'){throw 'Unexpected crop'}
    Invoke-Screen png @{rect=@{x=1;y=0;width=191;height=91}} 'INVALID_REGION'
    Invoke-Screen resize @{mode=0} 'UNSUPPORTED'
    [void](Invoke-Screen close)
    'PASS resize, stale guard, watch, fixed subscription'
}finally{
    $p.StandardInput.Close()
    if(!$p.WaitForExit(5000)){$p.Kill()}
    $p.Dispose()
}
