[CmdletBinding()]
param([string]$ReuseDriver,[switch]$Signed)
if($Signed -and !$ReuseDriver){throw 'Signed packaging requires -ReuseDriver'}
if($ReuseDriver){$ReuseDriver=(Resolve-Path -LiteralPath $ReuseDriver -ErrorAction Stop).Path}
$ErrorActionPreference='Stop'
Push-Location $PSScriptRoot
try{
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    $dir=(New-Item -ItemType Directory "target/dist-$([Guid]::NewGuid().ToString('N'))").FullName
    function Write-LiteDisplayArchive([string]$Folder,[string]$File){
        $files=Get-ChildItem $Folder -Recurse -File -Force | Sort-Object FullName
        $files | ForEach-Object {
            "$((Get-FileHash $_.FullName).Hash)  $($_.FullName.Substring($Folder.Length+1).Replace('\','/'))"
        } | Set-Content "$Folder/SHA256SUMS" -Encoding ascii
        & "$Folder/verify.ps1" -Demo
        $tmp="$Folder.zip"
        [IO.Compression.ZipFile]::CreateFromDirectory($Folder,$tmp)
        Copy-Item $tmp $File -Force
        if((Get-FileHash $File).Hash -ne (Get-FileHash $tmp).Hash){throw 'Stale release package'}
        Get-FileHash $File | Format-List Hash,Path
    }
    foreach($item in '.cargo','Cargo.toml','Cargo.lock','LICENSE','README.md','README.en.md','docs','src','tests','examples','skills','connect.ps1','Connect.cmd','build.ps1','bundle.ps1','verify.ps1','.gitignore'){
        Copy-Item -LiteralPath $item -Destination $dir -Recurse -Force
    }
    New-Item -Type Directory "$dir/driver" | Out-Null
    Get-ChildItem driver -File | Copy-Item -Destination "$dir/driver"
    Copy-Item target/release/litedisplay.exe -Destination $dir
    foreach($binary in 'candidate_lab','pixel_lab','agent_loop','workflow','texture_lab','verify_delta','compare','cycles','modes_lab','rate_lab','watch_lab','tune','region_lab','projection_lab','browser_lab','recovery_lab'){
        Copy-Item "target/release/examples/$binary.exe" -Destination $dir
    }
    if($ReuseDriver){
        New-Item -Type Directory "$dir/driver/package"|Out-Null
        foreach($member in 'LiteDisplay.dll','LiteDisplay.inf','LiteDisplay.cat'){
            Copy-Item -LiteralPath (Join-Path $ReuseDriver $member) -Destination "$dir/driver/package"
        }
        & ./driver/check-frozen.ps1 -Package "$dir/driver/package" -Signed:$Signed
    }else{
    Expand-Archive target/driver.zip -DestinationPath "$dir/driver/package"
    foreach($inputFile in 'target/LiteDisplay.dll','driver/LiteDisplay.inf'){
        $fileName=Split-Path $inputFile -Leaf
        if((Get-FileHash "$dir/driver/package/$fileName").Hash -ne (Get-FileHash $inputFile).Hash){
            throw "Driver archive does not match $inputFile"
        }
    }
    }
    $runtime=(New-Item -Type Directory "$dir-runtime").FullName
    New-Item -Type Directory "$runtime/driver","$runtime/docs","$runtime/examples" | Out-Null
    Copy-Item "$dir/skills" "$runtime/skills" -Recurse
    Copy-Item "$dir/connect.ps1","$dir/Connect.cmd" $runtime
    Copy-Item "$dir/docs/mcp.md" "$runtime/docs"
    Copy-Item "$dir/litedisplay.exe","$dir/LICENSE","$dir/Cargo.lock","$dir/verify.ps1" $runtime
    Copy-Item "$dir/driver/package","$dir/driver/LICENSE","$dir/driver/manage.ps1","$dir/driver/lab-cert.ps1","$dir/driver/frozen.json","$dir/driver/check-frozen.ps1" "$runtime/driver" -Recurse
    Copy-Item "$dir/docs/THIRD-PARTY.txt","$dir/docs/driver.md" "$runtime/docs"
    Copy-Item "$dir/examples/client.ps1","$dir/examples/subscribe.ps1" "$runtime/examples"
    Copy-Item "$dir/docs/runtime.md" "$runtime/README.md"
    Write-LiteDisplayArchive $runtime (Join-Path $PSScriptRoot 'target/LiteDisplay-runtime-win-x64.zip')
    Write-LiteDisplayArchive $dir (Join-Path $PSScriptRoot 'target/LiteDisplay-win-x64.zip')
}finally{Pop-Location}

