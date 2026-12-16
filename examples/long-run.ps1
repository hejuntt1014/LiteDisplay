param([switch]$Lab,[string]$Mode='1920x1080',[ValidateRange(10,7200)][int]$Seconds=3660)
$ErrorActionPreference='Stop'
if(!$Lab -or $Mode -notmatch '^([0-9]{1,2}|[0-9]{3,4}x[0-9]{3,4}(@[0-9]{2})?)$'){
    throw 'Explicit -Lab and a valid mode are required'
}
$p=[Diagnostics.Process]::new()
$p.StartInfo.FileName=(Resolve-Path .\workflow.exe).Path
$p.StartInfo.Arguments="--lab $Mode $Seconds"
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.CreateNoWindow=$true
$p.StartInfo.RedirectStandardOutput=$true
$p.StartInfo.RedirectStandardError=$true
[void]$p.Start()
try{
    $errors=$p.StandardError.ReadToEndAsync()
    while($true){
        $read=$p.StandardOutput.ReadLineAsync()
        if(!$read.Wait(90000)){throw 'No progress within 90 seconds'}
        $line=$read.Result
        if($null -eq $line){break}
        $line
        $p.Refresh()
        if(!$p.HasExited){
            $cpu=$p.TotalProcessorTime.TotalSeconds.ToString('F6',[Globalization.CultureInfo]::InvariantCulture)
            "sample s=$([int]((Get-Date)-$p.StartTime).TotalSeconds) cpu=$cpu ws=$($p.WorkingSet64) mem=$($p.PrivateMemorySize64) handles=$($p.HandleCount)"
        }
    }
    if(!$p.WaitForExit(5000)){throw 'Worker did not exit'}
    if($p.ExitCode -ne 0){throw "Worker failed $($p.ExitCode) $($errors.Result)"}
    "soak exit=$($p.ExitCode)"
}finally{
    if(!$p.HasExited){$p.Kill();$p.WaitForExit()}
    $p.Dispose()
}
