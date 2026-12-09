//! Interactive installer location requests, never unattended relocation.
use serde::Serialize;
use tauri::Manager;
use std::path::Path;
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct LocationCapability{kind:String,properties:Vec<String>,reason:Option<String>}
fn unsupported(kind:&str,reason:&str)->LocationCapability{LocationCapability{kind:kind.into(),properties:vec![],reason:Some(reason.into())}}
fn candidates(directory:&[String],controls:&[String])->Vec<String>{
    ["INSTALLDIR","INSTALLFOLDER"].iter().filter(|p|directory.iter().any(|v|v==**p)&&controls.iter().any(|v|v==**p)).map(|p|p.to_string()).collect()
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
        if path.extension().and_then(|s|s.to_str()).is_none_or(|s|!s.eq_ignore_ascii_case("msi")){
            return Ok(unsupported("unknown","EXE, Inno Setup and NSIS location switches are not inferred from filenames. Use the installer's own UI."));
        }
        let db=db(&path)?;
        let directory=column(&db,"SELECT `Directory` FROM `Directory`")?;
        let controls=match column(&db,"SELECT `Property` FROM `Control`"){Ok(v)=>v,Err(_)=>return Ok(unsupported("msi","No readable installer UI property table; use interactive setup."))};
        let properties=candidates(&directory,&controls);
        let reason=if properties.is_empty(){Some("No supported public directory property is exposed by this package's UI.".into())}else{None};
        Ok(LocationCapability{kind:"msi".into(),properties,reason})
    }
    pub(super) fn validate_location(raw:&str)->Result<PathBuf,String>{
        if raw.len()>1024||raw.chars().any(|c|c.is_control()||c=='"'){return Err("Invalid installation location.".into());}
        let path=dos_path(Path::new(raw))?;
        if path.file_name().is_none()||path.components().any(|c|matches!(c,Component::CurDir|Component::ParentDir)){return Err("Choose an app-specific absolute location.".into());}
        let prefix=path.components().next().unwrap();let Component::Prefix(prefix)=prefix else{return Err("Local drive required.".into());};let Prefix::Disk(letter)=prefix.kind()else{return Err("Local drive required.".into());};
        let drive=wide(OsStr::new(&format!("{}:\\",letter as char)));
        if unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(drive.as_ptr())}!=3{return Err("Only fixed local drives are supported.".into());}
        use std::os::windows::fs::MetadataExt;
        for ancestor in path.ancestors(){match fs::symlink_metadata(ancestor){
            Ok(m) if m.is_dir()&&m.file_attributes()&0x400==0=>(),
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
            _=>return Err("Installation location has an unsafe ancestor.".into()),
        }}
        let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
        let lower=path.to_string_lossy().to_lowercase();let sys=system.to_string_lossy().to_lowercase();
        if lower==sys||lower.starts_with(&(sys.clone()+"\\"))||sys.starts_with(&(lower.clone()+"\\")){return Err("Windows system directory is not an application location.".into());}
        Ok(path)
    }
    pub(super) fn open(path:&Path,property:&str,location:&str)->Result<(),String>{
        let path=dos_path(path)?;let location=validate_location(location)?;
        let capability=inspect(&path)?;
        if !capability.properties.iter().any(|p|p==property){return Err("Installer location capability changed; review again.".into());}
        let exe=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?.join("System32").join("msiexec.exe");
        let mut assignment=std::ffi::OsString::from(format!("{property}="));assignment.push(location.as_os_str());
        let mut child=Command::new(exe).arg("/i").arg(path).arg(assignment).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
        std::thread::spawn(move||{let _=child.wait();});Ok(())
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
    #[cfg(not(windows))]{let _=(app,path,sha256);Ok(unsupported("unsupported","Installer location requests are available only for supported Windows MSI packages."))}
}
#[tauri::command]
pub async fn open_msi_with_location(app:tauri::AppHandle,path:String,sha256:String,source_id:String,property:String,location:String)->Result<(),String>{
    #[cfg(windows)]{
        tauri::async_runtime::spawn_blocking(move||{
            let state=app.state::<crate::DownloadsState>();let _guard=state.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
            let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
            let catalog:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
            let source=catalog["sources"].as_array().and_then(|rows|rows.iter().find(|row|row["id"].as_str()==Some(source_id.as_str()))).ok_or("Tracked source unavailable.")?;
            if !source["packageIdentity"].is_null()||!source["portableDirectory"].is_null()||source["installerDirectory"].as_str()!=Some(location.as_str()){return Err("The requested installation location is not the saved direct-installer preference.".into());}
            let id=source["appIdentifier"].as_str().ok_or("An exact installed application identifier is required for initial install location requests.")?;
            crate::validate_identifier(id)?;
            if crate::installed_windows_version(id,None)?.is_some(){return Err("An installation already exists. Use ordinary interactive update, not relocation.".into());}
            let (installer,_verified)=crate::verify_cached_installer(&directory,Path::new(&path),&sha256)?;
            let name=installer.file_name().and_then(|v|v.to_str()).ok_or("Invalid installer filename.")?;
            if crate::load_download_meta(&directory,name).and_then(|m|m.source_id).as_deref()!=Some(source_id.as_str()){return Err("Cached installer is not bound to this tracked source.".into());}
            windows::open(&installer,&property,&location)
        }).await.map_err(|_|"Installer launch worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=(app,path,sha256,source_id,property,location);Err("Installer location requests are unavailable on this platform.".into())}
}
#[cfg(test)]
mod tests{use super::*;#[test]fn directory_property_requires_authored_ui_evidence(){
    assert_eq!(candidates(&["INSTALLDIR".into(),"INSTALLFOLDER".into()],&["INSTALLDIR".into()]),vec!["INSTALLDIR"]);
    assert!(candidates(&["TARGETDIR".into(),"INSTALLDIR".into()],&["TARGETDIR".into()]).is_empty());
}}
