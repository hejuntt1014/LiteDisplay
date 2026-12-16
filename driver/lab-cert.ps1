# Run only inside a disposable test VM. Private key never leaves the machine store.
param([Parameter(Mandatory)][ValidateSet('create','remove')][string]$Action,[switch]$Lab,[string]$Thumbprint)
$ErrorActionPreference='Stop'
if(!$Lab){throw 'Requires an isolated test VM and -Lab'}
$subject='CN=LiteDisplay Temporary Lab'
if($Action -eq 'create'){
    $cert=New-SelfSignedCertificate -Type CodeSigningCert -Subject $subject -KeyExportPolicy NonExportable -CertStoreLocation Cert:\LocalMachine\My -NotAfter (Get-Date).AddDays(7)
    $cert.Thumbprint
    foreach($name in 'Root','TrustedPublisher'){
        $store=[Security.Cryptography.X509Certificates.X509Store]::new($name,'LocalMachine')
        $store.Open('ReadWrite')
        try{$store.Add([Security.Cryptography.X509Certificates.X509Certificate2]::new($cert.RawData))}finally{$store.Close()}
    }
}else{
    if($Thumbprint -notmatch '^[a-fA-F0-9]{40}$'){throw 'Expected certificate thumbprint'}
    foreach($name in 'TrustedPublisher','Root','My'){
        $path="Cert:\LocalMachine\$name\$Thumbprint"
        if(!(Test-Path -LiteralPath $path)){continue}
        if((Get-Item -LiteralPath $path).Subject -ne $subject){throw 'Unexpected certificate'}
        if($name -eq 'My'){Remove-Item -LiteralPath $path -DeleteKey}else{Remove-Item -LiteralPath $path}
    }
}
