use super::*;
use serde_json::Value;
fn ps(ctx:&Context<'_>,adapter:&str,script:&str)->Result<(Vec<Entry>,bool),String>{
    let root=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory unavailable.")?;
    let exe=root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script=format!("$ErrorActionPreference='Stop'; [Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false); $rows=@(& {{ {script} }}); ConvertTo-Json -InputObject $rows -Compress -Depth 4");
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",&script])?;
    parse_rows(adapter,&raw)
}
fn parse_rows(adapter:&str,raw:&str)->Result<(Vec<Entry>,bool),String>{
    let value:Value=serde_json::from_str(raw).map_err(|_|"Invalid native startup response.")?;
    let rows=value.as_array().ok_or("Invalid startup inventory.")?;
    let mut entries=Vec::new();let mut complete=rows.len()<MAX_ROWS;
    for row in rows.iter().take(MAX_ROWS){
        let field=|key:&str|row.get(key).and_then(Value::as_str).filter(|v|clean(v));
        let (Some(id),Some(name),Some(scope),Some(kind),Some(trigger),Some(configured),Some(runtime))=(field("id"),field("name"),field("scope"),field("kind"),field("trigger"),field("configured"),field("runtime"))else{complete=false;continue;};
        let mut entry=readonly(adapter,id,name,scope,kind,trigger,configured,runtime,"Native approval, protection or restoration requires review.");
        if adapter=="windows-tasks"{entry.can_review=row.get("canReview").and_then(Value::as_bool)==Some(true);if let Some(revision)=field("revision").filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit())){entry.revision=Some(revision.into());entry.can_toggle=entry.can_review;entry.limitation=None;}}
        if adapter=="windows-packaged-startup"{
            entry.configured="unknown".into();entry.runtime="unknown".into();
            entry.limitation=Some("Package manifest declaration only. Actual per-user approval is unknown; use native Startup Apps settings.".into());
            entry.target=field("target").map(str::to_owned);
        }
        entries.push(entry);
    }Ok((entries,complete))
}
pub fn folders(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-startup-folder",r#"
foreach($s in @('Startup','CommonStartup')){
  $path=[Environment]::GetFolderPath($s); if(!$path){@{partial=$true};continue}
  $scope=if($s -eq 'Startup'){'user'}else{'system'}
  $items=@(Get-ChildItem -LiteralPath $path -File -Force | Select-Object -First 4097)
  if($items.Count -gt 4096){@{partial=$true}}
  foreach($entry in @($items | Select-Object -First 4096)){
    if($entry.Name -ieq 'desktop.ini'){continue}
    @{id=$scope+'/'+$entry.Name;name=$entry.Name;scope=$scope;kind='application';trigger='login';configured='unknown';runtime='unknown'}
  }
}
"#)}
pub fn registry(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-registry",r#"
foreach($h in @('CurrentUser','LocalMachine')){
  $scope=if($h -eq 'CurrentUser'){'user'}else{'system'}
  foreach($view in @('Registry32','Registry64')){
    if($view -eq 'Registry64' -and ![Environment]::Is64BitOperatingSystem){continue}
    $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]$h,[Microsoft.Win32.RegistryView]$view)
    try{
      foreach($kind in @('Run','RunOnce')){
        $key=$base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\'+$kind)
        if(!$key){continue}
        try{$names=@($key.GetValueNames());if($names.Count -gt 4096){@{partial=$true}}
        foreach($name in @($names | Select-Object -First 4096)){
          if(!$name){continue}; $trigger=if($kind -eq 'RunOnce'){'login-once'}else{'login'}
          @{id=$scope+'/'+$view+'/'+$kind+'/'+$name;name=$name;scope=$scope;kind='application';trigger=$trigger;configured='unknown';runtime='unknown'}
        }}finally{$key.Dispose()}
      }
    }finally{$base.Dispose()}
  }
}
"#)}
const TASK_FUNCTIONS:&str=r#"
function Current-Sid([string]$identity) {
  if(!$identity){return $false}
  try {
    $sid=if($identity -match '^S-\d-'){[Security.Principal.SecurityIdentifier]::new($identity)}else{([Security.Principal.NTAccount]::new($identity)).Translate([Security.Principal.SecurityIdentifier])}
    return $sid.Value -eq [Security.Principal.WindowsIdentity]::GetCurrent().User.Value
  } catch { return $false }
}
function Eligible-Task($task) {
  if(!$task -or $task.TaskPath -like '\Microsoft\*' -or $task.TaskPath -ieq '\Microsoft\'){return $false}
  if($task.TaskName -match '[\x00-\x1f*?\[\]\\]' -or $task.TaskPath -match '[\x00-\x1f*?\[\]]'){return $false}
  if(@($task.Triggers).Count -ne 1 -or $task.Triggers[0].CimClass.CimClassName -ne 'MSFT_TaskLogonTrigger'){return $false}
  if(@($task.Actions).Count -ne 1 -or $task.Actions[0].CimClass.CimClassName -ne 'MSFT_TaskExecAction'){return $false}
  return (Current-Sid $task.Principal.UserId) -and (Current-Sid $task.Triggers[0].UserId) -and ([string]$task.Principal.LogonType -eq 'Interactive') -and ([string]$task.Principal.RunLevel -eq 'Limited') -and !$task.Settings.Hidden
}
function Task-Row($task,$reviewed) {
  $triggers=@($task.Triggers | ForEach-Object {$_.CimClass.CimClassName})
  $trigger=if($triggers -contains 'MSFT_TaskBootTrigger' -and $triggers -contains 'MSFT_TaskLogonTrigger'){'boot/login'}elseif($triggers -contains 'MSFT_TaskBootTrigger'){'boot'}else{'login'}
  $eligible=Eligible-Task $task
  $row=@{id=$task.TaskPath+$task.TaskName;name=$task.TaskName;scope=if($eligible){'user'}else{'system'};kind='application';trigger=$trigger;configured=if($task.Settings.Enabled){'enabled'}else{'disabled'};runtime=$task.State.ToString().ToLowerInvariant();canReview=$eligible}
  if($reviewed -and $eligible){
    $xml=Export-ScheduledTask -TaskPath $task.TaskPath -TaskName $task.TaskName
    $sha=[Security.Cryptography.SHA256]::Create()
    try{
      $row.revision=[BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes([string]$xml))).Replace('-','').ToLowerInvariant()
      $definition=[xml]$xml
      $enabledNodes=@($definition.SelectNodes("/*[local-name()='Task']/*[local-name()='Settings']/*[local-name()='Enabled']"))
      if($enabledNodes.Count -gt 1){throw 'Ambiguous task enabled setting.'}
      foreach($node in $enabledNodes){[void]$node.ParentNode.RemoveChild($node)}
      $row.definition=[BitConverter]::ToString($sha.ComputeHash([Text.Encoding]::UTF8.GetBytes($definition.OuterXml))).Replace('-','').ToLowerInvariant()
    }finally{$sha.Dispose()}
  }
  return $row
}
function Exact-Task($d){
  $matches=@(Get-ScheduledTask -TaskPath $d.path -TaskName $d.name | Where-Object {$_.TaskPath -ceq $d.path -and $_.TaskName -ceq $d.name})
  if($matches.Count -ne 1 -or !(Eligible-Task $matches[0])){throw 'Task is missing, ambiguous or protected.'}
  return $matches[0]
}
"#;
pub fn tasks(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    ps(ctx,"windows-tasks",&format!("{TASK_FUNCTIONS}\n{}",r#"
Get-ScheduledTask | Where-Object { @($_.Triggers | Where-Object {$_.CimClass.CimClassName -in @('MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger')}).Count -gt 0 } | Select-Object -First 4096 | ForEach-Object { Task-Row $_ $false }
"#))
}
fn task_identity(id:&str)->Result<(&str,&str),String>{
    if !clean(id)||!id.starts_with('\\')||id.contains(['*','?','[',']']){return Err("Invalid task identity.".into());}
    let n=id.rfind('\\').ok_or("Invalid task path.")?;
    let (path,name)=id.split_at(n+1);
    if name.is_empty()||path.split('\\').any(|p|matches!(p,"."|".."))||path.to_ascii_lowercase().starts_with("\\microsoft\\"){return Err("Protected or invalid task identity.".into());}
    Ok((path,name))
}
fn task_action(ctx:&Context<'_>,id:&str,change:Option<(&str,bool)>)->Result<Entry,String>{
    let(path,name)=task_identity(id)?;
    let data=serde_json::json!({"path":path,"name":name,"revision":change.map(|x|x.0),"enabled":change.map(|x|x.1)});
    let encoded=serde_json::to_vec(&data).map_err(|e|e.to_string())?.iter().map(|b|b.to_string()).collect::<Vec<_>>().join(",");
    let script=format!("{TASK_FUNCTIONS}\n$d=ConvertFrom-Json ([Text.Encoding]::UTF8.GetString([byte[]]@({encoded})))\n{}",r#"
$task=Exact-Task $d
$before=Task-Row $task $true
if($null -ne $d.revision){
  if($before.revision -cne $d.revision){throw 'Task changed; review again.'}
  if([bool]$task.Settings.Enabled -ne [bool]$d.enabled){
    if($d.enabled){Enable-ScheduledTask -InputObject $task | Out-Null}else{Disable-ScheduledTask -InputObject $task | Out-Null}
  }
  $task=Exact-Task $d
  if([bool]$task.Settings.Enabled -ne [bool]$d.enabled){throw 'Task configuration could not be verified.'}
  $after=Task-Row $task $true
  if($after.definition -cne $before.definition -or $after.configured -cne $(if($d.enabled){'enabled'}else{'disabled'})){throw 'Task definition changed; reconciliation required.'}
  $after
}else{$before}
"#);
    if let Some((revision,enabled))=change{
        let reviewed=review_task(ctx,id)?;
        if reviewed.revision.as_deref()!=Some(revision){return Err("Task changed; review again.".into());}
        if reviewed.configured==if enabled{"enabled"}else{"disabled"}{return Ok(reviewed);}
        // PowerShell repeats the exact review inside the mutation process.
        ctx.mutation_boundary()?;
    }
    let(rows,complete)=ps(ctx,"windows-tasks",&script)?;
    if !complete||rows.len()!=1{return Err("Task evidence incomplete or ambiguous.".into());}
    let row=rows.into_iter().next().filter(|r|r.id==id&&r.can_toggle).ok_or("Task review did not return exact writable evidence.")?;
    Ok(row)
}
pub fn review_task(ctx:&Context<'_>,id:&str)->Result<Entry,String>{task_action(ctx,id,None)}
pub fn toggle_task(ctx:&Context<'_>,id:&str,revision:&str,enabled:bool)->Result<Entry,String>{task_action(ctx,id,Some((revision,enabled)))}
#[cfg(test)]mod tests{use super::*;#[test]fn task_identity_rejects_wildcards_and_protected_paths(){assert_eq!(task_identity(r"\Personal\My App").unwrap(),(r"\Personal\","My App"));for id in [r"\Microsoft\Windows\Task",r"\Personal\*",r"\..\Task",r"\Personal\","Task"]{assert!(task_identity(id).is_err());}}}
pub fn packaged(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-packaged-startup",r#"
$packages=@(Get-AppxPackage | Select-Object -First 513)
if($packages.Count -gt 512){@{partial=$true}}
$count=0
foreach($package in @($packages | Select-Object -First 512)){
  try{
    $manifest=Get-AppxPackageManifest -Package $package.PackageFullName
    foreach($extension in $manifest.SelectNodes("//*[local-name()='Extension' and @Category='windows.startupTask']")){
      $owner=$extension.ParentNode
      while($owner -and $owner.LocalName -notin @('Application','Package')){$owner=$owner.ParentNode}
      if(!$owner){@{partial=$true};continue}
      $appId=if($owner.LocalName -eq 'Application'){$owner.GetAttribute('Id')}else{'package'}
      foreach($task in $extension.SelectNodes("./*[local-name()='StartupTask']")){
        if($count -ge 4096){@{partial=$true};return}
        $taskId=$task.GetAttribute('TaskId')
        if(!$appId -or !$taskId -or !$package.PackageFamilyName){@{partial=$true};continue}
        $count++
        @{id='user/'+$package.PackageFamilyName+'/'+$appId+'/'+$taskId;name=$package.Name+' / '+$taskId;scope='user';kind='application';trigger='login';configured='unknown';runtime='unknown';target=$package.PackageFamilyName+'/'+$appId}
      }
    }
  }catch{@{partial=$true}}
}
"#)}
#[cfg(test)]mod packaged_tests{
 use super::*;
 #[test]fn declaration_does_not_imply_approval(){
 let (rows,complete)=parse_rows("windows-packaged-startup",r#"[{"id":"user/pkg/app/task","name":"Task","scope":"user","kind":"application","trigger":"login","configured":"enabled","runtime":"running","target":"pkg/app"},{"partial":true}]"#).unwrap();
 assert!(!complete);assert_eq!(rows.len(),1);assert_eq!(rows[0].configured,"unknown");assert_eq!(rows[0].runtime,"unknown");assert!(!rows[0].can_toggle);assert!(!rows[0].can_review);
 }
}
