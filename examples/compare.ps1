param([string]$Exe='.\compare.exe', [switch]$Lab)
$ErrorActionPreference='Stop'
if(!$Lab){throw 'Requires an isolated guest with a dedicated VDD by MTT test output'}
function Measure-Capture([string]$Target,[string]$Backend,[int]$Samples){
    & $Exe --lab $Target $Samples $Backend
    if($LASTEXITCODE){throw "$Target / $Backend failed"}
    Start-Sleep -Milliseconds 500
}
foreach($id in 'vdd','5','5','vdd','vdd','5'){ Measure-Capture $id all 80 }
Measure-Capture 0 all 100
Measure-Capture 0 passive 100
Measure-Capture 1 direct 100
