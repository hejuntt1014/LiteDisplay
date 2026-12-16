param([switch]$Lab,[int]$Seconds=300,[int]$Seed=517,[int]$Restarts=6)
$ErrorActionPreference='Stop'
if(!$Lab -or $Seconds -lt 30 -or $Seconds -gt 7200 -or $Restarts -lt 0 -or $Restarts -gt 50){throw 'Use -Lab in an isolated guest'}
$random=[Random]::new($Seed)
$active=@{}
$clock=[Diagnostics.Stopwatch]::StartNew()
$workflow=(Resolve-Path '.\workflow.exe').Path
function Start-ScreenClient([int]$Index){
    $p=[Diagnostics.Process]::new()
    $p.StartInfo.FileName=$workflow
    $p.StartInfo.Arguments="--lab 1 $($Seconds+60)"
    $p.StartInfo.UseShellExecute=$false
    $p.StartInfo.CreateNoWindow=$true
    $p.StartInfo.RedirectStandardOutput=$true
    $p.StartInfo.RedirectStandardError=$true
    [void]$p.Start()
    $active[$Index]=@{Process=$p;Out=$p.StandardOutput.ReadToEndAsync();Err=$p.StandardError.ReadToEndAsync()}
    "start index=$Index pid=$($p.Id)"
}
function Stop-ScreenClient([int]$Index){
    $entry=$active[$Index];$p=$entry.Process
    $unexpected=$p.HasExited
    if(!$unexpected){$p.Kill();$p.WaitForExit()}
    $log=$entry.Out.Result
    $err=$entry.Err.Result
    "stop index=$Index pid=$($p.Id) unexpected=$unexpected"
    $log.Trim()
    if($err){$err.Trim()}
    $p.Dispose(); $active.Remove($Index)
    if($unexpected -or !$log.Contains('ready_ms=')){throw 'A worker exited early or did not become ready'}
}
function Get-Paths{
    $paths=(& .\litedisplay.exe screens) -join ''
    if($LASTEXITCODE){throw 'Cannot enumerate displays'}
    return $paths
}
function Assert-Screens([int]$Expected){
    foreach($entry in $active.Values){
        if($entry.Process.HasExited){throw "worker died $($entry.Process.Id)"}
    }
    $paths=Get-Paths
    $n=($paths | ConvertFrom-Json).Count
    if($n -ne $Expected){throw "expected $Expected visible paths, got $n"}
    "s=$([int]$clock.Elapsed.TotalSeconds) paths=$n owners=$($active.Count)"
}
$baseline=Get-Paths
$n=($baseline | ConvertFrom-Json).Count
try{
    foreach($i in 0..3){Start-ScreenClient $i;Start-Sleep -Seconds 4}
    Assert-Screens ($n+4)
    for($i=0;$i -lt $Restarts;$i++){
        Start-Sleep -Seconds ($random.Next(6,13))
        Assert-Screens ($n+4)
        $victim=$random.Next(0,4)
        Stop-ScreenClient $victim
        Start-Sleep -Milliseconds 1300
        Assert-Screens ($n+3)
        Start-ScreenClient $victim
        Start-Sleep -Seconds 5
        Assert-Screens ($n+4)
    }
    while($clock.Elapsed.TotalSeconds -lt $Seconds){Start-Sleep -Seconds 10;Assert-Screens ($n+4)}
    foreach($index in 3..0){Stop-ScreenClient $index;Start-Sleep -Milliseconds 750}
    Start-Sleep -Seconds 2
    if($baseline -ne (Get-Paths)){throw 'Baseline not restored'}
    "PASS seed=$Seed restarts=$Restarts restored=true"
}finally{
    foreach($entry in $active.Values){
        $p=$entry.Process;if(!$p.HasExited){$p.Kill();$p.WaitForExit()};$entry.Out.Result;$entry.Err.Result;$p.Dispose()
    }
}
