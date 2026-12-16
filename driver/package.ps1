$ErrorActionPreference='Stop'
Push-Location "$PSScriptRoot/.."
try {
    & "$PSScriptRoot/build.cmd"
    if ($LASTEXITCODE) {throw 'Compilation failed'}
    $kit='target/deps/c'
    & "$kit/tools/10.0.26100.0/x64/infverif.exe" /u /v driver/LiteDisplay.inf
    if ($LASTEXITCODE) {throw 'Invalid INF'}
    foreach($rule in '/w','/h'){
        & "$kit/tools/10.0.26100.0/x64/infverif.exe" $rule /v driver/LiteDisplay.inf
        if ($LASTEXITCODE) {throw "Invalid INF $rule"}
    }
    $apis="$kit/build/10.0.26100.0/universalDDIs/x64"
    $validation=& "$kit/bin/10.0.26100.0/x64/apivalidator.exe" -BinaryPath:target/LiteDisplay.dll "-SupportedApiXmlFiles:$apis/UniversalDDIs.xml" "-ModuleWhiteListXmlFiles:$apis/ModuleWhitelist.xml"
    $validation
    if($LASTEXITCODE -or ($validation -match 'but is missing')){throw 'Driver API validation failed'}
    $folder=New-Item -ItemType Directory -Path "target/pkg-$([guid]::NewGuid().ToString('N'))"
    Copy-Item driver/LiteDisplay.inf,target/LiteDisplay.dll -Destination $folder
    & "$kit/bin/10.0.26100.0/x86/Inf2Cat.exe" "/driver:$($folder.FullName)" /os:10_VB_X64,10_CO_X64,10_GE_X64 /uselocaltime
    if ($LASTEXITCODE -or !(Test-Path "$folder/LiteDisplay.cat")) {throw 'Catalog failed'}
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $temp=$folder.FullName+'.zip'
    [IO.Compression.ZipFile]::CreateFromDirectory($folder.FullName,$temp)
    $archive=[IO.Compression.ZipFile]::OpenRead($temp)
    try{
        if($archive.Entries.Count -ne 3){throw 'Incomplete package'}
        foreach($file in $archive.Entries){
            $stream=$file.Open()
            try{
                if((Get-FileHash -InputStream $stream).Hash -ne (Get-FileHash (Join-Path $folder.FullName $file.Name)).Hash){throw 'Archive mismatch'}
            }finally{$stream.Dispose()}
        }
    }finally{$archive.Dispose()}
    Copy-Item -LiteralPath $temp -Destination target/driver.zip -Force
    if((Get-FileHash $temp).Hash -ne (Get-FileHash target/driver.zip).Hash){throw 'Stale package'}
    (Get-FileHash target/LiteDisplay.dll).Hash
} finally {Pop-Location}

