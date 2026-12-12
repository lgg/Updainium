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
        let Some(selected)=app.dialog().file().add_filter("Trusted JavaScript plugin",&["js"]).blocking_pick_file()else{return Ok(None);};
        let path=selected.into_path().map_err(|e|e.to_string())?;
        let name=path.file_name().and_then(|v|v.to_str()).filter(|v|valid_name(v)).ok_or("Invalid JavaScript plugin filename.")?;
        let script=crate::appearance::read_text(&path,LIMIT)?.ok_or("Selected plugin no longer exists.")?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let _guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Plugin transaction unavailable.")?;
        install(&config,name,&script).map(Some)
    }).await.map_err(|_|"Plugin import worker failed.".to_owned())?
}

#[cfg(test)]
mod tests{
    use super::*;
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
