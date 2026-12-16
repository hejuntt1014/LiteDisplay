param([string]$Exe='.\litedisplay.exe')
$ErrorActionPreference='Stop'
$p=[Diagnostics.Process]::new()
$p.StartInfo.FileName=(Resolve-Path $Exe).Path
$p.StartInfo.Arguments='serve --virtual'
$p.StartInfo.UseShellExecute=$false
$p.StartInfo.RedirectStandardInput=$true
$p.StartInfo.RedirectStandardOutput=$true
[void]$p.Start()
function Invoke-Frame($op,$width=1280){
    $p.StandardInput.WriteLine((@{op=$op;v=1;mode=1;width=$width}|ConvertTo-Json -Compress))
    $res=$p.StandardOutput.ReadLine()|ConvertFrom-Json
    if(!$res.ok){throw $res.error}
    $res.data
}
try{
    $s=Invoke-Frame open
    $static=Invoke-Frame stable
    "adapter=$($static.render_adapter)"
    $s.screen | Format-List device,width,height,dpi,hz
    foreach($width in 0,320,1280){
        $p.Refresh()
        $base=$p.TotalProcessorTime.TotalMilliseconds
        $gpu=@()
        $clock=[Diagnostics.Stopwatch]::StartNew()
        $n=0
        while($clock.ElapsedMilliseconds -lt 4000){
            if($width){$r=Invoke-Frame png $width;$n++}
            Start-Sleep -Milliseconds 200
            if($gpu.Count -lt 3){
                $engines=Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -Filter "Name LIKE 'pid_$($p.Id)_%'" -ErrorAction SilentlyContinue
                if($engines){$gpu+=($engines|Measure-Object UtilizationPercentage -Maximum).Maximum}
            }
        }
        $p.Refresh()
        $cpu=[math]::Round(($p.TotalProcessorTime.TotalMilliseconds-$base)*100/$clock.ElapsedMilliseconds/[Environment]::ProcessorCount,2)
        "width=$width frames=$n ms=$($clock.ElapsedMilliseconds) cpuPct=$cpu workingSetMiB=$([math]::Round($p.WorkingSet64/1MB,1)) lastSeq=$($r.seq) gpuPeak=$($gpu -join ',')"
    }
    [void](Invoke-Frame close)
}finally{
    $p.StandardInput.Close()
    if(!$p.WaitForExit(5000)){$p.Kill()}
    $p.Dispose()
}

