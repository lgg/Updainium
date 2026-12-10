//! Read-only Rockstar uninstall registration association. Never run uninstall commands.
use super::{Context,InstalledRow,text,REGISTRY_LIMIT};
use std::path::{Path,PathBuf};
const PRODUCTS:&[(&str,&str,&str)]=&[
    ("gta5","Grand Theft Auto V","PlayGTAV.exe"),
    ("gta5_gen9","Grand Theft Auto V Enhanced","GTA5_Enhanced_BE.exe"),
    ("rdr","Red Dead Redemption","RDR.exe"),
    ("rdr2","Red Dead Redemption 2","RDR2.exe"),
    ("lanoire","L.A. Noire","LANoire.exe"),
    ("lanoirevr","L.A. Noire: The VR Case Files","LANoireVR.exe"),
    ("mp3","Max Payne 3","MaxPayne3.exe"),
    ("gtasa","Grand Theft Auto: San Andreas","gta_sa.exe"),
    ("gta3","Grand Theft Auto III","gta3.exe"),
    ("gtavc","Grand Theft Auto: Vice City","gta-vc.exe"),
    ("bully","Bully: Scholarship Edition","Bully.exe"),
    ("gta4","Grand Theft Auto IV","GTAIV.exe"),
    ("gta3unreal","Grand Theft Auto III: The Definitive Edition","Gameface/Binaries/Win64/LibertyCity.exe"),
    ("gtavcunreal","Grand Theft Auto: Vice City – The Definitive Edition","Gameface/Binaries/Win64/ViceCity.exe"),
    ("gtasaunreal","Grand Theft Auto: San Andreas – The Definitive Edition","Gameface/Binaries/Win64/SanAndreas.exe"),
];
fn product(id:&str)->Option<(&'static str,&'static str)>{
    PRODUCTS.iter().find(|row|row.0==id).map(|row|(row.1,row.2))
}
pub(super) fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
    let exe=system.join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let script=r#"
$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false)
$rows=New-Object 'System.Collections.Generic.List[object]';$partial=$false;$visited=0
$views=@('Registry32');if([Environment]::Is64BitOperatingSystem){$views+=@('Registry64')}
foreach($view in $views){
 $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]::LocalMachine,[Microsoft.Win32.RegistryView]$view)
 try{
  $root=$base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall');if(!$root){continue}
  try{
   foreach($key in $root.GetSubKeyNames()){
    $visited++;if($rows.Count -ge 1024 -or $visited -gt 16384){$partial=$true;break}
    try{
     $k=$root.OpenSubKey($key);if(!$k){$partial=$true;continue}
     try{
      $command=$k.GetValue('UninstallString',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      if(!($command -is [string]) -or $command.Length -gt 4096){continue}
      if($command -notmatch '^(?:"[A-Za-z]:\\[^"]*\\(?:Launcher|uninstall)\.exe"|[A-Za-z]:\\[^\s"]*\\(?:Launcher|uninstall)\.exe)\s+-{1,2}uninstall=([a-z0-9_]{1,32})\s*$'){continue}
      $id=$Matches[1].ToLowerInvariant()
      $location=$k.GetValue('InstallLocation',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      $publisher=$k.GetValue('Publisher',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
      if(!($publisher -is [string]) -or $publisher -notmatch '^Rockstar Games(?:,? Inc\.?)?$'){continue}
      if(!($location -is [string]) -or !$location.Trim()){$partial=$true;continue}
      $rows.Add(@{id=$id;location=$location;publisher=$publisher})
     }finally{$k.Dispose()}
    }catch{$partial=$true}
   }
  }finally{$root.Dispose()}
 }finally{$base.Dispose()}
}
ConvertTo-Json -InputObject @{rows=@($rows.ToArray());partial=$partial} -Depth 4 -Compress
"#;
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",script])?;
    parse(&raw,ctx)
}
fn parse(raw:&str,ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let data:serde_json::Value=serde_json::from_str(raw).map_err(|_|"Invalid Rockstar registration inventory.")?;
    let rows=data["rows"].as_array().ok_or("Invalid Rockstar registration rows.")?;
    let mut complete=data["partial"].as_bool()==Some(false)&&rows.len()<=REGISTRY_LIMIT;
    let mut output=Vec::new();let mut seen=std::collections::BTreeSet::new();
    for row in rows.iter().take(REGISTRY_LIMIT){
        if ctx.check().is_err(){complete=false;break;}
        let result=(||->Result<InstalledRow,String>{
            let id=row["id"].as_str().ok_or("Missing Rockstar identity.")?;
            let (name,payload)=product(id).ok_or("Unsupported Rockstar product.")?;
            let publisher=row["publisher"].as_str().ok_or("Missing Rockstar publisher.")?;
            if !matches!(publisher.to_ascii_lowercase().as_str(),"rockstar games"|"rockstar games inc"|"rockstar games inc."|"rockstar games, inc"|"rockstar games, inc."){
                return Err("Rockstar publisher not confirmed.".into());
            }
            let location=row["location"].as_str().filter(|v|text(v)).ok_or("Missing Rockstar location.")?;
            let location=location.strip_prefix('"').and_then(|v|v.strip_suffix('"')).unwrap_or(location).replace('/',"\\");
            let path=Path::new(&location);
            crate::store_inventory::validate_local_directory(path)?;
            crate::store_inventory::check_payload_file(path,payload)?;
            let canonical=std::fs::canonicalize(path).map_err(|_|"Rockstar installation unavailable.")?;
            let path=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).filter(|v|v.as_bytes().get(1)==Some(&b':')).ok_or("Invalid local Rockstar path.")?.to_owned();
            Ok(InstalledRow{id:id.into(),name:name.into(),scope:"machine".into(),source:"rockstar".into(),version:None,path:Some(path.clone()),can_link:false,
                reason:Some("Read-only Rockstar registration association; update authority is unknown.".into()),estimated_bytes:None,install_location:Some(path),evidence:Some("launcher-registration".into())})
        })();
        match result{Ok(row)=>{if seen.insert((row.id.clone(),row.path.clone())){output.push(row);}},Err(_)=>complete=false}
    }
    Ok((output,complete))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn known_products_exclude_launcher_and_unknown_titles(){
        assert_eq!(product("rdr2"),Some(("Red Dead Redemption 2","RDR2.exe")));
        assert!(product("launcher").is_none());assert!(product("RDR2").is_none());assert!(product("../gta5").is_none());
    }
}
