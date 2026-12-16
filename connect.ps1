[CmdletBinding(SupportsShouldProcess)]
param(
    [ValidateSet('Codex','Claude','Cursor','Hermes')][string]$Client='Codex',
    [ValidateSet('Install','Status','Remove')][string]$Action='Install',
    [switch]$Demo,[switch]$SkillOnly,
    [string]$Root,[string]$Exe
)
$ErrorActionPreference='Stop'
$utf8=[Text.UTF8Encoding]::new($false,$true)
$who=$Client.ToLowerInvariant()
$homePath=if($Root){[IO.Path]::GetFullPath($Root)}else{$HOME}
$base=Join-Path $homePath ".$who"
if(!$Root -and $who -eq 'codex' -and $env:CODEX_HOME){$base=$env:CODEX_HOME}
if(!$Root -and $who -eq 'hermes' -and $env:HERMES_HOME){$base=$env:HERMES_HOME}
switch($who){
    'codex'  {$config=Join-Path $base 'config.toml'; $style='toml'}
    'claude' {$config=Join-Path $homePath '.claude.json'; $style='json'}
    'cursor' {$config=Join-Path $base 'mcp.json'; $style='json'}
    'hermes' {$config=Join-Path $base 'config.yaml'; $style='yaml'}
}
$skills=if($who -eq 'codex'){Join-Path $homePath '.agents\skills'}else{Join-Path $base 'skills'}
$skill=Join-Path $skills 'litedisplay'
$receipt=Join-Path $skill 'installation.json'
$dest=Join-Path $skill 'bin\litedisplay.exe'
$source=Join-Path $PSScriptRoot 'skills\litedisplay'
if(!$Exe){$Exe=Join-Path $PSScriptRoot 'litedisplay.exe'}
$files=@('SKILL.md','agents\openai.yaml','scripts\session.ps1')
function Assert-SafeFolder([string]$dir){
    while($dir){
        if((Test-Path -LiteralPath $dir) -and ((Get-Item -Force -LiteralPath $dir).Attributes -band [IO.FileAttributes]::ReparsePoint)){throw "Linked path requires manual setup: $dir"}
        $parent=Split-Path -Path $dir -Parent
        if(!$parent -or $parent -eq $dir){break}
        $dir=$parent
    }
}
function Read-Settings {
    if(Test-Path -LiteralPath $config){return [IO.File]::ReadAllText($config,$utf8)}
    return ''
}
function Write-Settings([string]$old,[string]$new){
    if((Read-Settings) -cne $old){throw 'Settings changed concurrently. Retry.'}
    $folder=Split-Path $config -Parent
    [IO.Directory]::CreateDirectory($folder)|Out-Null
    $tmp=Join-Path $folder ([guid]::NewGuid().ToString('N')+'.tmp')
    try{
        [IO.File]::WriteAllText($tmp,$new,$utf8)
        if(Test-Path -LiteralPath $config){
            $bak="$tmp.bak"
            [IO.File]::Replace($tmp,$config,$bak)
            try{[IO.File]::Delete($bak)}catch{Write-Warning 'Remove the temporary settings backup in your profile.'}
        }else{[IO.File]::Move($tmp,$config)}
    }finally{if([IO.File]::Exists($tmp)){[IO.File]::Delete($tmp)}}
}
function Add-Settings([string]$old){
    $nl=if($old.Contains("`r`n")){"`r`n"}else{"`n"}
    $cmd=$dest|ConvertTo-Json -Compress
    $argv=if($Demo){'["mcp","--demo"]'}else{'["mcp"]'}
    $lead=if($old.Length -and !$old.EndsWith("`n")){$nl}else{''}
    $createdSection=$false
    switch($style){
        'toml'{
            if($old -match '(?im)^\s*(?:\[+\s*)?["'']?mcp_servers["'']?\s*(?:\.\s*["'']?litedisplay\b|=)' -or $old -match '(?im)^\s*["'']?litedisplay["'']?\s*='){throw 'Existing or inline MCP entry. Use manual configuration.'}
            $fragment=$lead+'[mcp_servers.litedisplay]'+$nl+'command = '+$cmd+$nl+'args = '+$argv+$nl
            $next=$old+$fragment
        }
        'yaml'{
            if($old -match '(?im)^\s*["'']?litedisplay["'']?\s*:' -or $old -match '(?m)^(---|\.\.\.|[\[{])'){throw 'Existing or non-block YAML configuration. Use manual configuration.'}
            $heads=[regex]::Matches($old,'(?m)^mcp_servers:[ \t]*(?:#[^\r\n]*)?(?:\r?\n|$)')
            if($heads.Count -gt 1 -or (!$heads.Count -and $old -match '(?im)^["'']?mcp_servers["'']?:')){throw 'Inline or ambiguous mcp_servers. Use manual configuration.'}
            $indent='  '
            if($heads.Count){
                $idx=$heads[0].Index+$heads[0].Length
                if($old.Substring($idx) -match '^(?:[ \t]*(?:#[^\r\n]*)?\r?\n)*( +)\S'){$indent=$Matches[1]}
                $prefix=if($old.Substring(0,$idx).EndsWith("`n")){''}else{$nl}
            }else{$idx=$old.Length;$prefix=$lead+'mcp_servers:'+$nl;$createdSection=$true}
            $fragment=$prefix+$indent+'litedisplay:'+$nl+$indent+'  command: '+$cmd+$nl+$indent+'  args: '+$argv+$nl
            $next=$old.Insert($idx,$fragment)
        }
        'json'{
            $doc=if($old.Trim()){$old}else{'{}'}
            if(!$doc.TrimStart().StartsWith('{')){throw 'Expected a JSON object'}
            $tree=$doc|ConvertFrom-Json
            $nodes=[regex]::Matches($doc,'"mcpServers"\s*:\s*\{')
            $member='"litedisplay":{"command":'+$cmd+',"args":'+$argv+'}'
            if($null -ne $tree.mcpServers){
                if($nodes.Count -ne 1 -or $tree.mcpServers.PSObject.Properties['litedisplay']){throw 'Ambiguous or existing LiteDisplay configuration'}
                $idx=$nodes[0].Index+$nodes[0].Length
            }else{
                if($doc -match '"mcpServers"\s*:'){throw 'Unsupported MCP configuration'}
                $idx=$doc.IndexOf('{')+1;$member='"mcpServers":{'+$member+'}';$createdSection=$true
            }
            $fragment=if($doc.Substring($idx).TrimStart().StartsWith('}')){$member}else{$member+','}
            $next=$doc.Insert($idx,$fragment)
            if(($next|ConvertFrom-Json).mcpServers.litedisplay.command -cne $dest){throw 'MCP configuration verification failed'}
        }
    }
    return @{content=$next;fragment=$fragment;createdSection=$createdSection}
}
function Remove-Settings([string]$old,$record){
    $fragment=$record.fragment
    $first=$old.IndexOf($fragment,[StringComparison]::Ordinal)
    if($first -lt 0 -or $first -ne $old.LastIndexOf($fragment,[StringComparison]::Ordinal)){throw 'Managed entry changed. Remove only the litedisplay entry manually.'}
    $next=$old.Remove($first,$fragment.Length)
    if($style -eq 'json'){[void]($next|ConvertFrom-Json)}
    if($style -eq 'yaml' -and $record.createdSection -and $old.Substring($first+$fragment.Length) -match '^\s+[^#\s]'){
        throw 'Additional servers share this YAML section. Preserve the section and remove litedisplay manually.'
    }
    if($style -eq 'toml' -and $old.Substring($first+$fragment.Length) -match '^(?:\s|#[^\n]*\n)*[^\s#\[]'){throw 'Additional server settings detected. Review manually.'}
    return $next
}
function Remove-OwnedFiles($record){
    foreach($name in $files+@('bin\litedisplay.exe','installation.json')){
        $file=Join-Path $skill $name
        if([IO.File]::Exists($file)){[IO.File]::Delete($file)}
    }
    foreach($name in 'agents','scripts','bin','.'){
        $dir=[IO.Path]::GetFullPath((Join-Path $skill $name))
        if([IO.Directory]::Exists($dir) -and ![IO.Directory]::GetFileSystemEntries($dir).Length){[IO.Directory]::Delete($dir,$false)}
    }
}
Assert-SafeFolder $skill
Assert-SafeFolder $config
Assert-SafeFolder $receipt
$record=if(Test-Path -LiteralPath $receipt){[IO.File]::ReadAllText($receipt,$utf8)|ConvertFrom-Json}
if($record -and ($record.client -ne $who -or $record.exe -ne $dest -or $record.config -ne $config)){throw 'Different installation owns this directory'}
$old=if($SkillOnly -and !$record){''}else{Read-Settings}
$linked=$record -and $record.fragment -and $old.Contains($record.fragment)
if($Action -eq 'Status'){
    [pscustomobject]@{client=$who;config=$config;skill=$skill;installed=[bool]$record;mcp=[bool]$linked;demo=[bool]$record.demo}
    return
}
if($record){
    foreach($file in $files+@('bin\litedisplay.exe')){
        $path=Join-Path $skill $file
        Assert-SafeFolder $path
        if(!(Test-Path -LiteralPath $path) -or (Get-FileHash -LiteralPath $path).Hash -ne $record.files.$file){throw "Managed file changed: $file"}
    }
}
if($Action -eq 'Remove'){
    if(!$record){return}
    $next=$old
    if($record.fragment -and $linked){$next=Remove-Settings $old $record}
    elseif($record.fragment -and $old -match '(?i)litedisplay'){throw 'MCP entry changed. Review manually.'}
    if($PSCmdlet.ShouldProcess($skill,"Disconnect LiteDisplay from $who")){
        if($old -cne $next){
            if($record.createdFile -and $next -in @('','{}') -and (Read-Settings) -ceq $old){[IO.File]::Delete($config)}
            else{Write-Settings $old $next}
        }
        Remove-OwnedFiles $record
    }
    return
}
$hash=(Get-FileHash -LiteralPath $Exe).Hash
if($record){
    if(($record.skillOnly -or $linked) -and $hash -eq $record.sha256 -and $record.demo -eq [bool]$Demo -and $record.skillOnly -eq [bool]$SkillOnly){
        'LiteDisplay is already connected.';return
    }
    throw 'Remove the current integration before switching mode or version.'
}
if(Test-Path -LiteralPath $skill){throw 'Existing skill directory is not managed by this installer'}
$plan=if($SkillOnly){@{content=$old;fragment='';createdSection=$false}}else{Add-Settings $old}
if(!$PSCmdlet.ShouldProcess($skill,"Connect LiteDisplay to $who (MCP=$(!$SkillOnly), demo=$Demo)")){return}
$manifest=@{createdFile=(!(Test-Path -LiteralPath $config));client=$who;config=$config;exe=$dest;sha256=$hash;demo=[bool]$Demo;skillOnly=[bool]$SkillOnly;fragment=$plan.fragment;createdSection=$plan.createdSection;files=@{}}
New-Item -ItemType Directory -Path $skill -ErrorAction Stop|Out-Null
try{
    foreach($name in $files+@('bin\litedisplay.exe')){
        $from=if($name -eq 'bin\litedisplay.exe'){$Exe}else{Join-Path $source $name}
        $to=Join-Path $skill $name
        [IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($to))|Out-Null
        [IO.File]::Copy($from,$to,$false)
        $manifest.files[$name]=(Get-FileHash -LiteralPath $to).Hash
    }
    [IO.File]::WriteAllText($receipt,($manifest|ConvertTo-Json -Depth 6),$utf8)
    if(!$SkillOnly){Write-Settings $old $plan.content}
}catch{Remove-OwnedFiles $manifest;throw}
"LiteDisplay connected to $who. Restart the client to discover it."
