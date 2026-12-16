param([switch]$Lab,[string]$Exe='.\litedisplay.exe')
$ErrorActionPreference='Stop'
if(!$Lab){throw 'Requires -Lab in an isolated guest'}
Add-Type -AssemblyName System.Drawing
Add-Type -AssemblyName System.Windows.Forms
$binary=(Resolve-Path -LiteralPath $Exe).Path
function Start-LiteServer {
    $p=[Diagnostics.Process]::new()
    $p.StartInfo.FileName=$binary
    $p.StartInfo.Arguments='mcp'
    $p.StartInfo.CreateNoWindow=$true
    $p.StartInfo.UseShellExecute=$false
    $p.StartInfo.RedirectStandardInput=$true
    $p.StartInfo.RedirectStandardOutput=$true
    [void]$p.Start()
    $p
}
function Invoke-Rpc($child,$method,$payload) {
    $id=[guid]::NewGuid().ToString()
    $q=@{jsonrpc='2.0';id=$id;method=$method;params=$payload}
    $child.StandardInput.WriteLine(($q|ConvertTo-Json -Depth 10 -Compress))
    $pending=$child.StandardOutput.ReadLineAsync()
    if(!$pending.Wait(18000)){throw 'RPC timeout'}
    $reply=$pending.Result|ConvertFrom-Json
    if($reply.id -ne $id -or $reply.error){throw "RPC $method failed $($reply.error.message)"}
    $reply.result
}
function Initialize-LiteServer($child){
    $h=Invoke-Rpc $child initialize @{protocolVersion='2025-11-25';capabilities=@{};clientInfo=@{name='lab';version='1'}}
    if($h.serverInfo.name -ne 'litedisplay'){throw 'expected real display server'}
    $child.StandardInput.WriteLine('{"jsonrpc":"2.0","method":"notifications/initialized"}')
}
function Invoke-Tool($name,$arguments=@{}) {
    $r=Invoke-Rpc $server 'tools/call' @{name=$name;arguments=$arguments}
    if($r.isError){throw "$name $($r.structuredContent.detail)"}
    if($r.structuredContent.simulated){throw 'simulation'}
    $r
}
function Stop-LiteServer($child){
    if(!$child.HasExited){
        $child.StandardInput.Close()
        if(!$child.WaitForExit(4000)){$child.Kill();$child.Dispose();throw 'server did not exit on EOF'}
    }
    $child.Dispose()
}
function Assert-Topology {
    for($i=0;$i -lt 20;$i++){
        Start-Sleep -Milliseconds 150
        if(((& $binary screens)-join '') -eq $baseline){return}
    }
    throw 'baseline not restored'
}
$baseline=(& $binary screens)-join ''
$server=Start-LiteServer
$other=Start-LiteServer
$form=$null
try{
    Initialize-LiteServer $server
    Initialize-LiteServer $other
    $list=Invoke-Rpc $server 'tools/list' @{}
    if($list.tools.Count -ne 8){throw 'tools missing'}
    $d=(Invoke-Tool display_diagnose).structuredContent
    if(!$d.interface_present){throw 'driver missing'}
    "tools=8 driver_abi=$($d.driver.major)"
    $new=(Invoke-Tool display_create @{mode='1280x720';timeout_ms=7500}).structuredContent
    $id=$new.lease_id
    $s=$new.screen
    if(!$id -or $s.primary -or $s.mirrored -or $s.width -ne 1280){throw 'not an extension'}
    if((Invoke-Tool display_list).structuredContent.leases.Count -ne 1){throw 'owner missing'}
    $refused=Invoke-Rpc $other 'tools/call' @{name='display_release';arguments=@{lease_id=$id}}
    if(!$refused.isError -or $refused.structuredContent.error -ne 'UNKNOWN_LEASE'){throw 'cross-client access'}
    $form=[Windows.Forms.Form]::new()
    $form.StartPosition='Manual';$form.FormBorderStyle='None';$form.TopMost=$true
    $form.SetBounds($s.x,$s.y,$s.width,$s.height)
    $form.BackColor=[Drawing.Color]::FromArgb(27,79,155)
    $form.Show()
    $roi=@{x=140;y=140;width=120;height=80}
    foreach($red in 27,197){
        $form.BackColor=[Drawing.Color]::FromArgb($red,79,155)
        $form.Refresh();[Windows.Forms.Application]::DoEvents()
        if($red -eq 197){
            $change=Invoke-Tool display_wait @{lease_id=$id;condition='change';rect=$roi;since=$revision;timeout_ms=5000}
            if($change.structuredContent.outcome -ne 'changed'){throw 'change not detected'}
        }
        $matched=$false
        for($attempt=0;$attempt -lt 24;$attempt++){
            [Windows.Forms.Application]::DoEvents()
            Start-Sleep -Milliseconds 160
            $shot=Invoke-Tool display_capture @{lease_id=$id;rect=$roi}
            $revision=$shot.structuredContent.revision
            if($shot.content[1].type -ne 'image'){throw 'missing PNG'}
            $stream=[IO.MemoryStream]::new([Convert]::FromBase64String($shot.content[1].data))
            $image=[Drawing.Bitmap]::new($stream)
            try{
                if($image.Width -ne 120 -or $image.Height -ne 80){throw 'incorrect crop'}
                $matched=$true
                for($y=0;$y -lt 80 -and $matched;$y++){for($x=0;$x -lt 120;$x++){
                    $pixel=$image.GetPixel($x,$y)
                    if($pixel.R -ne $red -or $pixel.G -ne 79 -or $pixel.B -ne 155){$matched=$false;break}
                }}
            }finally{$image.Dispose();$stream.Dispose()}
            if($matched){break}
        }
        if(!$matched){throw 'pixel mismatch'}
        "matched=9600 color=$red,79,155 backend=$($shot.structuredContent.backend)"
    }
    $form.Close();$form.Dispose();$form=$null
    $resize=(Invoke-Tool display_resize @{lease_id=$id;mode='1920x1080';timeout_ms=7000}).structuredContent
    if($resize.screen.width -ne 1920 -or $resize.screen.id -ne $s.id){throw 'wrong resize'}
    $status=(Invoke-Tool display_status @{lease_id=$id}).structuredContent
    if($status.cached_bytes -ne (1920*1080*4)){throw 'frame status'}
    [void](Invoke-Tool display_release @{lease_id=$id})
    Assert-Topology
    [void](Invoke-Tool display_create @{mode='1280x720'})
}finally{
    if($form){$form.Dispose()}
    Stop-LiteServer $other
    Stop-LiteServer $server
}
Assert-Topology
'PASS change, cross-client denial, resize, release, EOF, topology'
