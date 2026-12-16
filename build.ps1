[CmdletBinding()]
param([string]$ReuseDriver,[switch]$Signed)
if($Signed -and !$ReuseDriver){throw 'Signed packaging requires -ReuseDriver'}
if($ReuseDriver){$ReuseDriver=(Resolve-Path -LiteralPath $ReuseDriver -ErrorAction Stop).Path}
$ErrorActionPreference='Stop'
Push-Location $PSScriptRoot
try {
    cargo build --locked --release --bin litedisplay --examples
    if($LASTEXITCODE){throw 'SDK or CLI failed'}
    cargo test --locked --release
    if($LASTEXITCODE){throw 'SDK tests failed'}
    rustc --edition 2024 --test driver/lease.rs -o target/lease-test.exe
    if($LASTEXITCODE){throw 'Driver tests did not compile'}
    & .\target\lease-test.exe
    if($LASTEXITCODE){throw 'Driver tests failed'}
    if(!$ReuseDriver){
        & .\driver\prepare.ps1
        & .\driver\package.ps1
    }
    & .\bundle.ps1 -ReuseDriver $ReuseDriver -Signed:$Signed
} finally {Pop-Location}
