//! Optional native inventory. No broad disk scan and no repository guessing.
use serde::Serialize;
use std::{path::{Path,PathBuf},sync::{Mutex,OnceLock,Arc,atomic::{AtomicBool,Ordering}},time::{Instant,Duration},collections::BTreeMap};
const MAX_ROWS:usize=4096;
#[cfg(target_os="linux")]
mod desktop;
#[cfg(windows)]
mod msix;
#[cfg(windows)]
mod launcher_registry;
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct InstalledRow{id:String,name:String,scope:String,source:String,version:Option<String>,path:Option<String>,can_link:bool,reason:Option<String>,estimated_bytes:Option<u64>,install_location:Option<String>,#[serde(skip_serializing_if="Option::is_none")] evidence:Option<String>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Inventory{rows:Vec<InstalledRow>,complete:bool,cancelled:bool,error:Option<String>}
static ACTIVE:OnceLock<Mutex<Option<(String,Arc<AtomicBool>)>>>=OnceLock::new();
fn active()->&'static Mutex<Option<(String,Arc<AtomicBool>)>>{ACTIVE.get_or_init(||Mutex::new(None))}
struct Lease{flag:Arc<AtomicBool>}
impl Lease{
    fn acquire(id:String)->Result<Self,String>{
        if id.is_empty()||id.len()>100||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid installed inventory request.".into());}
        let mut a=active().lock().map_err(|_|"Inventory registry unavailable.")?;
        if a.is_some(){return Err("Another installed inventory is active.".into());}
        let flag=Arc::new(AtomicBool::new(false));*a=Some((id,flag.clone()));Ok(Self{flag})
    }
}
impl Drop for Lease{fn drop(&mut self){if let Ok(mut a)=active().lock(){*a=None;}}}
struct Context<'a>{cancel:&'a AtomicBool,deadline:Instant}
impl Context<'_>{
    fn check(&self)->Result<(),String>{if self.cancel.load(Ordering::Acquire){Err("Installed inventory cancelled.".into())}else if Instant::now()>=self.deadline{Err("Installed inventory timed out.".into())}else{Ok(())}}
    fn command(&self,executable:&Path,args:&[&str])->Result<String,String>{
        self.check()?;
        crate::package_managers::query::run(executable,&args.iter().map(|s|s.to_string()).collect::<Vec<_>>(),self.deadline,false,Some(self.cancel))
    }
}
fn text(s:&str)->bool{!s.is_empty()&&s.len()<=1024&&!s.chars().any(char::is_control)}
fn mark_ambiguity(rows:&mut [InstalledRow],complete:bool){
    let mut ids=BTreeMap::<String,usize>::new();
    let mut paths=BTreeMap::<String,usize>::new();
    let direct=|row:&InstalledRow|!matches!(row.source.as_str(),"msix"|"ubisoft"|"gog-distribution"|"rockstar"|"desktop-entry"|"system-bundle");
    let path_key=|path:&str|if cfg!(windows){path.replace('/',"\\").to_lowercase()}else{path.to_owned()};
    for row in rows.iter().filter(|row|direct(row)){
        *ids.entry(row.id.to_lowercase()).or_default()+=1;
        if let Some(path)=row.path.as_deref(){*paths.entry(path_key(path)).or_default()+=1;}
    }
    for row in rows{
        if !direct(row)||!row.can_link{continue;}
        let ambiguous_path=row.path.as_deref().is_some_and(|path|paths.get(&path_key(path))!=Some(&1));
        if !complete||ids.get(&row.id.to_lowercase())!=Some(&1)||ambiguous_path||crate::validate_identifier(&row.id).is_err()||row.version.is_none()||row.path.is_none(){
            row.can_link=false;row.reason=Some(if !complete{"Inventory incomplete; exact binding is unavailable."}else if ids.get(&row.id.to_lowercase())!=Some(&1){"Native identifier is ambiguous across scopes or views."}else if ambiguous_path{"Native executable or bundle is shared by multiple registered identities."}else{"Exact version or executable evidence is unavailable."}.into());
        }
    }
}
fn unique_named_row<'a>(rows:&'a [InstalledRow],name:&str)->Option<&'a InstalledRow>{
    let normalized=crate::normalized_app_name(name);
    if normalized.is_empty(){return None;}
    let mut candidates=rows.iter().filter(|row|crate::normalized_app_name(&row.name)==normalized);
    let row=candidates.next()?;
    if candidates.next().is_some()||!row.can_link{return None;}
    Some(row)
}
#[cfg(any(windows,target_os="macos"))]
pub(crate) fn suggest_by_name(name:&str)->Result<Option<String>,String>{
    let lease=Lease::acquire("name-identification".into())?;
    let ctx=Context{cancel:&lease.flag,deadline:Instant::now()+Duration::from_secs(30)};
    let (mut rows,complete)=scan(&ctx)?;
    if !complete{return Err("Native inventory incomplete; select the exact installation instead.".into());}
    mark_ambiguity(&mut rows,complete);
    let Some(row)=unique_named_row(&rows,name)else{return Ok(None);};
    #[cfg(windows)]
    let observed=crate::direct_windows::version(&row.id,Some(&row.scope))?;
    #[cfg(target_os="macos")]
    let observed=crate::direct_macos::version(&row.id)?;
    ctx.check()?;
    if observed.as_ref()!=row.version.as_ref(){return Err("Native installation changed during identification.".into());}
    Ok(Some(row.id.clone()))
}
fn icon_path(raw:&str)->Option<String>{
    let raw=raw.trim();let value=if let Some(rest)=raw.strip_prefix('"'){
        let (path,tail)=rest.split_once('"')?;
        if !tail.trim().is_empty()&&!tail.trim().strip_prefix(',').is_some_and(|s|s.trim().parse::<i32>().is_ok()){return None;}path
    }else if let Some((path,index))=raw.rsplit_once(','){
        if index.trim().parse::<i32>().is_ok(){path.trim_end()}else{raw}
    }else{raw};
    if text(value)&&value.to_ascii_lowercase().ends_with(".exe")&&value.as_bytes().get(1)==Some(&b':')&&value.as_bytes().get(2)==Some(&b'\\')&&!value.contains('"'){Some(value.into())}else{None}
}
#[cfg(windows)]
fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
    let exe=system.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script=r#"
$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false)
$rows=New-Object 'System.Collections.Generic.List[object]';$partial=$false;$visited=0
$spec=@(@{hive='CurrentUser';view='Default';scope='user'},@{hive='LocalMachine';view='Registry32';scope='machine'})
if([Environment]::Is64BitOperatingSystem){$spec+=@{hive='LocalMachine';view='Registry64';scope='machine'}}
foreach($s in $spec){
  $base=[Microsoft.Win32.RegistryKey]::OpenBaseKey([Microsoft.Win32.RegistryHive]($s.hive),[Microsoft.Win32.RegistryView]($s.view))
  try{
    $root=$base.OpenSubKey('SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall')
    if(!$root){continue}
    try{
      foreach($id in $root.GetSubKeyNames()){
        $visited++;if($rows.Count -ge 4096 -or $visited -gt 16384){$partial=$true;break}
        try{
          $k=$root.OpenSubKey($id);if(!$k){$partial=$true;continue}
          try{
            $name=$k.GetValue('DisplayName',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if(!($name -is [string]) -or !$name.Trim() -or $k.GetValue('SystemComponent',0) -eq 1){continue}
            $version=$k.GetValue('DisplayVersion',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            $icon=$k.GetValue('DisplayIcon',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if(!($version -is [string])){$version=$null};if(!($icon -is [string])){$icon=$null}
            $size=$k.GetValue('EstimatedSize',$null)
            $location=$k.GetValue('InstallLocation',$null,[Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames)
            if(!($size -is [int]) -or $size -le 0){$size=$null}
            if(!($location -is [string])){$location=$null}
            $rows.Add(@{id=$id;name=$name;scope=($s.scope);source=($s.view);version=$version;icon=$icon;sizeKiB=$size;location=$location})
          }finally{$k.Dispose()}
        }catch{$partial=$true}
      }
    }finally{$root.Dispose()}
  }finally{$base.Dispose()}
}
ConvertTo-Json -InputObject @{rows=@($rows.ToArray());partial=$partial} -Depth 4 -Compress
"#;
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",script])?;
    let data:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid installed registry inventory.")?;
    let rows=data["rows"].as_array().ok_or("Invalid installed registry inventory.")?;
    let mut output=Vec::new();let mut complete=data["partial"].as_bool()==Some(false)&&rows.len()<=MAX_ROWS;
    for row in rows.iter().take(MAX_ROWS){
        ctx.check()?;
        let field=|key:&str|row.get(key).and_then(serde_json::Value::as_str).filter(|s|text(s));
        let (Some(id),Some(name),Some(scope),Some(source))=(field("id"),field("name"),field("scope"),field("source"))else{complete=false;continue;};
        let version=field("version").filter(|v|v.len()<=256).map(str::to_owned);
        let path=field("icon").and_then(icon_path);
        let estimated_bytes=row["sizeKiB"].as_u64().filter(|v|*v>0&&*v<=i32::MAX as u64).and_then(|v|v.checked_mul(1024));
        let install_location=field("location").map(str::to_owned);
        output.push(InstalledRow{id:id.into(),name:name.into(),scope:scope.into(),source:source.into(),version,path,can_link:true,reason:None,estimated_bytes,install_location,evidence:None});
    }Ok((output,complete))
}
#[cfg(target_os="macos")]
pub(crate) fn bundle_evidence(path:&Path)->Result<(String,String,Option<String>),String>{
    use std::fs;
    if path.extension().and_then(|v|v.to_str())!=Some("app"){return Err("Select an exact application bundle.".into());}
    crate::store_inventory::validate_file_mount(path)?;
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev(){let m=fs::symlink_metadata(ancestor).map_err(|e|e.to_string())?;if !m.is_dir()||m.file_type().is_symlink(){return Err("Linked bundle paths are not eligible.".into());}}
    let contents=path.join("Contents");
    crate::store_inventory::validate_file_mount(&contents)?;
    let m=fs::symlink_metadata(&contents).map_err(|e|e.to_string())?;
    if !m.is_dir()||m.file_type().is_symlink(){return Err("Invalid bundle Contents directory.".into());}
    let info=contents.join("Info.plist");
    crate::store_inventory::validate_file_mount(&info)?;
    let file=crate::open_regular_file(&info)?;
    if file.metadata().map_err(|e|e.to_string())?.len()>128*1024{return Err("Bundle metadata exceeds its size limit.".into());}
    use std::io::Read;
    let mut bytes=Vec::new();file.take(128*1024+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len()>128*1024{return Err("Bundle metadata exceeds its size limit.".into());}
    let data=plist::Value::from_reader(std::io::Cursor::new(bytes)).map_err(|_|"Invalid bundle metadata.")?;
    let fields=data.as_dictionary().ok_or("Invalid bundle metadata.")?;
    let field=|key:&str|fields.get(key).and_then(plist::Value::as_string).filter(|s|text(s));
    let id=field("CFBundleIdentifier").ok_or("Bundle identity unavailable.")?;
    crate::validate_identifier(id)?;
    let name=field("CFBundleDisplayName").or_else(||field("CFBundleName")).or_else(||path.file_stem().and_then(|v|v.to_str())).unwrap_or(id);
    let version=field("CFBundleShortVersionString").or_else(||field("CFBundleVersion")).filter(|v|v.len()<=256).map(str::to_owned);
    Ok((id.into(),name.into(),version))
}
#[cfg(target_os="macos")]
fn mac_receipt_evidence(path:&Path)->Option<String>{
    // Receipt presence is association only. Never read or decode account/receipt contents.
    let directory=path.join("Contents").join("_MASReceipt");
    crate::store_inventory::validate_file_mount(&directory).ok()?;
    if !std::fs::symlink_metadata(&directory).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()){return None;}
    let receipt=directory.join("receipt");
    crate::store_inventory::validate_file_mount(&receipt).ok()?;
    let metadata=std::fs::symlink_metadata(&receipt).ok()?;
    if metadata.is_file()&&!metadata.file_type().is_symlink()&&metadata.len()>0&&metadata.len()<=1024*1024{Some("mac-app-store-receipt".into())}else{None}
}
#[cfg(target_os="macos")]
fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let mut roots=vec![(PathBuf::from("/Applications"),"system")];
    if let Some(home)=std::env::var_os("HOME"){roots.push((PathBuf::from(home).join("Applications"),"user"));}
    let mut rows=Vec::new();let mut complete=true;let mut visited=0usize;
    for (root,scope) in roots{
        if ctx.check().is_err(){return Ok((rows,false));}
        if crate::store_inventory::validate_file_mount(&root).is_err(){complete=false;continue;}
        let dir=match std::fs::read_dir(&root){Ok(v)=>v,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>{complete=false;continue;}};
        for item in dir{
            if ctx.check().is_err(){return Ok((rows,false));}
            visited+=1;if visited>MAX_ROWS{return Ok((rows,false));}
            let Ok(item)=item else{complete=false;continue;};let path=item.path();
            if path.extension().and_then(|v|v.to_str())!=Some("app"){continue;}
            if !std::fs::symlink_metadata(&path).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()){complete=false;continue;}
            let Ok((id,name,version))=bundle_evidence(&path)else{complete=false;continue;};
            rows.push(InstalledRow{id,name,scope:scope.into(),source:"bundle".into(),version,path:path.to_str().map(str::to_owned),can_link:true,reason:None,estimated_bytes:None,install_location:path.to_str().map(str::to_owned),evidence:mac_receipt_evidence(&path)});
        }
    }Ok((rows,complete))
}
#[cfg(not(any(windows,target_os="macos")))]
fn scan(_: &Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{Err("Use the existing native package manager inventory on Linux.".into())}
#[cfg(windows)]
pub(crate) fn resolve_windows_path(path:&Path)->Result<(String,String),String>{
    let lease=Lease::acquire("installation-link".into())?;
    let ctx=Context{cancel:&lease.flag,deadline:Instant::now()+Duration::from_secs(30)};
    let (mut rows,complete)=scan(&ctx)?;
    mark_ambiguity(&mut rows,complete);
    let normalized=|p:&Path|->Result<String,String>{
        let canonical=std::fs::canonicalize(p).map_err(|e|e.to_string())?;
        let raw=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).ok_or("Canonical local Windows path unavailable.")?;
        Ok(raw.to_lowercase())
    };
    crate::check_regular_file(path)?;
    crate::storage::fixed_drive(path)?;
    let selected=normalized(path)?;
    let raw=path.to_str().ok_or("Invalid selected executable path.")?.replace('/',"\\").to_lowercase();
    if raw!=selected{return Err("Select the canonical native executable path, not an alias.".into());}
    let mut matches=rows.into_iter().filter(|row|row.path.as_deref().is_some_and(|p|p.replace('/',"\\").to_lowercase()==selected));
    let row=matches.next().ok_or("The selected file has no exact native registry executable identity.")?;
    if matches.next().is_some()||!row.can_link{return Err("Native executable or identifier is ambiguous or inventory is incomplete.".into());}
    let version=row.version.ok_or("Native version unavailable.")?;
    ctx.check()?;
    if crate::direct_windows::version(&row.id,Some(&row.scope))?.as_ref()!=Some(&version){return Err("Native installation changed during review.".into());}
    ctx.check()?;
    if normalized(path)?!=selected{return Err("Native executable changed during review.".into());}
    crate::check_regular_file(path)?;
    Ok((row.id,version))
}
#[cfg(target_os="macos")]
pub(crate) fn resolve_macos_path(path:&Path)->Result<(String,Option<String>,bool),String>{
    let bundle=path.ancestors().find(|p|p.extension().and_then(|v|v.to_str())==Some("app")).ok_or("Select an application bundle.")?;
    let (id,_,version)=bundle_evidence(bundle)?;
    let paths=crate::direct_macos::find_bundles(&id)?;
    let unique=paths.len()==1&&std::fs::canonicalize(bundle).ok().as_ref()==paths.first();
    Ok((id,version,unique))
}
#[cfg(windows)]
pub(crate) fn exact_signature_target(id:&str)->Result<(PathBuf,String),String>{
    crate::validate_identifier(id)?;
    let lease=Lease::acquire("installed-signature".into())?;
    let ctx=Context{cancel:&lease.flag,deadline:Instant::now()+Duration::from_secs(30)};
    let (mut rows,complete)=scan(&ctx)?;
    mark_ambiguity(&mut rows,complete);
    let mut matched=rows.into_iter().filter(|row|row.id.eq_ignore_ascii_case(id));
    let row=matched.next().ok_or("No exact native executable evidence.")?;
    if matched.next().is_some()||!row.can_link{return Err("Native executable or identifier is ambiguous or incomplete.".into());}
    let path=PathBuf::from(row.path.ok_or("Native executable is unavailable.")?);
    crate::storage::fixed_drive(&path)?;
    crate::check_regular_file(&path)?;
    crate::portable::checked_folder(path.parent().ok_or("Native executable has no directory.")?.to_str().ok_or("Invalid native path.")?)?;
    let version=row.version.ok_or("Native version unavailable.")?;
    if crate::direct_windows::version(&row.id,Some(&row.scope))?.as_ref()!=Some(&version){return Err("Native installation changed during review.".into());}
    Ok((path,version))
}
#[cfg(target_os="macos")]
pub(crate) fn exact_signature_target(id:&str)->Result<(PathBuf,String),String>{
    crate::validate_identifier(id)?;
    let paths=crate::direct_macos::find_bundles(id)?;
    if paths.len()!=1{return Err("Native application bundle is missing or ambiguous.".into());}
    let path=paths.into_iter().next().ok_or("Missing application bundle.")?;
    let (observed,_,version)=bundle_evidence(&path)?;
    if observed!=id{return Err("Native application identifier changed.".into());}
    Ok((path,version.ok_or("Native version unavailable.")?))
}
#[derive(Clone)]
pub(crate) struct SizeEvidence{pub id:String,pub bytes:Option<u64>,pub location:Option<String>}
pub(crate) fn size_inventory(cancel:&AtomicBool,deadline:Instant)->Result<Vec<SizeEvidence>,String>{
    let _lease=Lease::acquire("storage-size".into())?;
    let ctx=Context{cancel,deadline};
    let (rows,complete)=scan(&ctx)?;
    if !complete||cancel.load(Ordering::Acquire){return Err("Native size inventory incomplete.".into());}
    Ok(rows.into_iter().map(|row|SizeEvidence{id:row.id,bytes:row.estimated_bytes,location:row.install_location}).collect())
}
fn workspace_scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    #[cfg(target_os="linux")]
    {return desktop::scan(ctx);}
    #[cfg(windows)]
    {
        let (mut rows,mut complete)=scan(ctx)?;
        match msix::scan(ctx){Ok((extra,ok))=>{complete&=ok;rows.extend(extra);},Err(_)=>complete=false}
        match launcher_registry::scan(ctx){Ok((extra,ok))=>{complete&=ok;rows.extend(extra);},Err(_)=>complete=false}
        if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);complete=false;}
        return Ok((rows,complete));
    }
    #[cfg(target_os="macos")]
    {
        let (mut rows,mut complete)=scan(ctx)?;
        let root=Path::new("/System/Applications");
        match std::fs::read_dir(root){
            Ok(entries)=>for (index,item) in entries.enumerate(){
                if ctx.check().is_err()||rows.len()>=MAX_ROWS||index>=MAX_ROWS{complete=false;break;}
                let Ok(item)=item else{complete=false;continue;};let path=item.path();
                if path.extension().and_then(|v|v.to_str())!=Some("app"){continue;}
                let Ok((id,name,version))=bundle_evidence(&path)else{complete=false;continue;};
                let Some(raw)=path.to_str()else{complete=false;continue;};
                rows.push(InstalledRow{id,name,scope:"system".into(),source:"system-bundle".into(),version,path:Some(raw.into()),can_link:false,reason:Some("System application observation only.".into()),estimated_bytes:None,install_location:None,evidence:None});
            },
            Err(_)=>complete=false,
        }
        return Ok((rows,complete));
    }
    #[cfg(not(any(windows,target_os="macos",target_os="linux")))]
    scan(ctx)
}
#[tauri::command]
pub async fn installed_inventory(request_id:String,workspace:Option<bool>)->Result<Inventory,String>{
    let lease=Lease::acquire(request_id)?;
    let flag=lease.flag.clone();
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let ctx=Context{cancel:&lease.flag,deadline:Instant::now()+Duration::from_secs(30)};
        let (mut rows,complete,error)=match if workspace==Some(true){workspace_scan(&ctx)}else{scan(&ctx)}{Ok((rows,complete))=>(rows,complete,None),Err(e)=>(vec![],false,Some(e))};
        let cancelled=lease.flag.load(Ordering::Acquire);
        let complete=complete&&ctx.check().is_ok();
        mark_ambiguity(&mut rows,complete&&!cancelled);
        rows.sort_by(|a,b|a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)).then(a.scope.cmp(&b.scope)));
        Inventory{rows,complete:complete&&!cancelled,cancelled,error}
    });
    match tokio::time::timeout(Duration::from_secs(32),worker).await{
        Ok(result)=>result.map_err(|_|"Installed inventory worker failed.".into()),
        Err(_)=>{
            flag.store(true,Ordering::Release);
            Err("Installed inventory timed out; the previous worker must finish before retrying.".into())
        }
    }
}
#[tauri::command]
pub fn cancel_installed_inventory(request_id:String)->Result<bool,String>{
    let a=active().lock().map_err(|_|"Inventory registry unavailable.")?;
    if let Some((id,flag))=&*a{if id==&request_id{flag.store(true,Ordering::Release);return Ok(true);}}Ok(false)
}
#[cfg(test)]mod tests{use super::*;
#[test]fn parses_only_exact_executable_icons(){assert_eq!(icon_path(r#""C:\App Files\App.exe",0"#).as_deref(),Some(r"C:\App Files\App.exe"));assert_eq!(icon_path(r"C:\App.exe,-1").as_deref(),Some(r"C:\App.exe"));assert!(icon_path(r"%ProgramFiles%\App.exe").is_none());assert!(icon_path(r#""C:\App.exe" --run"#).is_none());}
#[test]fn name_hints_never_collapse_duplicate_rows_or_ignore_an_ineligible_match(){
    let row=InstalledRow{id:"Example.App".into(),name:"Example App".into(),scope:"user".into(),source:"view".into(),version:Some("1".into()),path:Some("path".into()),can_link:true,reason:None,estimated_bytes:None,install_location:None,evidence:None};
    assert_eq!(unique_named_row(&[row.clone()],"example-app").map(|v|v.id.clone()),Some("Example.App".into()));
    assert!(unique_named_row(&[row.clone(),row.clone()],"example-app").is_none());
    assert!(unique_named_row(&[row.clone(),InstalledRow{id:"other".into(),can_link:false,..row.clone()}],"example-app").is_none());
    assert!(unique_named_row(&[InstalledRow{can_link:false,..row.clone()}],"example-app").is_none());
}
#[test]fn read_only_namespaces_do_not_override_direct_link_reasons(){
 let direct=InstalledRow{id:"Example.App".into(),name:"Example".into(),scope:"user".into(),source:"view".into(),version:Some("1".into()),path:Some("path".into()),can_link:true,reason:None,estimated_bytes:None,install_location:None,evidence:None};
 let mut rows=vec![direct.clone(),InstalledRow{source:"msix".into(),can_link:false,reason:Some("association only".into()),..direct}];
 mark_ambiguity(&mut rows,true);
 assert!(rows[0].can_link);assert!(!rows[1].can_link);assert_eq!(rows[1].reason.as_deref(),Some("association only"));
}
#[test]fn distinct_native_ids_sharing_one_executable_are_not_linkable(){
 let row=InstalledRow{id:"Example.App".into(),name:"Example".into(),scope:"user".into(),source:"view".into(),version:Some("1".into()),path:Some("path".into()),can_link:true,reason:None,estimated_bytes:None,install_location:None,evidence:None};
 let mut rows=vec![row.clone(),InstalledRow{id:"Other.App".into(),..row.clone()}];
 mark_ambiguity(&mut rows,true);assert!(rows.iter().all(|r|!r.can_link));
 let mut rows=vec![row.clone(),InstalledRow{id:"Other.App".into(),path:Some("other".into()),..row}];
 mark_ambiguity(&mut rows,true);assert!(rows.iter().all(|r|r.can_link));
}
#[test]fn ambiguous_and_partial_rows_are_not_linkable(){let row=InstalledRow{id:"Example.App".into(),name:"Example".into(),scope:"user".into(),source:"view".into(),version:Some("1".into()),path:Some("path".into()),can_link:true,reason:None,estimated_bytes:None,install_location:None,evidence:None};let mut duplicate=vec![row.clone(),InstalledRow{scope:"system".into(),..row.clone()}];mark_ambiguity(&mut duplicate,true);assert!(duplicate.iter().all(|r|!r.can_link));let mut single=vec![row];mark_ambiguity(&mut single,false);assert!(!single[0].can_link);}
}

#[cfg(all(test,target_os="macos"))]
mod native_bundle_tests{
    use super::*;
    #[test]fn exact_bundle_plist_evidence_on_disposable_fixture(){
        let base=std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("updainium-bundle-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir(&base).unwrap();
        struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(base.clone());let bundle=base.join("Fixture.app");std::fs::create_dir_all(bundle.join("Contents")).unwrap();
        let info=bundle.join("Contents/Info.plist");
        let raw=r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>CFBundleIdentifier</key><string>com.updainium.fixture</string><key>CFBundleName</key><string>Fixture</string><key>CFBundleShortVersionString</key><string>1.2.3</string></dict></plist>"#;
        std::fs::write(&info,raw).unwrap();
        assert_eq!(bundle_evidence(&bundle).unwrap(),("com.updainium.fixture".into(),"Fixture".into(),Some("1.2.3".into())));
        std::fs::remove_file(&info).unwrap();assert!(bundle_evidence(&bundle).is_err());
        std::os::unix::fs::symlink(base.join("missing"),&info).unwrap();assert!(bundle_evidence(&bundle).is_err());
    }
}
