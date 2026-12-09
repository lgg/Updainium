use super::*;
use serde_json::Value;
fn ps(ctx:&Context<'_>,adapter:&str,script:&str)->Result<(Vec<Entry>,bool),String>{
    let root=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory unavailable.")?;
    let exe=root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script=format!("$ErrorActionPreference='Stop'; [Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false); $rows=@(& {{ {script} }}); ConvertTo-Json -InputObject $rows -Compress -Depth 4");
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",&script])?;
    let value:Value=serde_json::from_str(&raw).map_err(|_|"Invalid native startup response.")?;
    let rows=value.as_array().ok_or("Invalid startup inventory.")?;
    let mut entries=Vec::new();let mut complete=rows.len()<MAX_ROWS;
    for row in rows.iter().take(MAX_ROWS){
        let field=|key:&str|row.get(key).and_then(Value::as_str).filter(|v|clean(v));
        let (Some(id),Some(name),Some(scope),Some(kind),Some(trigger),Some(configured),Some(runtime))=(field("id"),field("name"),field("scope"),field("kind"),field("trigger"),field("configured"),field("runtime"))else{complete=false;continue;};
        entries.push(readonly(adapter,id,name,scope,kind,trigger,configured,runtime,"Native approval, protection or restoration cannot yet be verified; read-only."));
    }Ok((entries,complete))
}
pub fn folders(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-startup-folder",r#"
foreach($s in @('Startup','CommonStartup')){
  $path=[Environment]::GetFolderPath($s); if(!$path){continue}
  $scope=if($s -eq 'Startup'){'user'}else{'system'}
  foreach($entry in @(Get-ChildItem -LiteralPath $path -File -Force | Select-Object -First 4096)){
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
    $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::$h,[Microsoft.Win32.RegistryView]::$view)
    try{
      foreach($kind in @('Run','RunOnce')){
        $key=$base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\'+$kind)
        if(!$key){continue}
        try{foreach($name in $key.GetValueNames()){
          if(!$name){continue}; $trigger=if($kind -eq 'RunOnce'){'login-once'}else{'login'}
          @{id=$scope+'/'+$view+'/'+$kind+'/'+$name;name=$name;scope=$scope;kind='application';trigger=$trigger;configured='unknown';runtime='unknown'}
        }}finally{$key.Dispose()}
      }
    }finally{$base.Dispose()}
  }
}
"#)}
pub fn tasks(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-tasks",r#"
Get-ScheduledTask | Where-Object { @($_.Triggers | Where-Object {$_.CimClass.CimClassName -in @('MSFT_TaskLogonTrigger','MSFT_TaskBootTrigger')}).Count -gt 0 } | Select-Object -First 4096 | ForEach-Object {
  $triggers=@($_.Triggers | ForEach-Object {$_.CimClass.CimClassName});$trigger=if($triggers -contains 'MSFT_TaskBootTrigger' -and $triggers -contains 'MSFT_TaskLogonTrigger'){'boot/login'}elseif($triggers -contains 'MSFT_TaskBootTrigger'){'boot'}else{'login'}
  $state=if($_.Settings.Enabled){'enabled'}else{'disabled'}
  @{id=$_.TaskPath+$_.TaskName;name=$_.TaskName;scope='system';kind='application';trigger=$trigger;configured=$state;runtime=$_.State.ToString().ToLowerInvariant()}
}
"#)}
pub fn services(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{ps(ctx,"windows-services",r#"
Get-Service | Select-Object -First 4096 | ForEach-Object {
  $state=$_.StartType.ToString().ToLowerInvariant()
  if($state -eq 'automatic'){
    $value=Get-ItemProperty -LiteralPath ('HKLM:\SYSTEM\CurrentControlSet\Services\'+$_.Name) -Name DelayedAutoStart -ErrorAction SilentlyContinue
    if($value.DelayedAutoStart -eq 1){$state='automatic-delayed'}
  }
  @{id=$_.Name;name=$_.DisplayName;scope='system';kind='service';trigger='native';configured=$state;runtime=$_.Status.ToString().ToLowerInvariant()}
}
"#)}
