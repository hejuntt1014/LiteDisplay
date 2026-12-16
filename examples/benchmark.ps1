param([string]$Exe='.\pixel_lab.exe')
$ErrorActionPreference='Stop'
$p=[Diagnostics.Process]::new()
$p.StartInfo.FileName=(Resolve-Path $Exe).Path
$p.StartInfo.Arguments='gpu --warm --bench'
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.RedirectStandardOutput=$true
[void]$p.Start()
while($null -ne ($line=$p.StandardOutput.ReadLine())){
 $line
 if($line -like 'phase=* elapsed_ms*'){
 $p.Refresh()
 $base=$p.TotalProcessorTime.TotalMilliseconds
 $clock=[Diagnostics.Stopwatch]::StartNew()
 $gpu=@()
 foreach($j in 1..3){
 Start-Sleep -Milliseconds 800
 $engines=Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -Filter "Name LIKE 'pid_$($p.Id)_%'" -ErrorAction SilentlyContinue
 if($engines){$gpu+=($engines | Measure-Object UtilizationPercentage -Maximum).Maximum}
 }
 if(!$p.HasExited){
 $p.Refresh()
 $cpu=[math]::Round(($p.TotalProcessorTime.TotalMilliseconds-$base)*100/$clock.ElapsedMilliseconds/[Environment]::ProcessorCount,2)
 "ms=$($clock.ElapsedMilliseconds) cpuPct=$cpu workingSetMiB=$([math]::Round($p.WorkingSet64/1MB,1)) gpuPeak=$($gpu -join ',')"
 }
 }
}
$p.WaitForExit()
"exit=$($p.ExitCode)"
$p.Dispose()
