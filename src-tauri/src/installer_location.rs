//! Interactive installer location requests, never unattended relocation.
use serde::Serialize;
use tauri::Manager;
use std::path::Path;
#[cfg(any(windows,test))]
mod exe_format;
#[cfg(windows)]
pub(crate) fn validate_standalone_exe(path:&Path,filename:&str)->Result<(),String>{
    let lower=filename.to_ascii_lowercase();
    let stem=lower.strip_suffix(".exe").ok_or("A standalone EXE filename is required.")?;
    if stem.is_empty()||filename.len()>255||filename.trim()!=filename||filename.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c))||
       stem.split(|c:char|!c.is_ascii_alphanumeric()).any(|part|matches!(part,"setup"|"installer"|"uninstall"|"uninstaller")||part.starts_with("unins")&&part[5..].bytes().all(|b|b.is_ascii_digit())){
        return Err("Choose a safe standalone executable filename, not a setup filename.".into());
    }
    let mut file=crate::open_regular_file(path)?;
    exe_format::validate_standalone(&mut file,std::env::consts::ARCH).map_err(|e|e.to_string())
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct LocationCapability{kind:String,properties:Vec<String>,reason:Option<String>}
fn unsupported(kind:&str,reason:&str)->LocationCapability{LocationCapability{kind:kind.into(),properties:vec![],reason:Some(reason.into())}}
fn candidates(directory:&[String],controls:&[String])->Vec<String>{
    ["INSTALLDIR","INSTALLFOLDER"].iter().filter(|p|directory.iter().any(|v|v==**p)&&controls.iter().any(|v|v==**p)).map(|p|p.to_string()).collect()
}
#[cfg(any(windows,test))]
fn initial_location_identifier<'a>(catalog:&'a serde_json::Value,source_id:&str,source_url:&str,location:&str)->Result<&'a str,String>{
    if catalog["version"]!=1||!crate::external::valid_id(source_id){return Err("Invalid catalog or tracked source identity.".into());}
    let rows=catalog["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Catalog unavailable.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(source_id));
    let source=matched.next().ok_or("Tracked source unavailable.")?;
    if matched.next().is_some()||source["url"].as_str()!=Some(source_url){return Err("Tracked source identity changed or is ambiguous.".into());}
    crate::tracked_authority::direct(source)?;
    if source["installerDirectory"].as_str()!=Some(location)||location.trim().is_empty(){return Err("The requested installation location is not the saved direct-installer preference.".into());}
    let id=source["appIdentifier"].as_str().ok_or("An exact installed application identifier is required for initial install location requests.")?;
    crate::validate_identifier(id)?;
    crate::tracked_authority::direct_identifier(catalog,id)?;
    Ok(id)
}
#[cfg(windows)]
fn require_initial_location(config:&Path,source_id:&str,source_url:&str,location:&str)->Result<String,String>{
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let catalog:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    let id=initial_location_identifier(&catalog,source_id,source_url,location)?;
    if crate::installed_windows_version(id,None)?.is_some(){return Err("An installation already exists. Use ordinary interactive update, not relocation.".into());}
    Ok(id.to_owned())
}
#[cfg(windows)]
mod windows{
    use super::*;
    use std::{ffi::OsStr,os::windows::ffi::OsStrExt,path::{PathBuf,Component,Prefix},fs,process::{Command,Stdio}};
    type Handle=u32;
    #[link(name="msi")]
    extern "system"{
        fn MsiOpenDatabaseW(path:*const u16,persist:*const u16,database:*mut Handle)->u32;
        fn MsiDatabaseOpenViewW(database:Handle,query:*const u16,view:*mut Handle)->u32;
        fn MsiViewExecute(view:Handle,record:Handle)->u32;
        fn MsiViewFetch(view:Handle,record:*mut Handle)->u32;
        fn MsiRecordGetStringW(record:Handle,field:u32,value:*mut u16,size:*mut u32)->u32;
        fn MsiCloseHandle(handle:Handle)->u32;
    }
    struct Msi(Handle);
    impl Drop for Msi{fn drop(&mut self){unsafe{MsiCloseHandle(self.0);}}}
    fn wide(s:&OsStr)->Vec<u16>{s.encode_wide().chain(Some(0)).collect()}
    fn db(path:&Path)->Result<Msi,String>{
        let mut handle=0;let name=wide(path.as_os_str());
        // Null persistence is MSIDBOPEN_READONLY. No install or custom action executes.
        if unsafe{MsiOpenDatabaseW(name.as_ptr(),std::ptr::null(),&mut handle)}!=0{return Err("Windows Installer could not open this package read-only.".into());}Ok(Msi(handle))
    }
    fn column(db:&Msi,query:&str)->Result<Vec<String>,String>{
        let query=wide(OsStr::new(query));let mut view=0;
        if unsafe{MsiDatabaseOpenViewW(db.0,query.as_ptr(),&mut view)}!=0{return Err("Installer table is missing or unreadable.".into());}
        let view=Msi(view);
        if unsafe{MsiViewExecute(view.0,0)}!=0{return Err("Installer metadata query failed.".into());}
        let mut rows=vec![];
        loop{
            let mut record=0;let status=unsafe{MsiViewFetch(view.0,&mut record)};
            if status==259{break;}
            if status!=0||rows.len()>=8192{return Err("Installer metadata is incomplete or exceeds the limit.".into());}
            let record=Msi(record);let mut buffer=[0u16;512];let mut len=buffer.len() as u32;
            if unsafe{MsiRecordGetStringW(record.0,1,buffer.as_mut_ptr(),&mut len)}!=0||len as usize>=buffer.len(){return Err("Installer metadata field is invalid.".into());}
            rows.push(String::from_utf16(&buffer[..len as usize]).map_err(|_|"Invalid installer metadata.")?);
        }Ok(rows)
    }
    fn dos_path(path:&Path)->Result<PathBuf,String>{
        let raw=path.to_str().ok_or("Installer path is not valid Unicode.")?;
        let dos=raw.strip_prefix(r"\\?\").unwrap_or(raw);
        let path=PathBuf::from(dos);
        if !matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))||!path.is_absolute(){return Err("A local Windows drive is required.".into());}
        Ok(path)
    }
    pub(super) fn inspect(path:&Path)->Result<LocationCapability,String>{
        let path=dos_path(path)?;
        let extension=path.extension().and_then(|s|s.to_str()).unwrap_or("");
        if extension.eq_ignore_ascii_case("exe"){
            let mut file=crate::open_regular_file(&path)?;
            let detected=exe_format::detect(&mut file).map_err(|e|e.to_string())?;
            return Ok(match detected{
                Some(exe_format::Family::Inno)=>LocationCapability{kind:"inno".into(),properties:vec!["/DIR".into()],reason:None},
                Some(exe_format::Family::Nsis)=>LocationCapability{kind:"nsis".into(),properties:vec!["/D".into()],reason:None},
                None=>unsupported("unknown","No supported, unambiguous installer structure was verified. Use the installer's own UI."),
            });
        }
        if !extension.eq_ignore_ascii_case("msi"){
            return Ok(unsupported("unknown","Use the installer's own UI."));
        }
        let db=db(&path)?;
        let directory=column(&db,"SELECT `Directory` FROM `Directory`")?;
        let controls=match column(&db,"SELECT `Property` FROM `Control`"){Ok(v)=>v,Err(_)=>return Ok(unsupported("msi","No readable installer UI property table; use interactive setup."))};
        let properties=candidates(&directory,&controls);
        let reason=if properties.is_empty(){Some("No supported public directory property is exposed by this package's UI.".into())}else{None};
        Ok(LocationCapability{kind:"msi".into(),properties,reason})
    }
    fn same_or_ancestor(parent:&Path,child:&Path)->bool{
        let mut child=child.components();
        parent.components().all(|part|child.next().is_some_and(|other|
            part.as_os_str().to_string_lossy().to_lowercase()==other.as_os_str().to_string_lossy().to_lowercase()))
    }
    pub(super) fn validate_location(raw:&str)->Result<PathBuf,String>{
        if raw.len()>1024||raw.chars().any(|c|c.is_control()||c=='"'){return Err("Invalid installation location.".into());}
        let path=dos_path(Path::new(raw))?;
        if path.file_name().is_none()||path.components().any(|c|matches!(c,Component::CurDir|Component::ParentDir)){return Err("Choose an app-specific absolute location.".into());}
        for c in path.components(){if let Component::Normal(part)=c{
            let part=part.to_str().ok_or("Invalid location component.")?;
            let stem=part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
            if part.ends_with(['.',' '])||part.chars().any(|c|c.is_control()||"<>:\"|?*".contains(c))||
               matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")||
               ((stem.starts_with("COM")||stem.starts_with("LPT"))&&stem[3..].chars().count()==1&&stem[3..].chars().all(|c|c.is_ascii_digit()||"¹²³".contains(c))){
                return Err("Invalid or reserved location component.".into());
            }
        }}
        let prefix=path.components().next().unwrap();let Component::Prefix(prefix)=prefix else{return Err("Local drive required.".into());};let Prefix::Disk(letter)=prefix.kind()else{return Err("Local drive required.".into());};
        let drive=wide(OsStr::new(&format!("{}:\\",letter as char)));
        if unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr())}!=3{return Err("Only fixed local drives are supported.".into());}
        use std::os::windows::fs::MetadataExt;
        let mut existing=None;
        for ancestor in path.ancestors(){match fs::symlink_metadata(ancestor){
            Ok(m) if m.is_dir()&&m.file_attributes()&0x400==0=>{
                if existing.is_none(){existing=Some(ancestor);}
            },
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
            _=>return Err("Installation location has an unsafe ancestor.".into()),
        }}
        let existing=existing.ok_or("Installation location has no verified local ancestor.")?;
        let tail=path.strip_prefix(existing).map_err(|_|"Invalid installation location.")?;
        // Compare canonical existing ancestors as well as normalized components.
        // Slash spelling, case, and short-name aliases must not bypass the
        // protected Windows directory check for a not-yet-created destination.
        let canonical=dos_path(&fs::canonicalize(existing).map_err(|_|"Installation location cannot be verified.")?)?.join(tail);
        let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
        let system=dos_path(&fs::canonicalize(system).map_err(|_|"Windows directory cannot be verified.")?)?;
        if same_or_ancestor(&system,&canonical)||same_or_ancestor(&canonical,&system){return Err("Windows system directory is not an application location.".into());}
        for name in ["ProgramFiles","ProgramFiles(x86)","ProgramData","USERPROFILE","APPDATA","LOCALAPPDATA"]{
            if let Some(raw)=std::env::var_os(name){
                let root=dos_path(&fs::canonicalize(raw).map_err(|_|"Shared application directory cannot be verified.")?)?;
                if same_or_ancestor(&canonical,&root){return Err("Choose an app-specific subdirectory, not a shared directory.".into());}
            }
        }
        Ok(canonical)
    }
    #[cfg(test)]
    #[test]
    fn protected_directory_comparison_uses_components(){
        let system=Path::new(r"C:\Windows");
        for candidate in [r"c:/windows",r"C:/WINDOWS/System32",r"c:\windows\System32\app"]{
            assert!(same_or_ancestor(system,Path::new(candidate)),"{candidate}");
        }
        assert!(same_or_ancestor(Path::new(r"C:\"),system));
        assert!(!same_or_ancestor(system,Path::new(r"C:\WindowsApps")));
        assert!(!same_or_ancestor(system,Path::new(r"D:\Windows")));
    }
    pub(super) fn command(path:&Path,property:&str,raw_location:&str,verify:impl FnOnce()->Result<(),String>)->Result<Command,String>{
        let path=dos_path(path)?;let location=validate_location(raw_location)?;
        let capability=inspect(&path)?;
        if !capability.properties.iter().any(|p|p==property){return Err("Installer location capability changed; review again.".into());}
        use std::os::windows::process::CommandExt;
        let mut assignment=std::ffi::OsString::from(format!("{property}="));assignment.push(location.as_os_str());
        let mut command=match (capability.kind.as_str(),property){
            ("msi","INSTALLDIR"|"INSTALLFOLDER")=>{
                let exe=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?.join("System32").join("msiexec.exe");
                let mut c=Command::new(exe);c.arg("/i").arg(&path).arg(&assignment);c
            },
            ("inno","/DIR")=>{let mut c=Command::new(&path);c.arg(&assignment);c},
            // NSIS requires its directory argument last, with no quotes even around spaces.
            // validate_location rejects quotes/control characters and nonlocal paths.
            ("nsis","/D")=>{let mut c=Command::new(&path);c.raw_arg(&assignment);c},
            _=>return Err("Unsupported installer location request.".into()),
        };
        verify()?;
        if validate_location(raw_location)?!=location{return Err("Installation location changed after review.".into());}
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        Ok(command)
    }
}
#[tauri::command]
pub async fn inspect_installer_location(app:tauri::AppHandle,path:String,sha256:String)->Result<LocationCapability,String>{
    #[cfg(windows)]{
        tauri::async_runtime::spawn_blocking(move||{
            let state=app.state::<crate::DownloadsState>();let _guard=state.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
            let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
            let (path,_verified)=crate::verify_cached_installer(&directory,Path::new(&path),&sha256)?;
            windows::inspect(&path)
        }).await.map_err(|_|"Installer metadata worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=(app,path,sha256);Ok(unsupported("unsupported","Installer location requests are available only for supported Windows installer packages."))}
}
#[tauri::command]
pub async fn open_installer_with_location(app:tauri::AppHandle,path:String,sha256:String,source_id:String,source_url:String,version:String,asset_url:String,file_name:String,expected_sha256:Option<String>,historical:Option<bool>,property:String,location:String)->Result<(),String>{
    #[cfg(windows)]{
        use std::sync::{Arc,atomic::AtomicBool};
        let cancelled=Arc::new(AtomicBool::new(false));
        let _cancel_on_drop=crate::request_registry::CancelOnDrop(cancelled.clone());
        let (started,waiter)=tokio::sync::oneshot::channel::<Result<(),String>>();
        tauri::async_runtime::spawn_blocking(move||{
            let mut started=Some(started);
            let result=(||->Result<(),String>{
                let _admission=crate::admit_gui_mutation(&app)?;
                let state=app.state::<crate::DownloadsState>();
                let _transfer=state.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
                let _operation=crate::ordinary_process::admit()?;
                let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
                let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
                let reviewed_id=require_initial_location(&config,&source_id,&source_url,&location)?;
                let (installer,verified)=crate::verify_cached_installer(&directory,Path::new(&path),&sha256)?;
                let name=installer.file_name().and_then(|v|v.to_str()).ok_or("Invalid installer filename.")?;
                let proof=crate::historical_proof(&app,&config,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256.clone(),historical.unwrap_or(false))?;
                crate::require_cached_direct_binding(&config,&directory,name,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256.clone(),&sha256,proof.as_ref())?;
                let published=crate::normalize_expected_sha256(expected_sha256.clone())?;
                let (_,signature_policy)=crate::signature::require_release(&config,&source_id,&source_url,&version,&asset_url,&file_name,published.as_deref(),&installer)?;
                let settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
                let command=windows::command(&installer,&property,&location,||{
                    if require_initial_location(&config,&source_id,&source_url,&location)?!=reviewed_id{return Err("Reviewed installation identity changed.".into());}
                    crate::require_cached_direct_binding(&config,&directory,name,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256,&sha256,proof.as_ref())?;
                    crate::signature::require_same_policy(&config,&source_id,&signature_policy)
                })?;
                let owned=crate::ordinary_process::spawn(&config,&source_id,"installer",&version,command,&cancelled)?;
                let launch_result=owned.launch_result();
                drop(settings);drop(verified);
                if let Some(reply)=started.take(){let _=reply.send(launch_result);}
                // The worker retains the cache and mutation lease until the
                // actual child exits; a lost IPC receiver never releases it.
                owned.wait(&config)?;
                Ok(())
            })();
            if let Some(reply)=started.take(){let _=reply.send(result);}
        });
        tokio::time::timeout(std::time::Duration::from_secs(120),waiter).await
            .map_err(|_|"Installer launch observation timed out; review pending operations before retrying.".to_owned())?
            .map_err(|_|"Installer launch worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=(app,path,sha256,source_id,source_url,version,asset_url,file_name,expected_sha256,historical,property,location);Err("Installer location requests are unavailable on this platform.".into())}
}
#[cfg(test)]
mod tests{use super::*;#[test]fn directory_property_requires_authored_ui_evidence(){
    assert_eq!(candidates(&["INSTALLDIR".into(),"INSTALLFOLDER".into()],&["INSTALLDIR".into()]),vec!["INSTALLDIR"]);
    assert!(candidates(&["TARGETDIR".into(),"INSTALLDIR".into()],&["TARGETDIR".into()]).is_empty());
}
#[test]fn initial_location_requires_exact_unique_current_direct_binding(){
    use serde_json::json;
    let url="https://github.com/a/b";let location="C:/Apps/Test";
    let row=json!({"id":"app","url":url,"appIdentifier":"Example.App","installerDirectory":location});
    let catalog=|rows:Vec<serde_json::Value>|json!({"version":1,"sources":rows});
    assert_eq!(initial_location_identifier(&catalog(vec![row.clone()]),"app",url,location).unwrap(),"Example.App");
    for (field,value) in [("installerDirectory",json!("C:/Other")),("url",json!("https://github.com/a/other")),("appIdentifier",json!("../invalid")),("trackingOnly",json!(true)),("portableDirectory",json!("C:/Other")),("updateAuthority",json!("vendor")),("packageIdentity",json!({}))]{
        let mut changed=row.clone();changed[field]=value;
        assert!(initial_location_identifier(&catalog(vec![changed]),"app",url,location).is_err(),"{field}");
    }
    let mut other=row.clone();other["id"]=json!("another");
    assert!(initial_location_identifier(&catalog(vec![row.clone(),other]),"app",url,location).is_err());
    assert!(initial_location_identifier(&catalog(vec![row.clone(),row.clone()]),"app",url,location).is_err());
    assert!(initial_location_identifier(&json!({"version":2,"sources":[row]}),"app",url,location).is_err());
}
}
