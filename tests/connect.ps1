param([string]$Exe="$PSScriptRoot\..\target\release\litedisplay.exe")
$ErrorActionPreference='Stop'
$exePath=(Resolve-Path -LiteralPath $Exe).Path
$install=Join-Path $PSScriptRoot '../connect.ps1'
$root=Join-Path $PSScriptRoot ("../target/clients "+[guid]::NewGuid().ToString('N'))
$entries=@{
  codex=@('.codex/config.toml',"[mcp_servers.existing]`ncommand = `"tool`"")
  cursor=@('.cursor/mcp.json','{"mcpServers":{"existing":{"command":"tool"}},"flag":true}')
  claude=@('.claude.json','{"flag":true,"other":{"title":"unchanged"}}')
  hermes=@('.hermes/config.yaml',"# settings`nmcp_servers:`n  existing:`n    command: tool`nmodel: local`n")
}
foreach($client in $entries.Keys){
    $config=Join-Path $root $entries[$client][0]
    [IO.Directory]::CreateDirectory((Split-Path $config))|Out-Null
    [IO.File]::WriteAllText($config,$entries[$client][1],[Text.UTF8Encoding]::new($false))
    $prior=(Get-FileHash -LiteralPath $config).Hash
    $settings=@{Client=$client;Root=$root;Demo=$true;Exe=$exePath}
    & $install @settings -WhatIf
    if((Get-FileHash $config).Hash -ne $prior){throw 'WhatIf changed config'}
    & $install @settings
    & $install @settings
    $status=& $install @settings -Action Status
    if(!$status.installed -or !$status.mcp -or !$status.demo){throw "unregistered $client"}
    Copy-Item $config "$root/$client.sample"
    $session=Join-Path $status.skill 'scripts/session.ps1'
    $frame=& $session -Task {param($send,$screen) & $send @{op='png';width=100}}
    if($frame.width -ne 100 -or $frame.backend -ne 'demo'){throw 'incorrect CLI result'}
    & $install @settings -Action Remove
    if((Get-FileHash $config).Hash -ne $prior -or (Test-Path $status.skill)){throw "restore failed $client"}
    & $install @settings -SkillOnly
    if((Get-FileHash $config).Hash -ne $prior){throw "skill-only config changed $client"}
    & $install @settings -Action Remove
}
[IO.File]::WriteAllText("$root/.cursor/mcp.json",'{"mcpServers":{"litedisplay":{"command":"untouched"}}}')
$denied=$false
try{& $install -Client Cursor -Root $root -Exe $exePath}catch{$denied=$true}
if(!$denied){throw 'overwrite allowed'}
"PASS independent profile $root"
