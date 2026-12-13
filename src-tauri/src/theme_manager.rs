//! Local theme manager. Only bounded CSS files and the existing active-name marker.
use crate::appearance::{name_valid,css_valid,checked_dir,read_text,atomic};
use serde::Serialize;
use std::{fs,io::Write,path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering}};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;
const LIMIT:usize=128*1024;
const TOTAL:usize=1024*1024;
const COUNT:usize=32;
static NEXT:AtomicU64=AtomicU64::new(0);
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Theme {pub name:String,pub css:String,pub revision:String,pub valid:bool,pub descriptor:Option<crate::theme_package::Descriptor>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct ThemeState {pub active:Option<String>,pub themes:Vec<Theme>,pub warning:Option<String>}
fn directory(config:&Path,create:bool)->Result<PathBuf,String>{
    if create{fs::create_dir_all(config).map_err(|e|e.to_string())?;}
    checked_dir(config)?;
    let dir=config.join("themes");
    match fs::symlink_metadata(&dir){
        Ok(_)=>checked_dir(&dir)?,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>if create{fs::create_dir(&dir).map_err(|e|e.to_string())?;},
        Err(e)=>return Err(e.to_string()),
    }
    Ok(dir)
}
fn active(config:&Path)->Result<Option<String>,String>{
    Ok(read_text(&config.join("theme"),1024)?.map(|s|s.trim().to_owned()).filter(|s|!s.is_empty()))
}
fn revision(css:&str)->String{crate::external_store::content_revision(css)}
pub(crate) fn snapshot(config:&Path)->Result<ThemeState,String>{
    let dir=directory(config,false)?;
    let mut themes=Vec::new();let mut total=0usize;let mut names=std::collections::BTreeSet::new();
    if dir.exists(){
        for (index,entry) in fs::read_dir(&dir).map_err(|e|e.to_string())?.enumerate(){
            if index>=1024{return Err("Theme folder exceeds its entry limit.".into());}
            let entry=entry.map_err(|e|e.to_string())?;
            let Some(name)=entry.file_name().to_str().map(str::to_owned)else{continue;};
            if !name.to_ascii_lowercase().ends_with(".css"){continue;}
            if !name_valid(&name)||!names.insert(name.to_ascii_lowercase())||themes.len()>=COUNT{return Err("Invalid, duplicate or excessive local theme names.".into());}
            let css=read_text(&entry.path(),LIMIT)?.ok_or("Theme disappeared during review.")?;
            total+=css.len();if total>TOTAL{return Err("Theme collection exceeds 1 MiB.".into());}
            let parsed=crate::theme_package::stored_descriptor(&css);
            let descriptor=parsed.as_ref().ok().and_then(|d|d.as_ref());
            let valid=css_valid(&css)&&parsed.is_ok()&&descriptor.is_none_or(|d|crate::theme_package::filename(d)==name&&crate::theme_package::compatible(d,env!("CARGO_PKG_VERSION")));
            let descriptor=parsed.ok().flatten();
            themes.push(Theme{name,revision:revision(&css),valid,css,descriptor});
        }
    }
    themes.sort_by(|a,b|a.name.cmp(&b.name));
    let active=active(config)?;
    let warning=active.as_ref().filter(|name|!themes.iter().any(|row|&row.name==*name&&row.valid)).map(|_|"The active theme is missing or unsafe. Reset or select a valid theme.".into());
    Ok(ThemeState{active,themes,warning})
}
fn write_new(path:&Path,css:&str)->Result<(),String>{
    let dir=path.parent().ok_or("Invalid theme destination.")?;checked_dir(dir)?;
    let temporary=dir.join(format!(".theme-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temporary).map_err(|e|e.to_string())?;
    let result=file.write_all(css.as_bytes()).and_then(|_|file.sync_all());drop(file);
    // Linking the complete staged file is an atomic no-clobber publication.
    let result=result.and_then(|_|fs::hard_link(&temporary,path));
    let cleanup=fs::remove_file(&temporary);
    result.map_err(|e|format!("Cannot publish new theme: {e}"))?;
    cleanup.map_err(|e|format!("Theme saved, but temporary cleanup failed: {e}"))
}
pub(crate) fn install(config:&Path,name:&str,css:&str,expected:Option<&str>)->Result<ThemeState,String>{install_with_readback(config,name,css,expected,snapshot)}
fn install_with_readback(config:&Path,name:&str,css:&str,expected:Option<&str>,readback:impl FnOnce(&Path)->Result<ThemeState,String>)->Result<ThemeState,String>{
    if !name_valid(name)||!css_valid(css)||css.trim().is_empty(){return Err("Invalid or unsafe theme CSS.".into());}
    let dir=directory(config,true)?;
    let old=snapshot(config)?;
    let found=old.themes.iter().find(|row|row.name.eq_ignore_ascii_case(name));
    match (found,expected){
        (None,None)=>{if old.themes.len()>=COUNT{return Err("Theme limit reached.".into());}},
        (Some(row),Some(revision)) if row.name==name&&row.revision==revision=>{},
        _=>return Err("Theme already exists or changed; review before replacing.".into()),
    }
    let total:usize=old.themes.iter().filter(|row|row.name!=name).map(|row|row.css.len()).sum();
    if total+css.len()>TOTAL{return Err("Theme collection exceeds 1 MiB.".into());}
    let target=dir.join(name);
    if let Some(expected)=expected{
        if read_text(&target,LIMIT)?.as_deref().map(revision).as_deref()!=Some(expected){return Err("Theme changed during review.".into());}
        atomic(&target,css.as_bytes())?;
    }else{write_new(&target,css)?;}
    match readback(config).and_then(|state|if state.themes.iter().any(|row|row.name==name&&row.css==css&&row.valid){Ok(state)}else{Err("Theme readback did not match the reviewed CSS.".into())}){Ok(state)=>Ok(state),Err(error)=>{
        if read_text(&target,LIMIT).is_ok_and(|v|v.as_deref()==Some(css)){
            let restored=match found{Some(row)=>atomic(&target,row.css.as_bytes()),None=>fs::remove_file(&target).map_err(|e|e.to_string())};
            if restored.is_err(){return Err(format!("{error}; theme rollback failed. Review local files."));}
        }else{return Err(format!("{error}; theme state changed. Review local files."));}
        Err(error)
    }}
}
pub(crate) fn apply(config:&Path,name:Option<&str>,expected:Option<&str>)->Result<ThemeState,String>{
    fs::create_dir_all(config).map_err(|e|e.to_string())?;checked_dir(config)?;
    if let Some(name)=name{
        if !name_valid(name){return Err("Invalid theme name.".into());}
        let state=snapshot(config)?;
        let theme=state.themes.iter().find(|row|row.name==name&&row.valid).ok_or("Theme is unavailable or unsafe.")?;
        if expected!=Some(theme.revision.as_str()){return Err("Theme changed; preview again.".into());}
    }
    // Empty marker is the portable backup representation of the default theme.
    read_text(&config.join("theme"),1024)?;
    let marker=config.join("theme");let old=read_text(&marker,1024)?;
    atomic(&marker,name.unwrap_or("").as_bytes())?;
    match snapshot(config){
        Ok(state) if state.active.as_deref()==name&&name.is_none_or(|value|state.themes.iter().any(|row|row.name==value&&row.valid&&Some(row.revision.as_str())==expected))=>Ok(state),
        Err(error) if name.is_none()=>Ok(ThemeState{active:None,themes:vec![],warning:Some(error)}),
        _=>{if read_text(&marker,1024)?.as_deref()==Some(name.unwrap_or("")){match old{Some(data)=>atomic(&marker,data.as_bytes())?,None=>fs::remove_file(&marker).map_err(|e|e.to_string())?,}}return Err("Active theme changed during verification; refresh before retrying.".into());}
    }
}
fn uninstall(config:&Path,name:&str,expected:&str)->Result<ThemeState,String>{
    if !name_valid(name){return Err("Invalid theme name.".into());}
    let dir=directory(config,false)?;
    let state=snapshot(config)?;
    let row=state.themes.iter().find(|row|row.name==name&&row.revision==expected).ok_or("Theme changed; refresh before uninstalling.")?;
    let path=dir.join(name);
    if read_text(&path,LIMIT)?.as_deref()!=Some(row.css.as_str()){return Err("Theme changed during review.".into());}
    let was_active=state.active.as_deref()==Some(name);
    if was_active{apply(config,None,None)?;}
    if let Err(error)=fs::remove_file(&path){
        if was_active&&atomic(&config.join("theme"),name.as_bytes()).is_err(){return Err(format!("Theme removal failed: {error}. Active selection could not be restored."));}
        return Err(format!("Theme removal failed: {error}"));
    }
    snapshot(config)
}
pub(crate) async fn worker<T:Send+'static>(app:tauri::AppHandle,work:impl FnOnce(&Path)->Result<T,String>+Send+'static)->Result<T,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Theme configuration unavailable.")?;
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Appearance transaction unavailable.")?;
        fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
        work(&dir)
    }).await.map_err(|_|"Theme worker failed.".to_owned())?
}
#[derive(Serialize)]
pub(crate) struct ImportReview{name:String,css:String}
#[tauri::command]
pub(crate) async fn theme_pick_import(app:tauri::AppHandle)->Result<Option<ImportReview>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let Some(selected)=app.dialog().file().add_filter("CSS theme",&["css"]).blocking_pick_file()else{return Ok(None);};
        let path=selected.into_path().map_err(|e|e.to_string())?;
        let name=path.file_name().and_then(|v|v.to_str()).filter(|v|name_valid(v)).ok_or("Invalid CSS theme filename.")?.to_owned();
        let css=read_text(&path,LIMIT)?.ok_or("Selected theme no longer exists.")?;
        if !css_valid(&css)||css.trim().is_empty()||css.starts_with("/* UPDAINIUM_THEME_V1 "){return Err("Unsafe or managed theme CSS; use GitHub themes or restore a reviewed backup.".into());}
        Ok(Some(ImportReview{name,css}))
    }).await.map_err(|_|"Theme import worker failed.".to_owned())?
}
#[tauri::command]
pub(crate) async fn theme_state(app:tauri::AppHandle)->Result<ThemeState,String>{worker(app,snapshot).await}
#[tauri::command]
pub(crate) async fn theme_install_css(app:tauri::AppHandle,name:String,css:String,expected:Option<String>)->Result<ThemeState,String>{
    // Local import accepts CSS only. Managed remote replacements use their own verified path.
    if expected.is_some()||css.starts_with("/* UPDAINIUM_THEME_V1 "){return Err("Local import cannot overwrite a theme or create a managed package binding.".into());}
    worker(app,move|dir|install(dir,&name,&css,None)).await
}
#[tauri::command]
pub(crate) async fn theme_apply(app:tauri::AppHandle,name:Option<String>,expected:Option<String>)->Result<ThemeState,String>{
    worker(app,move|dir|apply(dir,name.as_deref(),expected.as_deref())).await
}
#[tauri::command]
pub(crate) async fn theme_uninstall(app:tauri::AppHandle,name:String,expected:String)->Result<ThemeState,String>{
    worker(app,move|dir|uninstall(dir,&name,&expected)).await
}
#[tauri::command]
pub(crate) async fn theme_custom_css(app:tauri::AppHandle)->Result<String,String>{
    worker(app,|dir|{let css=read_text(&dir.join("styles.css"),LIMIT)?.unwrap_or_default();if !css_valid(&css){return Err("Custom CSS contains unsupported resource loading or invalid syntax.".into());}Ok(css)}).await
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn failed_install_readback_rolls_back_without_resetting_active_theme(){
        let dir=std::env::temp_dir().join(format!("updainium-theme-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let original=":root{--up-bg:#112233;}";
        let state=install(&dir,"Example.css",original,None).unwrap();let rev=state.themes[0].revision.clone();
        apply(&dir,Some("Example.css"),Some(&rev)).unwrap();
        let updated=":root{--up-bg:#223344;}";
        assert!(install_with_readback(&dir,"Example.css",updated,Some(&rev),|path|{
            assert_eq!(fs::read_to_string(path.join("themes/Example.css")).unwrap(),updated);
            Err("simulated readback failure".into())
        }).is_err());
        let state=snapshot(&dir).unwrap();assert_eq!(state.themes[0].css,original);assert_eq!(state.active.as_deref(),Some("Example.css"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn local_theme_lifecycle_conflict_and_active_removal(){
        let dir=std::env::temp_dir().join(format!("updainium-theme-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let css=":root{--up-bg:#112233;}";
        let state=install(&dir,"Example.css",css,None).unwrap();
        let rev=state.themes[0].revision.clone();
        assert!(install(&dir,"example.css",css,None).is_err());
        assert!(install(&dir,"../escape.css",css,None).is_err());
        assert!(install(&dir,"unsafe.css","body{background:url(https://example.com)}",None).is_err());
        assert!(apply(&dir,Some("Example.css"),Some("wrong")).is_err());
        assert_eq!(apply(&dir,Some("Example.css"),Some(&rev)).unwrap().active.as_deref(),Some("Example.css"));
        assert_eq!(snapshot(&dir).unwrap().active.as_deref(),Some("Example.css"));
        assert!(uninstall(&dir,"Example.css","wrong").is_err());
        assert!(uninstall(&dir,"Example.css",&rev).unwrap().themes.is_empty());
        assert!(snapshot(&dir).unwrap().active.is_none());
        fs::remove_dir_all(dir).unwrap();
    }
}
