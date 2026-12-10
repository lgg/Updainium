//! Windows launcher-specific registrations. Neither registry association nor
//! a GOG distribution file establishes Galaxy/account ownership.
use super::{Context,InstalledRow,MAX_ROWS,text};
use std::path::{Path,PathBuf};
const REGISTRY_LIMIT:usize=1024;
mod rockstar;
mod galaxy;
pub(super) fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
    let exe=system.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script=r#"
$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false)
$rows=New-Object 'System.Collections.Generic.List[object]';$partial=$false;$visited=0
$views=@('Registry32');if([Environment]::Is64BitOperatingSystem){$views+=@('Registry64')}
$spec=@(@{source='ubisoft';key='SOFTWARE\ubisoft\Launcher\Installs';value='InstallDir'},@{source='gog-distribution';key='SOFTWARE\GOG.com\Games';value='path'})
foreach($view in $views){
 $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]$view)
 try{
  foreach($s in $spec){
   try{
    $root=$base.OpenSubKey($s.key);if(!$root){continue}
    try{
     foreach($id in $root.GetSubKeyNames()){
      $visited++;if($rows.Count -ge 1024 -or $visited -gt 4096){$partial=$true;break}
      if($id -notmatch '^[1-9][0-9]{0,19}$'){continue}
      try{
       $k=$root.OpenSubKey($id);if(!$k){$partial=$true;continue}
       try{
        $location=$k.GetValue($s.value,$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
        if(!($location -is [string]) -or !$location.Trim()){$partial=$true;continue}
        $rows.Add(@{id=$id;source=$s.source;location=$location;view=$view})
       }finally{$k.Dispose()}
      }catch{$partial=$true}
     }
    }finally{$root.Dispose()}
   }catch{$partial=$true}
  }
 }finally{$base.Dispose()}
}
ConvertTo-Json -InputObject @{rows=@($rows.ToArray());partial=$partial} -Depth 4 -Compress
"#;
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",script])?;
    let (mut rows,mut complete)=parse(&raw,ctx)?;
    match galaxy::registered_products(ctx){
        Ok(Some(ids))=>galaxy::annotate(&mut rows,&ids),
        Ok(None)=>{},
        Err(_)=>complete=false,
    }
    match rockstar::scan(ctx){Ok((extra,ok))=>{rows.extend(extra);complete&=ok;},Err(_)=>complete=false}
    if rows.len()>REGISTRY_LIMIT{rows.truncate(REGISTRY_LIMIT);complete=false;}
    Ok((rows,complete))
}
fn parse(raw:&str,ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let data:serde_json::Value=serde_json::from_str(raw).map_err(|_|"Invalid launcher registry inventory.")?;
    let rows=data["rows"].as_array().ok_or("Invalid launcher registry inventory.")?;
    let limit=REGISTRY_LIMIT.min(MAX_ROWS);
    let mut complete=data["partial"].as_bool()==Some(false)&&rows.len()<=limit;
    let mut output=Vec::new();
    let mut seen=std::collections::BTreeSet::new();
    let mut remaining=8*1024*1024;
    for row in rows.iter().take(limit){
        if ctx.check().is_err(){complete=false;break;}
        let field=|key:&str|row.get(key).and_then(serde_json::Value::as_str).filter(|s|text(s));
        let (Some(id),Some(source),Some(location))=(field("id"),field("source"),field("location"))else{complete=false;continue;};
        if !matches!(source,"ubisoft"|"gog-distribution")||!crate::store_inventory::valid_product_id(id){complete=false;continue;}
        let path=PathBuf::from(location.replace('/',"\\"));
        let result=inspect_path(source,id,&path,&mut remaining,ctx);
        match result{
            Ok((name,version,path))=>{
                let key=(source.to_owned(),id.to_owned(),path.to_ascii_lowercase());
                if !seen.insert(key){continue;}
                output.push(InstalledRow{id:id.into(),name,scope:"machine".into(),source:source.into(),version,path:Some(path.clone()),can_link:false,
                    reason:Some("Read-only launcher registration; update authority is not established.".into()),estimated_bytes:None,install_location:Some(path),evidence:Some("launcher-registration".into())});
            },
            Err(_)=>complete=false,
        }
    }
    Ok((output,complete))
}
fn inspect_path(source:&str,id:&str,path:&Path,remaining:&mut u64,ctx:&Context<'_>)->Result<(String,Option<String>,String),String>{
    ctx.check()?;
    crate::store_inventory::validate_local_directory(path)?;
    let canonical=std::fs::canonicalize(path).map_err(|_|"Launcher installation unavailable.")?;
    let raw=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).filter(|v|v.as_bytes().get(1)==Some(&b':')).ok_or("Invalid local launcher path.")?;
    if source=="gog-distribution"{
        let (name,version)=crate::store_inventory::inspect_gog_product(path,id,remaining)?;
        return Ok((name,version,raw.into()));
    }
    // A native Ubisoft product registration supplies the ID and directory.
    // Require a present payload file in the exact directory or its bin folder;
    // this remains association evidence, not proof of completed installation.
    let mut found=false;let mut visited=0usize;
    for folder in [path.to_path_buf(),path.join("bin")]{
        if crate::store_inventory::validate_local_directory(&folder).is_err(){continue;}
        for entry in std::fs::read_dir(&folder).map_err(|_|"Launcher directory unavailable.")?{
            ctx.check()?;visited+=1;if visited>256{return Err("Launcher payload preview limit.".into());}
            let entry=entry.map_err(|_|"Launcher payload unavailable.")?;
            let file=entry.path();
            if file.extension().is_some_and(|v|v.eq_ignore_ascii_case("exe"))&&crate::check_regular_file(&file).is_ok(){found=true;break;}
        }
        if found{break;}
    }
    if !found{return Err("Registered launcher payload is not confirmed.".into());}
    let name=path.file_name().and_then(|v|v.to_str()).filter(|v|text(v)).ok_or("Missing launcher folder name.")?;
    Ok((name.into(),None,raw.into()))
}
