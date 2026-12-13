//! User-owned shortcuts to stable catalog IDs. Never rewrite unrecognized files.
use serde::{Deserialize,Serialize};
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::{fs,io::{Read,Write},path::{Path,PathBuf,Component},sync::Mutex,time::{SystemTime,UNIX_EPOCH}};
use tauri::Manager;
const LIMIT:u64=128*1024;
static LOCK:Mutex<()>=Mutex::new(());
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ShortcutLocation{id:String,label:String}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ShortcutStatus{path:String,state:String,revision:Option<String>,reason:Option<String>,can_create:bool,can_refresh:bool,can_remove:bool,creation_blocked_reason:Option<String>}
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct Record{schema:u32,id:String,location:String,path:String,source_url:String,digest:String,pending:Option<String>,#[serde(default,skip_serializing_if="Option::is_none")]startup_directory:Option<String>,#[serde(default)]startup_revoked:bool,#[serde(default,skip_serializing_if="Option::is_none")]startup_data_revision:Option<String>}
fn hash(s:&str)->String{format!("{:x}",Sha256::digest(s.as_bytes()))}
fn nonce()->Result<u128,String>{SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_nanos()).map_err(|_|"Clock unavailable.".into())}
fn exists(path:&Path)->Result<bool,String>{match fs::symlink_metadata(path){Ok(_)=>Ok(true),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),Err(e)=>Err(e.to_string())}}
fn safe_dir(path:&Path)->Result<(),String>{
    if !path.is_absolute()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Invalid shortcut folder.".into());}
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev(){let m=fs::symlink_metadata(ancestor).map_err(|e|e.to_string())?;if !m.is_dir()||m.file_type().is_symlink(){return Err("Unsafe shortcut folder.".into());}
        #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return Err("Linked shortcut folder is not supported.".into());}}
    }Ok(())
}
fn read(path:&Path)->Result<Vec<u8>,String>{
    let mut raw=vec![];crate::open_regular_file(path)?.take(LIMIT+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;
    if raw.len() as u64>LIMIT{return Err("Shortcut metadata exceeds size limit.".into());}Ok(raw)
}
fn digest(path:&Path)->Result<String,String>{Ok(format!("{:x}",Sha256::digest(read(path)?)))}
fn write_new(path:&Path,bytes:&[u8])->Result<(),String>{
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(path).map_err(|e|e.to_string())?;
    file.write_all(bytes).and_then(|_|file.sync_all()).map_err(|e|e.to_string())
}
fn write_record(path:&Path,record:&Record)->Result<(),String>{
    let temp=path.with_extension(format!("{}.{}.tmp",std::process::id(),nonce()?));
    let bytes=serde_json::to_vec(record).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{write_new(&temp,&bytes)?;crate::external_store::replace_file(&temp,path).map_err(|e|e.to_string())?;Ok(())})();if result.is_err(){let _=fs::remove_file(temp);}result
}
fn config_records(app:&tauri::AppHandle,create:bool)->Result<PathBuf,String>{
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    config_records_at(&config,create)
}
fn config_records_at(config:&Path,create:bool)->Result<PathBuf,String>{
    safe_dir(config)?;
    let records=config.join("managed-shortcuts");
    if !exists(&records)?&&create{fs::create_dir(&records).map_err(|e|e.to_string())?;}
    if exists(&records)?{safe_dir(&records)?;}
    Ok(records)
}
// Compare only execution identity, not transient release/status observations.
fn same_startup_route(a:&Value,b:&Value)->bool{
    // Missing/null/false are equivalent legacy settings; a malformed value
    // must revoke consent even if a later recovery restores the original route.
    let tracking=|row:&Value|match row.get("trackingOnly"){None|Some(Value::Null)=>Some(false),Some(Value::Bool(value))=>Some(*value),_=>None};
    let (Some(a_tracking),Some(b_tracking))=(tracking(a),tracking(b))else{return false;};
    a_tracking==b_tracking&&
    ["url","portableDirectory","portableExecutable","appIdentifier","packageIdentity","launchArguments","launchEnvironment","privateProvider","updateAuthority"].iter().all(|key|a[*key]==b[*key])
}
fn startup_catalog_rows(root:&Value)->Option<std::collections::BTreeMap<&str,&Value>>{
    if root["version"]!=1{return None;}
    let mut result=std::collections::BTreeMap::new();
    for row in root["sources"].as_array().filter(|rows|rows.len()<=1000)?.iter(){
        let id=row["id"].as_str().filter(|v|crate::external::valid_id(v))?;
        if result.insert(id,row).is_some(){return None;}
    }
    Some(result)
}
fn revoke_record(records:&Path,id:&str)->Result<(),String>{
    let path=records.join(record_name(id,"startup"));
    if let Some(mut record)=get_record(&path,id,"startup")?{
        if !record.startup_revoked{
            record.startup_revoked=true;
            write_record(&path,&record)?;
        }
    }
    Ok(())
}
/// Retain the shortcut ownership record, but permanently revoke its automatic
/// launch permission before committing a changed catalog. A failed catalog
/// write may conservatively leave the consent revoked; it can never resurrect.
pub(crate) fn guard_catalog_write(config:&Path,next:&Value)->Result<std::sync::MutexGuard<'static,()>,String>{
    let guard=LOCK.lock().map_err(|_|"Shortcut operation lock unavailable.")?;
    let records=config.join("managed-shortcuts");
    if !exists(&records)?{return Ok(guard);}
    let records=config_records_at(config,false)?;
    let previous=crate::external_store::read_settings(config).ok().flatten().and_then(|raw|serde_json::from_str::<Value>(&raw).ok());
    let old=previous.as_ref().and_then(startup_catalog_rows);
    let new=startup_catalog_rows(next);
    if let (Some(old),Some(new))=(old,new){
        for (id,row) in &old{
            if new.get(id).is_none_or(|next|!same_startup_route(row,next)){revoke_record(&records,id)?;}
        }
        // A newly introduced ID must not inherit a previously owned shortcut.
        for id in new.keys().filter(|id|!old.contains_key(*id)){revoke_record(&records,id)?;}
    }else{
        // Recovery or ambiguous catalogs: revoke all valid owned startup
        // records, not arbitrary files, under a fixed enumeration bound.
        for (index,entry) in fs::read_dir(&records).map_err(|_|"Shortcut records unavailable.")?.enumerate(){
            if index>=4096{return Err("Shortcut record scan limit reached; review existing records.".into());}
            let entry=entry.map_err(|_|"Shortcut record unavailable.")?;
            let name=entry.file_name();
            let Some(name)=name.to_str()else{continue;};
            if name.len()!=69||!name.ends_with(".json")||!name.as_bytes()[..64].iter().all(|b|b.is_ascii_hexdigit()){continue;}
            let raw=read(&entry.path())?;
            let Ok(record)=serde_json::from_slice::<Record>(&raw)else{continue;};
            if record.location=="startup"&&crate::external::valid_id(&record.id)&&record_name(&record.id,"startup")==name{
                revoke_record(&records,&record.id)?;
            }
        }
    }
    Ok(guard)
}
fn source(app:&tauri::AppHandle,id:&str,url:&str)->Result<Value,String>{
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    source_at(&config,id,url)
}
fn source_at(config:&Path,id:&str,url:&str)->Result<Value,String>{
    if !crate::external::valid_id(id){return Err("Invalid tracked application ID.".into());}
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let value:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    if value["version"]!=1{return Err("Unsupported catalog schema.".into());}
    let mut matches=value["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?.iter().filter(|s|s["id"].as_str()==Some(id));
    let row=matches.next().filter(|s|s["url"].as_str()==Some(url)).ok_or("Tracked source changed or is unavailable.")?;
    if matches.next().is_some(){return Err("Duplicate tracked source ID.".into());}Ok(row.clone())
}
fn label(source:&Value)->String{source["repo"].as_str().unwrap_or("Application").chars().filter(|c|!c.is_control()).take(120).collect()}
fn action(source:&Value,id:&str)->Result<String,String>{
    let launch=crate::tracked_authority::allowed(source)&&source["trackingOnly"].as_bool()!=Some(true)&&source["packageIdentity"].is_null()&&(!source["portableDirectory"].is_null()||!source["appIdentifier"].is_null());
    crate::external::Action::new(if launch{crate::external::Kind::Launch}else{crate::external::Kind::Review},Some(id.into())).map(|a|a.to_uri())
}
#[cfg(windows)]
fn powershell(script:&str)->Result<String,String>{
    let root=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
    let exe=root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    crate::package_managers::query::run(&exe,&["-NoLogo".into(),"-NoProfile".into(),"-NonInteractive".into(),"-Command".into(),script.into()],std::time::Instant::now()+std::time::Duration::from_secs(15),false,None)
}
#[cfg(windows)]
fn root(location:&str,_create:bool)->Result<PathBuf,String>{
    let name=match location{"desktop"=>"DesktopDirectory","applications"=>"Programs","startup"=>"Startup",_=>return Err("Unsupported shortcut location.".into())};
    let text=powershell(&format!("$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false);[Environment]::GetFolderPath('{}')",name))?;
    let path=PathBuf::from(text.trim());safe_dir(&path)?;
    use std::{path::Prefix,os::windows::ffi::OsStrExt};
    let Some(Component::Prefix(prefix))=path.components().next()else{return Err("Local drive required.".into());};
    let Prefix::Disk(letter)=prefix.kind()else{return Err("Local drive required.".into());};
    let wide:Vec<u16>=std::ffi::OsStr::new(&format!("{}:\\",letter as char)).encode_wide().chain(Some(0)).collect();
    if unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr())}!=3{return Err("Only fixed local drives are supported.".into());}
    Ok(path)
}
#[cfg(target_os="linux")]
fn root(location:&str,create:bool)->Result<PathBuf,String>{
    use std::os::unix::fs::MetadataExt;
    if location=="startup"{return crate::startup::xdg_user_root(create);}
    if location!="applications"{return Err("Unsupported shortcut location.".into());}
    let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;safe_dir(&home)?;
    let root=std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).filter(|p|p.is_absolute()).unwrap_or_else(||home.join(".local/share")).join("applications");
    let relative=root.strip_prefix(&home).map_err(|_|"Applications folder must be below the local home directory.")?;
    let meta=fs::metadata(&home).map_err(|e|e.to_string())?;
    let uid=fs::metadata("/proc/self").map_err(|e|e.to_string())?.uid();
    if meta.uid()!=uid{return Err("Home ownership could not be verified.".into());}
    let mut current=home.clone();
    for component in relative.components(){
        if !matches!(component,Component::Normal(_)){return Err("Unsafe applications directory.".into());}
        current.push(component.as_os_str());
        if !exists(&current)?{if !create{continue;}fs::create_dir(&current).map_err(|e|e.to_string())?;}
        safe_dir(&current)?;
        let m=fs::metadata(&current).map_err(|e|e.to_string())?;
        if m.uid()!=uid||m.dev()!=meta.dev()||m.mode()&0o022!=0{return Err("Unsafe or shared applications folder.".into());}
    }Ok(root)
}
#[cfg(target_os="macos")]
fn root(location:&str,create:bool)->Result<PathBuf,String>{
    let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;
    if location=="desktop"{let path=home.join("Desktop");safe_dir(&path)?;return Ok(path);}
    if location!="startup"{return Err("Unsupported shortcut location.".into());}
    let library=home.join("Library");mac_owned_dir(&library,&home)?;
    let path=library.join("LaunchAgents");
    if !exists(&path)?&&create{fs::create_dir(&path).map_err(|e|e.to_string())?;}
    if exists(&path)?{mac_owned_dir(&path,&home)?;}Ok(path)
}
#[cfg(target_os="macos")]
fn mac_owned_dir(path:&Path,home:&Path)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    safe_dir(path)?;
    if !path.starts_with(home)||fs::canonicalize(path).ok().as_deref()!=Some(path){return Err("Startup consent requires a canonical directory below the current home.".into());}
    let uid=unsafe{libc::geteuid()};
    for dir in path.ancestors().take_while(|d|d.starts_with(home)){
        let m=fs::symlink_metadata(dir).map_err(|e|e.to_string())?;
        if m.uid()!=uid||m.mode()&0o022!=0{return Err("Startup directory is not safely user-owned.".into());}
    }Ok(())
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
fn root(_:&str,_:bool)->Result<PathBuf,String>{Err("Shortcuts unavailable.".into())}
fn extension(location:&str)->&'static str{if cfg!(windows){"lnk"}else if cfg!(target_os="macos"){if location=="startup"{"plist"}else{"webloc"}}else{"desktop"}}
fn startup_label(id:&str)->String{format!("com.updainium.managed.{}",&hash(id)[..24])}
fn shortcut_filename(id:&str,location:&str)->String{
    if cfg!(target_os="macos")&&location=="startup"{format!("{}.plist",startup_label(id))}else{format!("Updainium-{}.{}",&hash(id)[..24],extension(location))}
}
fn xml_text(value:&str)->Result<String,String>{
    if value.chars().any(char::is_control){return Err("Invalid XML shortcut argument.".into());}
    Ok(value.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;"))
}
fn launch_agent_xml(id:&str,executable:&str)->Result<String,String>{
    if !crate::external::valid_id(id)||!executable.starts_with('/')||executable.split('/').any(|p|matches!(p,"."|"..")){return Err("Invalid managed startup identity or launcher.".into());}
    let executable=xml_text(executable)?;
    let id_xml=xml_text(id)?;
    Ok(format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{}</string><key>ProgramArguments</key><array><string>{executable}</string><string>--internal-managed-startup</string><string>{id_xml}</string></array><key>RunAtLoad</key><true/></dict></plist>\n",startup_label(id)))
}
#[cfg(any(windows,target_os="linux",target_os="macos"))]
fn launcher()->Result<PathBuf,String>{
    let executable=std::env::current_exe().map_err(|e|e.to_string())?;
    #[cfg(target_os="linux")]
    let executable=std::env::var_os("APPIMAGE").map(PathBuf::from).unwrap_or(executable);
    crate::check_regular_file(&executable)?;
    let canonical=fs::canonicalize(executable).map_err(|e|e.to_string())?;
    #[cfg(windows)]
    let canonical=PathBuf::from(canonical.to_str().and_then(|p|p.strip_prefix(r"\\?\")).ok_or("Local launcher path unavailable.")?);
    #[cfg(target_os="linux")]
    if canonical.starts_with("/tmp")||canonical.starts_with("/run")||canonical.starts_with("/var/tmp")||canonical.starts_with("/dev"){return Err("A transient executable cannot be a shortcut target. Install the application first.".into());}
    #[cfg(target_os="macos")]
    {
        let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;
        let root=if canonical.starts_with("/Applications"){PathBuf::from("/Applications")}else{home.join("Applications")};
        if !canonical.starts_with(&root)||!canonical.ancestors().any(|a|a.extension().and_then(|v|v.to_str())==Some("app")){return Err("Install Updainium in Applications before creating a managed login item.".into());}
        safe_dir(canonical.parent().ok_or("Invalid launcher path.")?)?;
    }
    Ok(canonical)
}
#[cfg(target_os="linux")]
fn desktop_arg(raw:&str)->Result<String,String>{
    if raw.chars().any(|c|c.is_control()||c=='%'){return Err("Unsupported desktop Exec argument.".into());}
    let escaped=raw.replace('\\',"\\\\\\\\").replace('"',"\\\\\"").replace('$',"\\\\$").replace(char::from(96),"\\\\\u{60}");
    Ok(format!("\"{escaped}\""))
}
fn create_file(path:&Path,name:&str,uri:&str)->Result<(),String>{
    create_file_with_args(path,name,uri,false)
}
fn create_file_with_args(path:&Path,name:&str,argument:&str,startup:bool)->Result<(),String>{
    let uri=argument;
    if startup&&!cfg!(any(windows,target_os="linux",target_os="macos")){return Err("Managed startup creation is unavailable on this platform.".into());}
    #[cfg(windows)]{
        let target=launcher()?;
        let argument=if startup{
            if !crate::external::valid_id(uri){return Err("Invalid managed startup identity.".into());}
            format!("--internal-managed-startup {uri}")
        }else{uri.to_owned()};
        let data=serde_json::json!({"path":path.to_str().ok_or("Invalid shortcut path.")?,"target":target.to_str().ok_or("Invalid launcher path.")?,"uri":argument,"description":name});
        let json=serde_json::to_vec(&data).map_err(|e|e.to_string())?.iter().map(|b|b.to_string()).collect::<Vec<_>>().join(",");
        let script=format!(r#"$ErrorActionPreference='Stop';$d=ConvertFrom-Json ([Text.Encoding]::UTF8.GetString([byte[]]@({})));if(Test-Path -LiteralPath $d.path){{throw 'Staging file already exists'}};$w=New-Object -ComObject WScript.Shell;$s=$w.CreateShortcut($d.path);$s.TargetPath=$d.target;$s.Arguments=$d.uri;$s.Description=$d.description;$s.Save();$v=$w.CreateShortcut($d.path);if($v.TargetPath -ne $d.target -or $v.Arguments -cne $d.uri){{throw 'Shortcut read-back failed'}}"#,json);
        powershell(&script)?;Ok(())
    }
    #[cfg(target_os="linux")]{
        let executable=launcher()?;let executable=desktop_arg(executable.to_str().ok_or("Invalid launcher path.")?)?;
        let args=if startup{
            if !crate::external::valid_id(uri){return Err("Invalid managed startup identity.".into());}
            format!("--internal-managed-startup {}",desktop_arg(uri)?)
        }else{desktop_arg(uri)?};
        let name=name.replace('\\',"\\\\");
        let extra=if startup{"X-Updainium-Managed-Startup=true\n"}else{"Categories=Utility;\n"};
        write_new(path,format!("[Desktop Entry]\nType=Application\nName=Updainium — {name}\nExec={executable} {args}\nTerminal=false\n{extra}").as_bytes())
    }
    #[cfg(target_os="macos")]{
        let _=name;
        if startup{
            let executable=launcher()?;
            return write_new(path,launch_agent_xml(uri,executable.to_str().ok_or("Invalid launcher path.")?)?.as_bytes());
        }
        let uri=xml_text(uri)?;
        write_new(path,format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>URL</key><string>{uri}</string></dict></plist>\n").as_bytes())
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(path,name,uri);Err("Shortcuts unavailable.".into())}
}
fn record_name(id:&str,location:&str)->String{format!("{}.json",hash(&format!("{id}\0{location}")))}
fn record_path(app:&tauri::AppHandle,id:&str,location:&str,create:bool)->Result<PathBuf,String>{Ok(config_records(app,create)?.join(record_name(id,location)))}
fn path_text(path:&Path)->Result<String,String>{path.to_str().map(str::to_owned).ok_or("Shortcut path is not valid Unicode.".into())}
fn get_record(path:&Path,id:&str,location:&str)->Result<Option<Record>,String>{
    if !exists(path)?{return Ok(None);}
    let record:Record=serde_json::from_slice(&read(path)?).map_err(|_|"Invalid shortcut ownership record.")?;
    let valid=|s:&str|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit());
    if record.schema!=1||record.id!=id||record.location!=location||!valid(&record.digest)||record.pending.as_ref().is_some_and(|v|!valid(v))||
        (location=="startup")!=record.startup_directory.is_some()||record.startup_data_revision.as_ref().is_some_and(|r|location!="startup"||!crate::portable::valid_startup_data_revision(r)){return Err("Invalid shortcut ownership record.".into());}Ok(Some(record))
}
fn shortcut_controls(state:&str,reason:Option<&str>,eligible:bool)->(bool,bool,bool){
    (eligible&&matches!(state,"absent"|"missing"),eligible&&state=="owned"&&reason.is_none(),matches!(state,"owned"|"missing"))
}
fn status(app:&tauri::AppHandle,id:&str,url:&str,location:&str)->Result<ShortcutStatus,String>{
    if !crate::external::valid_id(id){return Err("Invalid application ID.".into());}
    let folder=root(location,false)?;
    let path=folder.join(shortcut_filename(id,location));
    let record_path=record_path(app,id,location,false)?;
    let record=get_record(&record_path,id,location)?;
    let actual=if exists(&path)?{Some(digest(&path)?)}else{None};
    let path_text=path_text(&path)?;
    let (state,revision,reason)=match (record,actual){
        (None,None)=>("absent",None,None),
        (Some(r),None) if r.path==path_text=>("missing",None,Some("Previously managed shortcut is absent.".into())),
        (Some(r),Some(d)) if r.path==path_text&&(r.digest==d||r.pending.as_deref()==Some(d.as_str()))=>{
            ("owned",Some(d),if r.source_url!=url{Some("Catalog source changed; remove the previous shortcut before recreating it.".into())}else if location=="startup"&&r.pending.is_some(){Some("Interrupted startup entry commit; remove and recreate after review.".into())}else if location=="startup"{
                match source(app,id,url).and_then(|row|check_startup_binding(&r,&row)){
                    Ok(_)=>None,
                    Err(_)=>Some("Startup consent no longer matches this managed installation; remove and recreate after review.".into()),
                }
            }else{None})
        },
        _=>("conflict",None,Some("Unrecognized, moved or externally modified shortcut. No write or deletion is allowed.".into()))
    };
    let creation_blocked_reason=if location=="startup"{source(app,id,url).and_then(|row|startup_binding(&row).map(|_|())).err()}else{None};
    let (can_create,can_refresh,can_remove)=shortcut_controls(state,reason.as_deref(),creation_blocked_reason.is_none());
    Ok(ShortcutStatus{path:path_text,state:state.into(),revision,reason,can_create,can_refresh,can_remove,creation_blocked_reason})
}
#[tauri::command]
pub fn shortcut_locations()->Vec<ShortcutLocation>{
    let choices:&[(&str,&str)]=if cfg!(windows){&[("desktop","Desktop"),("applications","Start menu"),("startup","Managed application at login")]}else if cfg!(target_os="linux"){&[("applications","Applications menu"),("startup","Managed application at login")]}else if cfg!(target_os="macos"){&[("desktop","Desktop (URL shortcut)"),("startup","Managed application at login")]}else{&[]};
    choices.iter().map(|(id,label)|ShortcutLocation{id:(*id).into(),label:(*label).into()}).collect()
}
#[tauri::command]
pub async fn shortcut_status(app:tauri::AppHandle,source_id:String,source_url:String,location:String)->Result<ShortcutStatus,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _guard=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        source(&app,&source_id,&source_url)?;status(&app,&source_id,&source_url,&location)
    }).await.map_err(|_|"Shortcut inspection worker failed.".to_owned())?
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct LeftoverRow{path:String,kind:String,bytes:Option<u64>,location:Option<String>,revision:Option<String>,reason:Option<String>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct LeftoverInventory{rows:Vec<LeftoverRow>,complete:bool,errors:Vec<String>}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
pub struct LeftoverSelection{location:String,revision:String}
fn leftover_inventory(app:&tauri::AppHandle,id:&str,url:&str,directory:&str)->Result<LeftoverInventory,String>{
    let row=source(app,id,url)?;
    if row["portableDirectory"].as_str()!=Some(directory)||!row["packageIdentity"].is_null()||row["trackingOnly"].as_bool()==Some(true){return Err("Exact managed source is unavailable.".into());}
    let mut result=LeftoverInventory{rows:vec![],complete:true,errors:vec![]};
    let paths=crate::storage::uninstalled_paths(directory,url,id)?;
    let authorized=crate::tracked_authority::allowed(&row);
    let candidates=if authorized{
        match crate::portable::retired_candidates(directory,url){
            Ok(rows)=>rows,
            Err(e)=>{result.complete=false;result.errors.push(e);vec![]}
        }
    }else{vec![]};
    let mut reviewed=std::collections::HashMap::new();
    for candidate in candidates{
        if reviewed.insert(candidate.path.clone(),candidate).is_some(){
            return Err("Ambiguous retired package inventory; no cleanup authorized.".into());
        }
    }
    let mut candidates=reviewed;
    for path in paths{
        if let Some(c)=candidates.remove(&path){
            result.rows.push(LeftoverRow{path:path_text(&path)?,kind:"managed-retired-package".into(),bytes:Some(c.bytes),location:Some(format!("retired:{}",c.id)),revision:Some(c.revision),reason:None});
        }else{
            result.rows.push(LeftoverRow{path:path_text(&path)?,kind:"protected-data".into(),bytes:fs::symlink_metadata(&path).ok().filter(|m|m.is_file()&&!m.file_type().is_symlink()).map(|m|m.len()),location:None,revision:None,reason:Some("User data, managed metadata, retained rollback or unverified retired package; excluded from cleanup.".into())});
        }
    }
    for location in shortcut_locations(){
        match status(app,id,url,&location.id){
            Ok(found) if authorized&&found.state=="owned"&&found.reason.is_none()=>{
                let size=fs::symlink_metadata(&found.path).map_err(|e|e.to_string())?.len();
                result.rows.push(LeftoverRow{path:found.path,kind:"managed-shortcut".into(),bytes:Some(size),location:Some(location.id),revision:found.revision,reason:None});
            },
            Ok(found) if found.state=="conflict"||found.state=="owned"=>{
                result.rows.push(LeftoverRow{path:found.path,kind:"unverified-shortcut".into(),bytes:None,location:None,revision:None,reason:found.reason.or_else(||(!authorized).then(||"Current update authority does not permit cleanup.".into()))});
            },
            Ok(_)=>{},
            Err(e)=>{result.complete=false;result.errors.push(format!("{}: {e}",location.label));}
        }
    }
    Ok(result)
}
fn selected_rows<'a>(inventory:&'a LeftoverInventory,selection:&[LeftoverSelection])->Result<Vec<&'a LeftoverRow>,String>{
    if !inventory.complete||selection.is_empty()||selection.len()>8{return Err("Review a complete inventory and select verified owned leftovers.".into());}
    let mut seen=std::collections::HashSet::new();
    selection.iter().map(|s|{
        if !seen.insert(s.location.as_str())||s.revision.len()!=64||!s.revision.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid or duplicate cleanup selection.".into());}
        let mut matched=inventory.rows.iter().filter(|row|row.location.as_deref()==Some(s.location.as_str()));
        let row=matched.next().ok_or("Selected leftover changed; refresh the inventory.")?;
        if matched.next().is_some()||!matches!(row.kind.as_str(),"managed-shortcut"|"managed-retired-package")||row.revision.as_deref()!=Some(s.revision.as_str())||row.reason.is_some(){
            return Err("Selected leftover changed or is ambiguous; refresh the inventory.".into());
        }
        Ok(row)
    }).collect()
}
#[tauri::command]
pub async fn leftover_scan(app:tauri::AppHandle,source_id:String,source_url:String,directory:String)->Result<LeftoverInventory,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _shortcuts=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        let lock=crate::portable::directory_lock(&directory)?;let _portable=lock.try_lock().map_err(|_|"Portable operation is active.")?;
        leftover_inventory(&app,&source_id,&source_url,&directory)
    }).await.map_err(|_|"Leftover inspection worker failed.".to_owned())?
}
#[tauri::command]
pub async fn leftover_remove(app:tauri::AppHandle,source_id:String,source_url:String,directory:String,selection:Vec<LeftoverSelection>)->Result<LeftoverInventory,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _shortcuts=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        let lock=crate::portable::directory_lock(&directory)?;let _portable=lock.try_lock().map_err(|_|"Portable operation is active.")?;
        let inventory=leftover_inventory(&app,&source_id,&source_url,&directory)?;
        let chosen=selected_rows(&inventory,&selection)?;
        for row in chosen{
            let binding=source(&app,&source_id,&source_url)?;
            crate::tracked_authority::require(&binding)?;
            if binding["portableDirectory"].as_str()!=Some(directory.as_str())||binding["trackingOnly"].as_bool()==Some(true)||!binding["packageIdentity"].is_null(){return Err("Catalog changed during cleanup.".into());}
            let location=row.location.as_deref().ok_or("Missing cleanup identity.")?;
            if row.kind=="managed-retired-package"{
                let id=location.strip_prefix("retired:").ok_or("Invalid retired package identity.")?;
                let revision=row.revision.as_deref().ok_or("Missing retired package review.")?;
                 crate::portable::remove_retired(&directory,&source_url,id,revision)?;
                continue;
            }
            let before=status(&app,&source_id,&source_url,location)?;
            if before.state!="owned"||before.reason.is_some()||before.path!=row.path||before.revision!=row.revision{return Err("Shortcut changed during cleanup; refresh before retrying.".into());}
            remove_owned(&app,&source_id,location,&before)?;
        }
        leftover_inventory(&app,&source_id,&source_url,&directory)
    }).await.map_err(|_|"Leftover cleanup worker failed; refresh before retrying.".to_owned())?
}
fn remove_owned(app:&tauri::AppHandle,id:&str,location:&str,before:&ShortcutStatus)->Result<(),String>{
    if before.state!="owned"&&before.state!="missing"{return Err("No owned shortcut to remove.".into());}
    let path=PathBuf::from(&before.path);
    if before.state=="owned"&&digest(&path).ok()!=before.revision{return Err("Shortcut changed before removal.".into());}
    let rec=record_path(app,id,location,false)?;
    // Revoke unattended launch before attempting filesystem cleanup. Failure
    // to remove an owned startup file cannot keep its execution permission.
    if location=="startup"{
        revoke_record(&config_records(app,false)?,id)?;
    }
    if before.state=="owned"{
        if digest(&path).ok()!=before.revision{return Err("Shortcut changed before removal.".into());}
        fs::remove_file(&path).map_err(|e|e.to_string())?;
    }
    if exists(&rec)?{fs::remove_file(&rec).map_err(|e|e.to_string())?;}
    Ok(())
}
#[tauri::command]
pub async fn shortcut_startup_review(app:tauri::AppHandle,source_id:String,source_url:String)->Result<Option<crate::portable::StartupDataReview>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _guard=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        let row=source(&app,&source_id,&source_url)?;
        let directory=startup_binding(&row)?;
        crate::portable::startup_data_review(directory,&source_id,&source_url)
    }).await.map_err(|_|"Startup review worker failed.".to_owned())?
}
#[tauri::command]
pub async fn shortcut_apply(app:tauri::AppHandle,source_id:String,source_url:String,location:String,operation:String,expected_revision:Option<String>,startup_data_revision:Option<String>)->Result<ShortcutStatus,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _guard=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        let row=source(&app,&source_id,&source_url)?;
        if startup_data_revision.as_ref().is_some_and(|r|location!="startup"||operation=="remove"||!crate::portable::valid_startup_data_revision(r)){return Err("Invalid startup data review.".into());}
        let before=status(&app,&source_id,&source_url,&location)?;
        if before.state=="conflict"||before.revision!=expected_revision{return Err("Shortcut changed; review its current state.".into());}
        let path=PathBuf::from(&before.path);
        let rec=record_path(&app,&source_id,&location,true)?;
        if operation=="remove"{
            if !before.can_remove{return Err("No owned shortcut to remove.".into());}
            remove_owned(&app,&source_id,&location,&before)?;
        }else if operation=="create"||operation=="refresh"{
            if operation=="create"&&!before.can_create||operation=="refresh"&&!before.can_refresh{return Err(before.creation_blocked_reason.clone().unwrap_or_else(||"Invalid shortcut operation for this state.".into()));}
            let startup_directory=if location=="startup"{
                let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
                if config!=crate::external_store::device_config_dir()?{return Err("The startup helper cannot locate this catalog reliably.".into());}
                let directory=startup_binding(&row)?;
                #[cfg(windows)]{
                    let profile=std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("User profile unavailable.")?;
                    let profile=fs::canonicalize(profile).map_err(|e|e.to_string())?;
                    if !fs::canonicalize(&config).map_err(|e|e.to_string())?.starts_with(&profile)||
                       !fs::canonicalize(root("startup",false)?).map_err(|e|e.to_string())?.starts_with(&profile){
                        return Err("Startup folder and consent must be inside the current user profile.".into());
                    }
                }
                #[cfg(target_os="macos")]{
                    let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;
                    mac_owned_dir(&config,&home)?;
                }
                crate::portable::check_startup_installation(directory,&source_id,&source_url,startup_data_revision.as_deref())?;
                Some(directory.to_owned())
            }else{None};
            let folder=root(&location,true)?;
            if path.parent()!=Some(folder.as_path()){return Err("Shortcut location changed.".into());}
            let temp=folder.join(format!(".updainium-shortcut-{}-{}.{}",std::process::id(),nonce()?,if cfg!(target_os="macos")&&location=="startup"{"tmp"}else{extension(&location)}));
            let result=(||->Result<(),String>{
                if startup_directory.is_some(){create_file_with_args(&temp,&label(&row),&source_id,true)?;}
                else{create_file(&temp,&label(&row),&action(&row,&source_id)?)?;}
                let next=digest(&temp)?;
                let checked=status(&app,&source_id,&source_url,&location)?;
                if checked.state=="conflict"||checked.revision!=expected_revision{return Err("Shortcut changed before commit.".into());}
                if let Some(directory)=startup_directory.as_deref(){
                    let latest=source(&app,&source_id,&source_url)?;
                    if !same_startup_route(&row,&latest)||startup_binding(&latest)?!=directory{return Err("Startup source changed before commit.".into());}
                }
                let mut record=Record{schema:1,id:source_id.clone(),location:location.clone(),source_url:source_url.clone(),path:before.path.clone(),digest:expected_revision.clone().unwrap_or_else(||next.clone()),pending:Some(next.clone()),startup_directory:startup_directory.clone(),startup_revoked:false,startup_data_revision:startup_data_revision.clone()};
                write_record(&rec,&record)?;
                if expected_revision.is_some(){if digest(&path).ok()!=expected_revision{return Err("Shortcut changed before replacement.".into());}crate::external_store::replace_file(&temp,&path).map_err(|e|e.to_string())?;}
                else{fs::hard_link(&temp,&path).map_err(|e|e.to_string())?;fs::remove_file(&temp).map_err(|e|e.to_string())?;}
                if digest(&path)?!=next{return Err("Shortcut write requires reconciliation.".into());}
                record.digest=next;record.pending=None;write_record(&rec,&record)?;
                Ok(())
            })();
            if exists(&temp).unwrap_or(false){let _=fs::remove_file(temp);}result?;
        }else{return Err("Unsupported shortcut operation.".into());}
        status(&app,&source_id,&source_url,&location)
    }).await.map_err(|_|"Shortcut mutation worker failed.".to_owned())?
}
#[cfg(test)]mod tests{use super::*;
#[test]fn revoked_startup_can_be_removed_but_never_refreshed_or_created(){
    assert_eq!(shortcut_controls("owned",Some("revoked"),false),(false,false,true));
    assert_eq!(shortcut_controls("missing",Some("missing"),false),(false,false,true));
    assert_eq!(shortcut_controls("absent",None,false),(false,false,false));
    assert_eq!(shortcut_controls("conflict",None,true),(false,false,false));
    assert_eq!(shortcut_controls("owned",None,true),(false,true,true));
    assert_eq!(shortcut_controls("absent",None,true),(true,false,false));
}
#[test]fn stable_id_not_package_path_selects_action(){let row=serde_json::json!({"portableDirectory":"C:\\Old","repo":"Owner/App"});let uri=action(&row,"app-id").unwrap();assert_eq!(uri,"updainium://action/launch?id=app-id");assert_eq!(uri,action(&serde_json::json!({"portableDirectory":"D:\\New"}),"app-id").unwrap());assert_eq!(action(&serde_json::json!({"trackingOnly":true,"appIdentifier":"abc"}),"app-id").unwrap(),"updainium://action/review?id=app-id");}}

#[cfg(test)]mod leftover_tests{use super::*;#[test]fn cleanup_selection_rejects_protected_or_stale_rows(){let revision="a".repeat(64);let rows=vec![LeftoverRow{path:"owned".into(),kind:"managed-shortcut".into(),bytes:Some(10),location:Some("desktop".into()),revision:Some(revision.clone()),reason:None},LeftoverRow{path:"user data".into(),kind:"protected-data".into(),bytes:None,location:None,revision:None,reason:None}];let mut inv=LeftoverInventory{rows,complete:true,errors:vec![]};let select=|location:&str,revision:&str|LeftoverSelection{location:location.into(),revision:revision.into()};assert!(selected_rows(&inv,&[select("desktop",&revision)]).is_ok());assert!(selected_rows(&inv,&[select("protected",&revision)]).is_err());assert!(selected_rows(&inv,&[select("desktop",&"b".repeat(64))]).is_err());assert!(selected_rows(&inv,&[select("desktop",&revision),select("desktop",&revision)]).is_err());inv.complete=false;assert!(selected_rows(&inv,&[select("desktop",&revision)]).is_err());inv.complete=true;
    inv.rows.push(LeftoverRow{path:"second".into(),kind:"managed-shortcut".into(),bytes:Some(10),location:Some("desktop".into()),revision:Some("b".repeat(64)),reason:None});
    assert!(selected_rows(&inv,&[select("desktop",&revision)]).is_err());
}}

fn startup_binding(row:&Value)->Result<&str,String>{
    crate::tracked_authority::require(row)?;
    if row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null()||!row["appIdentifier"].is_null()||
       ["launchArguments","launchEnvironment"].iter().any(|key|!row[*key].is_null()&&row[*key].as_str().is_none_or(|v|!v.trim().is_empty())){
        return Err("Startup is supported only for managed portable applications without custom launch arguments or environment.".into());
    }
    row["portableDirectory"].as_str().filter(|v|!v.trim().is_empty()).ok_or("A managed installation is required.".into())
}
#[cfg(any(windows,target_os="linux",target_os="macos"))]
fn authorized_startup(config:&Path,id:&str)->Result<(String,String,Option<String>),String>{
    if !crate::external::valid_id(id){return Err("Invalid managed startup identity.".into());}
    let record=committed_startup_record(config,id)?;
    let row=source_at(config,id,&record.source_url)?;
    let directory=check_startup_binding(&record,&row)?;
    Ok((record.source_url,directory,record.startup_data_revision))
}
fn check_startup_binding(record:&Record,row:&Value)->Result<String,String>{
    if record.startup_revoked{return Err("Startup consent was revoked; remove and recreate after review.".into());}
    let directory=startup_binding(row)?;
    if row["url"].as_str()!=Some(record.source_url.as_str())||record.startup_directory.as_deref()!=Some(directory){
        return Err("Managed installation binding changed; review startup again.".into());
    }
    Ok(directory.into())
}
#[cfg(any(windows,target_os="linux",target_os="macos"))]
fn committed_startup_record(config:&Path,id:&str)->Result<Record,String>{
    if !crate::external::valid_id(id){return Err("Invalid managed startup identity.".into());}
    let records=config_records_at(config,false)?;
    #[cfg(target_os="macos")]{
        let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;
        for dir in [config,records.as_path()]{mac_owned_dir(dir,&home)?;}
    }
    #[cfg(unix)]{
    use std::os::unix::fs::MetadataExt;
    for dir in [config,records.as_path()]{
        let meta=fs::symlink_metadata(dir).map_err(|e|e.to_string())?;
        if !meta.is_dir()||meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0{return Err("Startup consent directory is not safely user-owned.".into());}
    }
    }
    let record_path=records.join(record_name(id,"startup"));
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        let meta=fs::symlink_metadata(&record_path).map_err(|e|e.to_string())?;
        if !meta.is_file()||meta.uid()!=unsafe{libc::geteuid()}||meta.nlink()!=1||meta.mode()&0o022!=0{return Err("Startup consent record is not safely user-owned.".into());}
    }
    #[cfg(windows)]{
        crate::check_regular_file(&record_path)?;
        // Restrict device-local consent to the current user's own profile.
        let profile=std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("User profile unavailable.")?;
        let canonical=fs::canonicalize(&profile).map_err(|e|e.to_string())?;
        for dir in [config,records.as_path()]{
            if !fs::canonicalize(dir).map_err(|e|e.to_string())?.starts_with(&canonical){return Err("Startup consent must be stored below the current user profile.".into());}
        }
    }
    let record=get_record(&record_path,id,"startup")?.ok_or("No device-local startup consent.")?;
    let folder=root("startup",false)?;
    let path=folder.join(startup_entry_name(id));
    #[cfg(target_os="linux")]
    if !crate::startup::xdg_owned_file(&path){return Err("Unsafe startup entry.".into());}
    #[cfg(target_os="macos")]{
        use std::os::unix::fs::MetadataExt;
        let m=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
        if !m.is_file()||m.file_type().is_symlink()||m.uid()!=unsafe{libc::geteuid()}||m.nlink()!=1||m.mode()&0o022!=0{return Err("Unsafe startup entry.".into());}
    }
    #[cfg(windows)]
    {
        crate::check_regular_file(&path)?;
        let profile=std::env::var_os("USERPROFILE").map(PathBuf::from).ok_or("User profile unavailable.")?;
        if !fs::canonicalize(&folder).map_err(|e|e.to_string())?.starts_with(fs::canonicalize(&profile).map_err(|e|e.to_string())?){return Err("Startup folder is not in the current user profile.".into());}
    }
    #[cfg(target_os="macos")]{
        let executable=launcher()?;
        let expected=launch_agent_xml(id,executable.to_str().ok_or("Invalid launcher path.")?)?;
        if read(&path)?!=expected.as_bytes(){return Err("Managed login agent no longer targets this installed launcher.".into());}
    }
    if record.pending.is_some()||record.path!=path_text(&path)?||digest(&path)?!=record.digest{
        return Err("Managed startup entry is missing, disabled, changed or not fully committed.".into());
    }
    Ok(record)
}
fn startup_entry_name(id:&str)->String{shortcut_filename(id,"startup")}
pub(crate) fn startup_associations(app:&tauri::AppHandle,entries:&std::collections::HashSet<String>,check:impl Fn()->Result<(),String>)->Result<std::collections::HashMap<String,(String,String,Option<String>)>,String>{
    let mut result=std::collections::HashMap::new();
    #[cfg(any(windows,target_os="linux",target_os="macos"))]{
        if entries.is_empty(){return Ok(result);}
        let _guard=LOCK.try_lock().map_err(|_|"Shortcut operation is active.")?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        if config!=crate::external_store::device_config_dir()?{return Err("Startup catalog location could not be verified.".into());}
        let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
        let catalog:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
        let rows=catalog["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid or oversized catalog.")?;
        let mut seen=std::collections::HashSet::new();
        for row in rows{
            check()?;
            let Some(id)=row["id"].as_str().filter(|id|crate::external::valid_id(id))else{continue;};
            if !seen.insert(id){return Err("Duplicate source identity prevents startup association.".into());}
            let filename=startup_entry_name(id);
            let entry=if cfg!(windows){format!("user/{filename}")}else if cfg!(target_os="macos"){format!("user/{}",startup_label(id))}else{filename};
            if !entries.contains(&entry){continue;}
            if let Ok(record)=committed_startup_record(&config,id){
                if check_startup_binding(&record,row).is_ok(){result.insert(entry,(id.to_owned(),label(row),startup_outcome(&config,id,&startup_outcome_binding(&record))));}
            }
        }
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(app,entries,check);}
    Ok(result)
}
fn startup_outcome_binding(record:&Record)->String{
    hash(&serde_json::json!([record.id,record.source_url,record.path,record.digest,record.startup_directory,record.startup_data_revision,record.startup_revoked]).to_string())
}
fn startup_outcome(config:&Path,id:&str,binding:&str)->Option<String>{
    let records=config_records_at(config,false).ok()?;
    let raw=read(&records.join(record_name(id,"startup-outcome"))).ok()?;
    let row:Value=serde_json::from_slice(&raw).ok()?;
    if row["schema"]!=1||row["binding"].as_str()!=Some(binding){return None;}
    let at=row["at"].as_u64()?;
    let status=match row["outcome"].as_str()?{
        "handed-off"=>"Last login launch handed off to the OS",
        "refused"=>"Last login launch refused or failed; verify package integrity and startup consent",
        _=>return None,
    };
    Some(format!("{status} (Unix time {} s).",at/1000))
}
fn save_startup_outcome(config:&Path,id:&str,binding:&str,success:bool)->Result<(),String>{
    let records=config_records_at(config,false)?;
    let path=records.join(record_name(id,"startup-outcome"));
    let stage=path.with_extension(format!("{}.{}.tmp",std::process::id(),nonce()?));
    let bytes=serde_json::to_vec(&serde_json::json!({"schema":1,"binding":binding,"at":crate::external_store::now_ms(),"outcome":if success{"handed-off"}else{"refused"}})).map_err(|e|e.to_string())?;
    let result=(||{write_new(&stage,&bytes)?;crate::external_store::replace_file(&stage,&path).map_err(|e|e.to_string())})();
    if result.is_err(){let _=fs::remove_file(stage);}result
}
pub(crate) fn launch_managed_startup(id:&str)->Result<(),String>{
    #[cfg(any(windows,target_os="linux",target_os="macos"))]{
        let config=crate::external_store::device_config_dir()?;
        if !crate::external::valid_id(id){return Err("Invalid startup identity.".into());}
        let record=committed_startup_record(&config,id)?;
        let result=(||{
            let (url,directory,data_revision)=authorized_startup(&config,id)?;
            crate::portable::launch_startup_installation(&directory,id,&url,data_revision.as_deref(),||{
                if authorized_startup(&config,id)?!=(url.clone(),directory.clone(),data_revision.clone()){return Err("Startup consent changed.".into());}Ok(())
            })
        })();
        if let Err(error)=save_startup_outcome(&config,id,&startup_outcome_binding(&record),result.is_ok()){
            eprintln!("Cannot persist startup outcome: {error}");
        }
        result
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=id;Err("Managed startup launch is unavailable on this platform.".into())}
}
#[cfg(test)]mod startup_tests{use super::*;
#[test]fn startup_outcome_is_bound_to_exact_reviewed_data_not_only_shortcut_bytes(){
    let mut record=Record{schema:1,id:"app".into(),location:"startup".into(),path:"entry".into(),source_url:"https://github.com/a/b".into(),digest:"a".repeat(64),pending:None,startup_directory:Some("/home/me/app".into()),startup_revoked:false,startup_data_revision:None};
    let previous=startup_outcome_binding(&record);
    record.startup_data_revision=Some("b".repeat(64));
    let reviewed=startup_outcome_binding(&record);
    assert_ne!(previous,reviewed);assert_eq!(record.digest,"a".repeat(64));
    record.startup_data_revision=Some("c".repeat(64));
    assert_ne!(reviewed,startup_outcome_binding(&record));
    record.startup_data_revision=Some("b".repeat(64));assert_eq!(reviewed,startup_outcome_binding(&record));
    record.startup_revoked=true;assert_ne!(reviewed,startup_outcome_binding(&record));
}
#[test]fn catalog_changes_revoke_startup_consent_without_losing_ownership(){
    let root=std::env::temp_dir().join(format!("updainium-startup-consent-{}-{}",std::process::id(),nonce().unwrap()));
    fs::create_dir(&root).unwrap();
    // Normalize the temporary fixture's directory (e.g. macOS /var alias).
    let root=fs::canonicalize(root).unwrap();
    #[cfg(windows)]
    let root=PathBuf::from(root.to_str().unwrap().strip_prefix(r"\\?\").unwrap_or(root.to_str().unwrap()));
    struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    let _cleanup=Cleanup(root.clone());
    let source=serde_json::json!({"id":"app","url":"https://github.com/a/b","portableDirectory":"/home/me/app","portableExecutable":"app"});
    let root_value=|source:&Value|serde_json::json!({"version":1,"sources":[source]});
    crate::external_store::write_settings_atomic(&root,&root_value(&source).to_string()).unwrap();
    let records=config_records_at(&root,true).unwrap();
    let record_path=records.join(record_name("app","startup"));
    let record=Record{schema:1,id:"app".into(),location:"startup".into(),path:"fixture".into(),source_url:"https://github.com/a/b".into(),digest:"a".repeat(64),pending:None,startup_directory:Some("/home/me/app".into()),startup_revoked:false,startup_data_revision:None};
    write_record(&record_path,&record).unwrap();
    let mut changed=source.clone();changed["version"]="2".into();
    crate::external_store::write_settings_atomic(&root,&root_value(&changed).to_string()).unwrap();
    assert!(!get_record(&record_path,"app","startup").unwrap().unwrap().startup_revoked);
    changed["updateAuthority"]="vendor".into();
    crate::external_store::write_settings_atomic(&root,&root_value(&changed).to_string()).unwrap();
    crate::external_store::write_settings_atomic(&root,&root_value(&source).to_string()).unwrap();
    let saved=get_record(&record_path,"app","startup").unwrap().unwrap();
    assert!(saved.startup_revoked);assert_eq!(saved.digest,record.digest);assert!(check_startup_binding(&saved,&source).is_err());
}
#[test]fn malformed_tracking_flags_never_preserve_startup_consent(){
    let source=serde_json::json!({"url":"https://github.com/a/b","portableDirectory":"/home/me/app"});
    let mut row=source.clone();
    row["trackingOnly"]=serde_json::json!(false);
    assert!(same_startup_route(&source,&row));
    row["trackingOnly"]=serde_json::Value::Null;
    assert!(same_startup_route(&source,&row));
    for malformed in [serde_json::json!("false"),serde_json::json!(0),serde_json::json!([])]{
        row["trackingOnly"]=malformed;
        assert!(!same_startup_route(&source,&row));
        assert!(!same_startup_route(&row,&source));
        assert!(!same_startup_route(&row,&row));
    }
}
#[test]fn startup_binding_never_accepts_tracking_native_or_custom_commands(){
    let valid=serde_json::json!({"portableDirectory":"/home/me/app"});assert_eq!(startup_binding(&valid).unwrap(),"/home/me/app");
    for (key,value) in [("updateAuthority",serde_json::json!("vendor")),("trackingOnly",serde_json::json!(true)),("packageIdentity",serde_json::json!({"id":"a"})),("appIdentifier",serde_json::json!("another")),("launchArguments",serde_json::json!("--flag")),("launchEnvironment",serde_json::json!("TOKEN=value")),("launchArguments",serde_json::json!([1])),("portableDirectory",serde_json::json!(""))]{
        let mut row=valid.clone();row[key]=value;assert!(startup_binding(&row).is_err(),"{key}");
    }
}}

#[cfg(test)]mod launch_agent_tests{use super::*;#[test]fn agent_is_one_shot_and_arguments_are_xml_escaped(){
 let raw=launch_agent_xml("app-id","/Applications/A & B.app/Contents/MacOS/A").unwrap();
 assert!(raw.contains("A &amp; B.app"));assert!(raw.contains("--internal-managed-startup"));assert!(raw.contains("<key>RunAtLoad</key><true/>"));assert!(!raw.contains("KeepAlive"));assert!(launch_agent_xml("../other","/Applications/App").is_err());assert!(launch_agent_xml("app-id","relative").is_err());
}}
