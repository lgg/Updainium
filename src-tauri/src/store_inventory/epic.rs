use super::{Candidate,local_directory,valid_text};
use std::path::{Component,Path,PathBuf};
use serde::Deserialize;

pub(super) fn manifest_name(name:&str)->bool{
    name.strip_suffix(".item").is_some_and(|v|!v.is_empty()&&v.len()<=128&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'))
}
#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Manifest{
    app_name:String,
    display_name:String,
    install_location:String,
    launch_executable:String,
    #[serde(rename="bIsIncompleteInstall")]
    b_is_incomplete_install:bool,
    app_version_string:Option<String>,
}
pub(super) fn candidate(raw:&str)->Result<Candidate,String>{
    // Deserialize only required fields; account and unrelated launcher metadata are not returned.
    let m:Manifest=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Epic manifest.")?;
    if m.b_is_incomplete_install||!valid_text(&m.display_name,256)||!valid_text(&m.install_location,4096)||!valid_text(&m.launch_executable,1024)||!valid_text(&m.app_name,128)||!m.app_name.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_'){
        return Err("Incomplete or invalid Epic application.".into());
    }
    let path=PathBuf::from(m.install_location);
    local_directory(&path)?;
    // Reject absolute paths, traversal, and Windows path aliases before joining.
    let relative=m.launch_executable.replace('\\',"/");
    if relative.contains(':')||relative.starts_with('/')||relative.split('/').any(|s|s.is_empty()||s=="."||s==".."){return Err("Invalid Epic executable path.".into());}
    let relative=Path::new(&relative);
    if !relative.components().all(|c|matches!(c,Component::Normal(_))){return Err("Invalid Epic executable path.".into());}
    let executable=path.join(relative);
    local_directory(executable.parent().ok_or("Missing Epic executable directory.")?)?;
    crate::check_regular_file(&executable)?;
    let build=m.app_version_string.filter(|v|valid_text(v,256));
    Ok(Candidate{product_id:m.app_name,name:m.display_name,path,build})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn invalid_and_incomplete_manifest_is_not_evidence(){
        assert!(manifest_name("abc-123.item"));assert!(!manifest_name("../abc.item"));
        assert!(candidate(r#"{"AppName":"Fixture","DisplayName":"Fixture","InstallLocation":"/tmp","LaunchExecutable":"../outside","bIsIncompleteInstall":false}"#).is_err());
        assert!(candidate(r#"{"AppName":"Fixture","DisplayName":"Fixture","InstallLocation":"/tmp","LaunchExecutable":"app","bIsIncompleteInstall":true}"#).is_err());
        assert!(candidate(r#"{"AppName":"Fixture","AppName":"Other","DisplayName":"Fixture","InstallLocation":"/tmp","LaunchExecutable":"app","bIsIncompleteInstall":false}"#).is_err());
    }
}
