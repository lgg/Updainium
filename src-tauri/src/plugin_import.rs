//! Explicit local JavaScript import; never expose arbitrary filesystem copy to the webview.
use std::{fs,io::Write,path::Path,sync::atomic::{AtomicU64,Ordering}};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
const LIMIT:usize=1024*1024;
static NEXT:AtomicU64=AtomicU64::new(0);

fn valid_name(name:&str)->bool{
    name.strip_suffix(".js").is_some_and(|stem| !stem.is_empty() && crate::appearance::name_valid(&format!("{stem}.css")))
}

fn install(config:&Path,name:&str,script:&str)->Result<String,String>{
    if !valid_name(name)||script.trim().is_empty()||script.len()>LIMIT{return Err("Invalid local JavaScript plugin.".into());}
    fs::create_dir_all(config).map_err(|e|e.to_string())?;
    crate::appearance::checked_dir(config)?;
    let dir=config.join("plugins");
    match fs::symlink_metadata(&dir){
        Ok(_)=>crate::appearance::checked_dir(&dir)?,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>fs::create_dir(&dir).map_err(|e|e.to_string())?,
        Err(e)=>return Err(e.to_string()),
    }
    for (index,entry) in fs::read_dir(&dir).map_err(|e|e.to_string())?.enumerate(){
        if index>=1024{return Err("Plugin directory exceeds its entry limit.".into());}
        let entry=entry.map_err(|e|e.to_string())?;
        if entry.file_name().to_string_lossy().eq_ignore_ascii_case(name){return Err("A plugin with this name already exists; uninstall it before replacing.".into());}
    }
    let target=dir.join(name);
    let temporary=dir.join(format!(".plugin-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temporary).map_err(|e|e.to_string())?;
    let result=file.write_all(script.as_bytes()).and_then(|_|file.sync_all());drop(file);
    let result=result.and_then(|_|fs::hard_link(&temporary,&target));
    let cleanup=fs::remove_file(&temporary);
    result.map_err(|e|format!("Cannot publish plugin: {e}"))?;
    cleanup.map_err(|e|format!("Plugin saved, but temporary cleanup failed: {e}"))?;
    Ok(name.to_owned())
}

#[tauri::command]
pub(crate) async fn plugin_install_local(app:tauri::AppHandle)->Result<Option<String>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let Some(selected)=app.dialog().file().add_filter("Trusted JavaScript plugin",&["js"]).blocking_pick_file()else{return Ok(None);};
        let path=selected.into_path().map_err(|e|e.to_string())?;
        let name=path.file_name().and_then(|v|v.to_str()).filter(|v|valid_name(v)).ok_or("Invalid JavaScript plugin filename.")?;
        let script=crate::appearance::read_text(&path,LIMIT)?.ok_or("Selected plugin no longer exists.")?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let _guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Plugin transaction unavailable.")?;
        install(&config,name,&script).map(Some)
    }).await.map_err(|_|"Plugin import worker failed.".to_owned())?
}

fn plugin_source(config:&Path,relative:&str)->Result<String,String>{
    if relative.is_empty()||relative.len()>240||relative.chars().any(|c|c.is_control()||"\\:<>|?*\"".contains(c)){
        return Err("Invalid plugin path.".into());
    }
    let parts:Vec<_>=relative.split('/').collect();
    if parts.len()>12||parts.iter().any(|part|part.is_empty()||*part=="."||*part==".."||part.ends_with(['.',' '])){
        return Err("Invalid plugin path.".into());
    }
    let last=parts.last().ok_or("Invalid plugin path.")?.to_ascii_lowercase();
    if ![".js",".mjs",".json"].iter().any(|suffix|last.ends_with(*suffix)){return Err("Unsupported plugin file type.".into());}
    crate::appearance::checked_dir(config)?;
    let mut path=config.join("plugins");
    crate::appearance::checked_dir(&path)?;
    for (index,part) in parts.iter().enumerate(){
        let stem=part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        if matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")||
            (stem.starts_with("COM")||stem.starts_with("LPT"))&&stem[3..].chars().count()==1&&stem[3..].chars().all(|c|c.is_ascii_digit()||"¹²³".contains(c)){
            return Err("Reserved plugin path component.".into());
        }
        path.push(part);
        if index+1<parts.len(){crate::appearance::checked_dir(&path)?;}
    }
    crate::appearance::read_text(&path,LIMIT)?.ok_or("Plugin source is missing.".into())
}
#[tauri::command]
pub(crate) async fn plugin_read_source(app:tauri::AppHandle,relative:String)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let _guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Plugin transaction unavailable.")?;
        plugin_source(&config,&relative)
    }).await.map_err(|_|"Plugin reader failed.".to_owned())?
}

#[cfg(test)]
mod tests{

    use super::*;
    #[test]
    fn source_read_rejects_escape_and_oversize(){
        let dir=std::env::temp_dir().join(format!("updainium-plugin-read-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("plugins")).unwrap();
        fs::write(dir.join("plugins/example.js"),"export default {}").unwrap();
        assert_eq!(plugin_source(&dir,"example.js").unwrap(),"export default {}");
        for name in ["../example.js","/example.js","CON.js","test.txt","nested/../example.js"]{assert!(plugin_source(&dir,name).is_err());}
        fs::write(dir.join("plugins/large.js"),vec![b'x';LIMIT+1]).unwrap();
        assert!(plugin_source(&dir,"large.js").is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn local_plugin_import_is_bounded_and_no_clobber(){
        let dir=std::env::temp_dir().join(format!("updainium-plugin-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        for name in ["../bad.js","CON.js","test.json","nested/a.js","bad..js","a.JS"]{assert!(!valid_name(name),"{name}");}
        assert!(install(&dir,"example.js","export default {};").is_ok());
        assert!(install(&dir,"EXAMPLE.js","changed").is_err());
        assert!(install(&dir,"large.js",&"x".repeat(LIMIT+1)).is_err());
        assert_eq!(fs::read_to_string(dir.join("plugins/example.js")).unwrap(),"export default {};");
        assert_eq!(fs::read_dir(dir.join("plugins")).unwrap().count(),1);
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn linked_destination_is_rejected(){
        let dir=std::env::temp_dir().join(format!("updainium-plugin-link-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("outside")).unwrap();
        std::os::unix::fs::symlink(dir.join("outside"),dir.join("plugins")).unwrap();
        assert!(install(&dir,"test.js","export default {};").is_err());
        assert_eq!(fs::read_dir(dir.join("outside")).unwrap().count(),0);
        fs::remove_dir_all(dir).unwrap();
    }
}
