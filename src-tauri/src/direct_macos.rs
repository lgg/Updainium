//! Exact bundle discovery and ordinary user-confirmed uninstall. No interpolated AppleScript.
use std::{path::{Path,PathBuf},fs,time::{Duration,Instant},process::Command};
fn query(exe:&str,args:&[String],deadline:Instant)->Result<String,String>{
    crate::package_managers::query::run(Path::new(exe),args,deadline,false,None)
}
pub(crate) fn find_bundles(identifier:&str)->Result<Vec<PathBuf>,String>{
    crate::validate_identifier(identifier)?;
    let mut roots=vec![PathBuf::from("/Applications")];
    if let Some(home)=std::env::var_os("HOME"){roots.push(PathBuf::from(home).join("Applications"));}
    let deadline=Instant::now()+Duration::from_secs(15);
    let mut result=Vec::new();
    for root in roots{
        match fs::symlink_metadata(&root){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(e)=>return Err(e.to_string()),Ok(m) if m.is_dir()&&!m.file_type().is_symlink()=>{},_=>return Err("Unsupported Applications directory.".into())}
        let root=fs::canonicalize(root).map_err(|e|e.to_string())?;
        let raw=query("/usr/bin/mdfind",&["-0".into(),"-onlyin".into(),root.to_str().ok_or("Invalid Applications path.")?.into(),format!("kMDItemCFBundleIdentifier == '{identifier}'")],deadline)?;
        for value in raw.split('\0').filter(|v|!v.is_empty()){
            if result.len()>=100{return Err("Too many native bundle matches.".into());}
            let path=Path::new(value);
            if path.extension().and_then(|v|v.to_str())!=Some("app")||!path.starts_with(&root)||path.ancestors().skip(1).any(|p|p.extension().and_then(|v|v.to_str())==Some("app")){continue;}
            if fs::canonicalize(path).map_err(|e|e.to_string())?!=path{return Err("Linked or aliased bundle match.".into());}
            let (id,_,_)=crate::installed_inventory::bundle_evidence(path)?;
            if id==identifier&&!result.iter().any(|p:&PathBuf|p.as_path()==path){result.push(path.to_path_buf());}
        }
        // Direct children are also checked because the Spotlight index can be incomplete.
        let mut count=0usize;
        for entry in fs::read_dir(&root).map_err(|e|e.to_string())?{
            count+=1;if count>4096||Instant::now()>=deadline{return Err("Native application inventory exceeded its budget.".into());}
            let path=entry.map_err(|e|e.to_string())?.path();
            if path.extension().and_then(|v|v.to_str())!=Some("app"){continue;}
            let (id,_,_)=crate::installed_inventory::bundle_evidence(&path).map_err(|_|"Native bundle inventory is incomplete; exact identity cannot be guaranteed.")?;
            if id==identifier&&!result.contains(&path){if result.len()>=100{return Err("Too many native bundle matches.".into());}result.push(path);}
        }
    }
    result.sort();Ok(result)
}
fn confirmed_version(value:Option<&str>)->Result<Option<String>,String>{
    let value=value.filter(|v|!v.trim().is_empty()&&v.len()<=256&&!v.chars().any(char::is_control))
        .ok_or("The installed application or receipt reports no valid version; review its installation.")?;
    Ok(Some(value.to_owned()))
}
pub(crate) fn version(identifier:&str)->Result<Option<String>,String>{
    let paths=find_bundles(identifier)?;
    match paths.as_slice(){
        [path]=>{let (id,_,version)=crate::installed_inventory::bundle_evidence(path)?;if id!=identifier{return Err("Bundle identity changed.".into());}return confirmed_version(version.as_deref());},
        []=>{},
        _=>return Err("Multiple installed bundles share this identifier.".into()),
    }
    let deadline=Instant::now()+Duration::from_secs(15);
    let receipts=query("/usr/sbin/pkgutil",&["--pkgs".into()],deadline)?;
    if !receipts.lines().any(|id|id==identifier){return Ok(None);}
    let raw=query("/usr/sbin/pkgutil",&["--pkg-info-plist".into(),identifier.into()],deadline)?;
    let value=plist::Value::from_reader_xml(raw.as_bytes()).map_err(|_|"Invalid package receipt metadata.")?;
    let dict=value.as_dictionary().ok_or("Invalid package receipt.")?;
    if dict.get("pkgid").and_then(plist::Value::as_string)!=Some(identifier){return Err("Package receipt identity changed.".into());}
    confirmed_version(dict.get("pkg-version").and_then(plist::Value::as_string))
}
pub(crate) fn uninstall_plan(identifier:&str,expected_version:&str)->Result<(Command,bool,String),String>{
    use std::os::unix::fs::MetadataExt;
    let paths=find_bundles(identifier)?;
    let [path]=paths.as_slice()else{return Err("Uninstall requires exactly one supported installed application bundle.".into());};
    let evidence=crate::installed_inventory::bundle_evidence(path)?;
    if evidence.0!=identifier||find_bundles(identifier)?!=paths{return Err("Bundle identity changed before uninstall.".into());}
    let version=confirmed_version(evidence.2.as_deref())?.ok_or("Installed bundle version unavailable.")?;
    crate::tracked_authority::require_reviewed_version(&version,expected_version)?;
    if crate::installed_inventory::bundle_evidence(path)?!=evidence{return Err("Bundle evidence changed before uninstall.".into());}
    let metadata=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !metadata.is_dir()||metadata.file_type().is_symlink(){return Err("Unsafe bundle review path.".into());}
    let fingerprint=crate::tracked_authority::review_fingerprint(&serde_json::json!([
        "macos",identifier,path,evidence,metadata.dev(),metadata.ino(),metadata.mtime(),metadata.mtime_nsec(),metadata.ctime(),metadata.ctime_nsec()
    ]))?;
    // Pass the path as data, not executable AppleScript text.
    let script="on run argv\nset selectedApp to POSIX file (item 1 of argv)\ntell application \"Finder\" to delete selectedApp\nend run";
    let mut command=Command::new("/usr/bin/osascript");
    command.args(["-e",script,"--"]).arg(path);
    Ok((command,false,fingerprint))
}

#[cfg(test)]mod tests{use super::*;
#[test]fn present_bundle_or_receipt_without_version_is_unknown_not_empty_success(){
 for value in [None,Some(""),Some("  "),Some("1\n2")]{assert!(confirmed_version(value).is_err());}
 assert_eq!(confirmed_version(Some("4.0.0.9")).unwrap().as_deref(),Some("4.0.0.9"));
}}
