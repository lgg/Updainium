use std::{fs,io::{Read,Write},path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering}};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

pub const MAX_BACKUP_BYTES: usize = 5 * 1024 * 1024;

pub fn validate_backup_size(content: &str) -> Result<(), String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("Backup exceeds the 5 MB limit.".into());
    }
    Ok(())
}

static NEXT:AtomicU64=AtomicU64::new(0);

fn protected_directory(path:&Path)->Result<Option<PathBuf>,String>{
    match fs::canonicalize(path){
        Ok(path)=>Ok(Some(path)),
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(error)=>Err(format!("Cannot inspect application storage: {error}")),
    }
}

fn export_destination(selected:&Path,protected:&[&Path])->Result<PathBuf,String>{
    let name=selected.file_name().ok_or("Select a JSON backup filename.")?;
    if selected.extension().and_then(|v|v.to_str()).is_none_or(|v|!v.eq_ignore_ascii_case("json")){
        return Err("Select a .json backup filename.".into());
    }
    #[cfg(windows)]
    if name.to_string_lossy().contains(':'){return Err("Alternate streams are not backup destinations.".into());}
    let parent=fs::canonicalize(selected.parent().ok_or("Missing backup directory.")?).map_err(|e|e.to_string())?;
    if !parent.is_dir(){return Err("Backup destination is not a directory.".into());}
    for path in protected{
        if protected_directory(path)?.is_some_and(|directory|parent.starts_with(directory)){
            return Err("Choose a backup destination outside Updainium's live configuration and cache directories.".into());
        }
    }
    Ok(parent.join(name))
}

fn destination_state(path:&Path)->Result<Option<fs::Metadata>,String>{
    let meta=match fs::symlink_metadata(path){
        Ok(meta)=>meta,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(e.to_string()),
    };
    if !meta.is_file()||meta.file_type().is_symlink(){return Err("Backup destination must be an ordinary file.".into());}
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()&0x400!=0{return Err("Linked backup destinations are not supported.".into());}
    }
    Ok(Some(meta))
}

fn same_destination(before:Option<&fs::Metadata>,after:Option<&fs::Metadata>)->bool{
    match (before,after){
        (None,None)=>true,
        (Some(a),Some(b))=>{
            if a.len()!=b.len()||a.modified().ok().zip(b.modified().ok()).is_none_or(|(a,b)|a!=b){return false;}
            #[cfg(unix)] {
                use std::os::unix::fs::MetadataExt;
                if a.dev()!=b.dev()||a.ino()!=b.ino()||a.ctime()!=b.ctime()||a.ctime_nsec()!=b.ctime_nsec(){return false;}
            }
            #[cfg(windows)] {
                use std::os::windows::fs::MetadataExt;
                if a.creation_time()!=b.creation_time()||a.last_write_time()!=b.last_write_time()||a.file_attributes()!=b.file_attributes(){return false;}
            }
            true
        },
        _=>false,
    }
}

/// Keep the old export intact until a complete new file has been flushed.
/// The selected destination is rechecked, not locked against arbitrary editors.
fn write_export(selected:&Path,content:&str,protected:&[&Path])->Result<(),String>{
    validate_backup_size(content)?;
    let path=export_destination(selected,protected)?;
    let before=destination_state(&path)?;
    let parent=path.parent().ok_or("Missing backup directory.")?;
    let temporary=parent.join(format!(".updainium-backup-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temporary).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{
        file.write_all(content.as_bytes()).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;
        drop(file);
        if export_destination(selected,protected)?!=path||!same_destination(before.as_ref(),destination_state(&path)?.as_ref()){
            return Err("Backup destination changed during export; choose it again.".into());
        }
        crate::external_store::replace_file(&temporary,&path).map_err(|e|e.to_string())?;
        #[cfg(unix)]
        fs::File::open(parent).and_then(|directory|directory.sync_all()).map_err(|e|format!("Backup was saved but directory durability could not be confirmed: {e}"))?;
        Ok(())
    })();
    if result.is_err(){let _=fs::remove_file(&temporary);}
    result
}

fn read_import(path:&Path)->Result<String,String>{
    let file=crate::open_regular_file(path)?;
    if file.metadata().map_err(|e|e.to_string())?.len()>MAX_BACKUP_BYTES as u64{return Err("Backup exceeds the 5 MB limit.".into());}
    let mut content=String::new();
    file.take((MAX_BACKUP_BYTES+1) as u64).read_to_string(&mut content).map_err(|e|e.to_string())?;
    validate_backup_size(&content)?;
    Ok(content)
}

#[tauri::command]
pub async fn export_settings_file(app: tauri::AppHandle, content: String) -> Result<bool, String> {
    validate_backup_size(&content)?;
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .add_filter("JSON backup", &["json"])
            .set_file_name("updainium-settings.json")
            .blocking_save_file();
        let Some(selected) = selected else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        write_export(&path,&content,&[&config,&cache])?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn export_catalog_file(app:tauri::AppHandle,content:String)->Result<bool,String>{
    if content.len()>512*1024{return Err("Catalog exceeds 512 KiB.".into());}
    let parsed:serde_json::Value=serde_json::from_str(&content).map_err(|_|"Invalid catalog JSON".to_owned())?;
    if parsed.get("format").and_then(|v|v.as_str())!=Some("updainium-catalog")||parsed.get("version").and_then(|v|v.as_u64())!=Some(1){return Err("Unsupported catalog format".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let selected=app.dialog().file().add_filter("JSON catalog",&["json"]).set_file_name("updainium-catalog.json").blocking_save_file();
        let Some(selected)=selected else{return Ok(false);};
        let path=selected.into_path().map_err(|e|e.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        write_export(&path,&content,&[&config,&cache])?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub async fn import_settings_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .add_filter("JSON backup", &["json"])
            .blocking_pick_file();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        Ok(Some(read_import(&path)?))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests{
    use super::*;
    struct Fixture(PathBuf);
    impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn fixture()->Fixture{
        let root=std::env::temp_dir().join(format!("updainium-backup-test-{}-{}-{}",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();Fixture(root)
    }
    #[test]fn atomic_backup_preserves_previous_export_and_protects_live_storage(){
        let root=fixture();
        let config=root.0.join("config");let cache=root.0.join("cache");
        fs::create_dir(&config).unwrap();fs::create_dir(&cache).unwrap();
        let live=config.join("settings.json");fs::write(&live,b"live").unwrap();
        let file=root.0.join("export.json");
        write_export(&file,"first",&[&config,&cache]).unwrap();
        assert_eq!(read_import(&file).unwrap(),"first");
        assert!(write_export(&file,&"x".repeat(MAX_BACKUP_BYTES+1),&[&config,&cache]).is_err());
        assert_eq!(read_import(&file).unwrap(),"first");
        write_export(&file,"second",&[&config,&cache]).unwrap();
        assert_eq!(read_import(&file).unwrap(),"second");
        assert!(write_export(&live,"other",&[&config,&cache]).is_err());
        assert!(write_export(&cache.join("backup.json"),"other",&[&config,&cache]).is_err());
        assert_eq!(fs::read(&live).unwrap(),b"live");
        assert!(write_export(&root.0.join("not-json.txt"),"other",&[]).is_err());
        assert!(read_import(&config).is_err());
        assert!(fs::read_dir(&root.0).unwrap().all(|entry|!entry.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    }
    #[cfg(unix)]
    #[test]fn linked_files_and_protected_parent_aliases_are_refused(){
        let root=fixture();
        let config=root.0.join("config");fs::create_dir(&config).unwrap();
        let live=config.join("settings.json");fs::write(&live,b"live").unwrap();
        let alias=root.0.join("alias.json");std::os::unix::fs::symlink(&live,&alias).unwrap();
        assert!(read_import(&alias).is_err());
        assert!(write_export(&alias,"other",&[]).is_err());
        let parent=root.0.join("parent");std::os::unix::fs::symlink(&config,&parent).unwrap();
        assert!(write_export(&parent.join("settings.json"),"other",&[&config]).is_err());
        assert_eq!(fs::read(&live).unwrap(),b"live");
    }
}
