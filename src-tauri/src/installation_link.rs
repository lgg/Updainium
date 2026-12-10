//! Explicit inspection of one selected existing installation. No ownership claim.
use serde::Serialize;
use std::{path::{Path,Component},fs};
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ExistingInstallation{path:String,identifier:Option<String>,version:Option<String>,kind:String,reason:Option<String>}
fn inspect(path:&Path)->Result<ExistingInstallation,String>{
    if !path.is_absolute()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Select an absolute existing path.".into());}
    if path.parent().is_none(){return Err("Select an app-specific path, not a filesystem root.".into());}
    #[cfg(windows)]
    crate::storage::fixed_drive(path)?;
    crate::store_inventory::validate_file_mount(path)?;
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev(){
        let meta=fs::symlink_metadata(ancestor).map_err(|e|e.to_string())?;
        if meta.file_type().is_symlink(){return Err("Linked paths are not eligible for installation identification.".into());}
        #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err("Reparse points are not eligible for installation identification.".into());}}
    }
    let metadata=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !metadata.is_file()&&!metadata.is_dir(){return Err("Select a regular file or directory.".into());}
    let path_text=path.to_str().ok_or("Selected path is not valid Unicode.")?.to_owned();
    let mut result=ExistingInstallation{path:path_text.clone(),identifier:None,version:None,kind:if metadata.is_dir(){"directory"}else{"file"}.into(),reason:Some("No exact native ownership and version evidence. Use an explicitly entered version for tracking only.".into())};
    #[cfg(windows)]
    if metadata.is_file(){
        if let Ok((id,version))=crate::installed_inventory::resolve_windows_path(path){
            if crate::get_installed_app_version_inner(id.clone(),None).ok().flatten().as_deref()==Some(version.as_str()){
                result.identifier=Some(id);result.version=Some(version);result.reason=None;
            }
        }
    }
    #[cfg(target_os="macos")]
    if metadata.is_file()||path.extension().is_some_and(|ext|ext=="app"){
        if let Ok((id,version,unique))=crate::installed_inventory::resolve_macos_path(path){
            if unique&&version.is_some(){result.identifier=Some(id);result.version=version;result.reason=None;}
            else if version.is_some(){result.version=version;result.reason=Some("The selected bundle version is known, but its native identity is not unique in the supported installation inventory. Track the observed version manually.".into());}
        }
    }
    #[cfg(target_os="linux")]
    if metadata.is_file(){
        if let Ok(id)=crate::identify_app_identifier_from_path_inner(path_text){
            if crate::validate_identifier(&id).is_ok(){
                if let Ok(Some(version))=crate::get_installed_app_version_inner(id.clone(),None){
                    if !version.trim().is_empty()&&version.len()<=256&&!version.chars().any(char::is_control){
                        result.identifier=Some(id);result.version=Some(version);result.reason=None;
                    }
                }
            }
        }
    }
    Ok(result)
}
#[tauri::command]
pub async fn inspect_existing_installation(path:String)->Result<ExistingInstallation,String>{
    tauri::async_runtime::spawn_blocking(move||inspect(Path::new(&path))).await.map_err(|_|"Installation inspection worker failed.".to_owned())?
}
#[cfg(test)]mod tests{use super::*;#[test]fn rejects_unscoped_or_relative_paths(){assert!(inspect(Path::new("relative/app")).is_err());assert!(inspect(Path::new("../app")).is_err());}}
