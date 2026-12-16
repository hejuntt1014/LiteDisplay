$ErrorActionPreference = 'Stop'
$deps = Join-Path $PSScriptRoot '../target/deps'
New-Item -ItemType Directory -Force $deps | Out-Null
$package = Join-Path $deps 'wdk.zip'
if (!(Test-Path -LiteralPath $package)) {
    curl.exe -fsSL --retry 2 https://api.nuget.org/v3-flatcontainer/microsoft.windows.wdk.x64/10.0.26100.1/microsoft.windows.wdk.x64.10.0.26100.1.nupkg -o $package
    if ($LASTEXITCODE) { throw 'WDK download failed' }
}
if ((Get-FileHash -LiteralPath $package).Hash -ne '247B2919AE451F65BA5F1CD51C7C39730FB0FC383D607F3E8AB317FDDC8A8239') { throw 'Unexpected WDK archive' }
tar.exe -xf $package -C $deps 'c/Include' 'c/Lib/wdf/umdf/x64/2.25' 'c/Lib/10.0.26100.0/um/x64/iddcx/1.2'
if ($LASTEXITCODE) { throw 'WDK extraction failed' }
tar.exe -xf $package -C $deps 'c/tools//10.0.26100.0/x64/infverif.exe' 'c/build/10.0.26100.0/bin/x64/infverif.dll'
if ($LASTEXITCODE) { throw 'InfVerif extraction failed' }
$tools = Join-Path $deps 'c/tools/10.0.26100.0/x64'
Copy-Item (Join-Path $deps 'c/build/10.0.26100.0/bin/x64/infverif.dll') $tools
& (Join-Path $tools 'infverif.exe') /u /v (Join-Path $PSScriptRoot 'LiteDisplay.inf')
if ($LASTEXITCODE) { throw 'Universal INF check failed' }
tar.exe -xf $package -C $deps 'c/bin/10.0.26100.0/x86' 'c/tools//10.0.26100.0/x64/devcon.exe'
if ($LASTEXITCODE) { throw 'WDK tools extraction failed' }
tar.exe -xf $package -C $deps 'c/bin/10.0.26100.0/x64' 'c/build/10.0.26100.0/universalDDIs/x64'
if ($LASTEXITCODE) { throw 'API validation tools unavailable' }
