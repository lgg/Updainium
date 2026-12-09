//! Explicit local trust for read-only native adapter executables.
use super::*;
use sha2::{Digest,Sha256};
use std::{fs,io::{Read,Write},path::PathBuf};
const MAX_MANIFEST:u64=16*1024;
const MAX_BINARY:u64=128*1024*1024;
const MAX_ADAPTERS:usize=16;

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Manifest{
    contract_version:u32,id:String,name:String,platform:String,executable:PathBuf,
    inventory:bool,search:bool,update_check:bool,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Registration{manifest:Manifest,fingerprint:String}
pub fn valid_id(id:&str)->bool{
    id.strip_prefix("ext-").is_some_and(|s|!s.is_empty()&&s.len()<=48&&s.as_bytes()[0].is_ascii_lowercase()&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'))
}
fn bounded(path:&Path,limit:u64)->Result<Vec<u8>,String>{
    let meta=fs::symlink_metadata(path).map_err(|_|"Cannot read local adapter file.")?;
    if !meta.file_type().is_file()||meta.len()>limit{return Err("Invalid local adapter file or size.".into());}
    let mut bytes=Vec::new();
    fs::File::open(path).map_err(|_|"Cannot open local adapter file.")?.take(limit+1).read_to_end(&mut bytes).map_err(|_|"Cannot read local adapter file.")?;
    if bytes.len() as u64>limit{return Err("Local adapter file exceeds its limit.".into());}
    Ok(bytes)
}
fn native_binary(bytes:&[u8])->bool{
    if cfg!(windows){bytes.starts_with(b"MZ")}
    else if cfg!(target_os="macos"){matches!(bytes.get(..4),Some([0xfe,0xed,0xfa,0xce]|[0xce,0xfa,0xed,0xfe]|[0xfe,0xed,0xfa,0xcf]|[0xcf,0xfa,0xed,0xfe]|[0xca,0xfe,0xba,0xbe]|[0xbe,0xba,0xfe,0xca]|[0xca,0xfe,0xba,0xbf]|[0xbf,0xba,0xfe,0xca]))}
    else{bytes.starts_with(b"\x7fELF")}
}
fn validate(m:&Manifest)->Result<(),String>{
    if m.contract_version!=CONTRACT_VERSION||!valid_id(&m.id)||m.platform!=std::env::consts::OS||
        m.name.trim().is_empty()||m.name.len()>100||m.name.chars().any(char::is_control)||
        !(m.inventory||m.search)||m.update_check&&!m.inventory||!m.executable.is_absolute(){
        return Err("Invalid or incompatible package adapter manifest.".into());
    }
    Ok(())
}
fn fingerprint(m:&Manifest)->Result<String,String>{
    validate(m)?;
    let metadata=fs::symlink_metadata(&m.executable).map_err(|_|"Cannot inspect adapter binary.")?;
    if !metadata.file_type().is_file()||metadata.len()>MAX_BINARY{return Err("Invalid local adapter binary or size.".into());}
    if fs::canonicalize(&m.executable).map_err(|_|"Cannot resolve adapter binary.")?!=m.executable{return Err("Adapter executable path changed.".into());}
    let mut file=fs::File::open(&m.executable).map_err(|_|"Cannot open adapter binary.")?;
    let mut header=[0u8;4];
    file.read_exact(&mut header).map_err(|_|"Invalid adapter binary header.")?;
    if !native_binary(&header){return Err("Only explicitly trusted native binaries are supported; scripts are not accepted.".into());}
    #[cfg(unix)]{
        use std::os::unix::fs::PermissionsExt;
        let mode=fs::metadata(&m.executable).map_err(|_|"Cannot inspect adapter binary.")?.permissions().mode();
        if mode&0o111==0||mode&0o6000!=0{return Err("Adapter must be executable without set-ID permissions.".into());}
    }
    let mut hash=Sha256::new();
    hash.update(serde_json::to_vec(m).map_err(|_|"Cannot encode adapter manifest.")?);
    hash.update([0]);hash.update(header);
    let mut total=4u64;
    let mut buf=[0u8;64*1024];
    loop{
        let n=file.read(&mut buf).map_err(|_|"Cannot read adapter binary.")?;
        if n==0{break;}
        total+=n as u64;
        if total>MAX_BINARY{return Err("Local adapter binary exceeds its limit.".into());}
        hash.update(&buf[..n]);
    }
    Ok(format!("{:x}",hash.finalize()))
}
fn preview(path:&Path)->Result<Registration,String>{
    let mut manifest:Manifest=serde_json::from_slice(&bounded(path,MAX_MANIFEST)?).map_err(|_|"Invalid package adapter manifest JSON.")?;
    validate(&manifest)?;
    manifest.executable=fs::canonicalize(&manifest.executable).map_err(|_|"Cannot locate adapter executable.")?;
    // The fingerprint covers the exact canonical executable and manifest.
    let fingerprint=fingerprint(&manifest)?;
    Ok(Registration{manifest,fingerprint})
}
fn registry(dir:&Path)->PathBuf{dir.join("package-adapter-trust")}
fn registry_exists(dir:&Path)->Result<bool,String>{
    match fs::symlink_metadata(registry(dir)){
        Ok(meta) if meta.file_type().is_dir()=>Ok(true),
        Ok(_)=>Err("Invalid local adapter trust directory.".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(_)=>Err("Cannot inspect local adapter trust directory.".into())
    }
}
fn record_path(dir:&Path,id:&str)->Result<PathBuf,String>{
    if !valid_id(id){return Err("Invalid external adapter identity.".into());}
    Ok(registry(dir).join(format!("{id}.json")))
}
fn load(dir:&Path,id:&str)->Result<Registration,String>{
    if !registry_exists(dir)?{return Err("External adapter has not been approved on this device.".into());}
    let row:Registration=serde_json::from_slice(&bounded(&record_path(dir,id)?,MAX_MANIFEST)?).map_err(|_|"Invalid local adapter trust record.")?;
    validate(&row.manifest)?;
    if row.manifest.id!=id||row.fingerprint.len()!=64||!row.fingerprint.bytes().all(|b|b.is_ascii_hexdigit()){
        return Err("Invalid local adapter trust record.".into());
    }
    Ok(row)
}
fn registered_ids(dir:&Path)->Result<Vec<String>,String>{
    if !registry_exists(dir)?{return Ok(vec![]);}
    let mut ids=Vec::new();
    for entry in fs::read_dir(registry(dir)).map_err(|_|"Cannot list local adapter trust records.")?{
        let entry=entry.map_err(|_|"Cannot list local adapter trust records.")?;
        let name=entry.file_name();
        let Some(id)=name.to_str().and_then(|n|n.strip_suffix(".json")).filter(|id|valid_id(id)) else{continue};
        ids.push(id.to_owned());
        if ids.len()>MAX_ADAPTERS{return Err("Too many registered external adapters.".into());}
    }
    ids.sort();
    Ok(ids)
}
pub fn discover(dir:&Path,enabled:&[String])->Result<Vec<ManagerInfo>,String>{
    Ok(registered_ids(dir)?.into_iter().map(|id|{
        let r=match load(dir,&id){
            Ok(row)=>row,
            Err(_)=>return ManagerInfo{id:id.clone(),name:format!("{id} (invalid approval)"),available:false,enabled:enabled.contains(&id),inventory:false,search:false,update_check:false,contract_version:CONTRACT_VERSION,external:true}
        };
        let m=r.manifest;
        // Discovery does not execute or hash large binaries. Trust is revalidated before every query.
        let available=m.executable.is_file();
        ManagerInfo{id:m.id.clone(),name:m.name,available,enabled:enabled.contains(&m.id),inventory:m.inventory,search:m.search,update_check:m.update_check,contract_version:m.contract_version,external:true}
    }).collect())
}
fn register(dir:&Path,path:&Path,reviewed:&str)->Result<(),String>{
    let row=preview(path)?;
    if row.fingerprint!=reviewed{return Err("Adapter changed after review. Inspect it again.".into());}
    if enabled_from_settings(dir)?.contains(&row.manifest.id){return Err("Disable this adapter identity before approving a new executable.".into());}
    if registered_ids(dir)?.len()>=MAX_ADAPTERS{return Err("External adapter limit reached.".into());}
    if !registry_exists(dir)?{
        let mut builder=fs::DirBuilder::new();
        #[cfg(unix)]{use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
        builder.create(registry(dir)).map_err(|_|"Cannot create local adapter trust directory.")?;
    }
    let mut options=fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let path=record_path(dir,&row.manifest.id)?;
    let data=serde_json::to_vec(&row).map_err(|_|"Cannot encode local adapter trust.")?;
    let mut file=options.open(&path).map_err(|_|"Adapter already exists or could not be approved. Remove the old trust record first.")?;
    if file.write_all(&data).and_then(|_|file.sync_all()).is_err(){
        drop(file);let _=fs::remove_file(path);return Err("Cannot persist local adapter approval.".into());
    }
    Ok(())
}
fn authorized(dir:&Path,enabled:&[String],id:&str)->Result<Registration,String>{
    if !enabled.iter().any(|v|v==id){return Err("Enable the package adapter on this device first.".into());}
    let r=load(dir,id)?;
    if fingerprint(&r.manifest)?!=r.fingerprint{return Err("Adapter executable changed. Remove approval and review the new binary.".into());}
    Ok(r)
}
fn execute(r:&Registration,action:&str,fields:&[&str])->Result<serde_json::Value,String>{
    let mut arguments=args(&["--updainium-contract","1",action]);arguments.extend(args(fields));
    let out=runner::run_isolated(&r.manifest.executable,&arguments,Duration::from_secs(60))?;
    let value:serde_json::Value=serde_json::from_str(&out).map_err(|_|"External adapter returned invalid JSON.")?;
    if value["contractVersion"].as_u64()!=Some(u64::from(CONTRACT_VERSION)){return Err("External adapter protocol version mismatch.".into());}
    Ok(value)
}
fn safe_version(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&
        value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-:~".contains(&b))&&
        !["ghp_","github_pat_","glpat-","gho_"].iter().any(|prefix|value.to_ascii_lowercase().contains(prefix))
}
fn rows(value:&serde_json::Value,manager:&str,limit:usize)->Result<Vec<InstalledPackage>,String>{
    let entries=value["items"].as_array().ok_or("Adapter response has no items array.")?;
    if entries.len()>limit{return Err("External adapter exceeded its result limit.".into());}
    let items:Vec<InstalledPackage>=serde_json::from_value(value["items"].clone()).map_err(|_|"External adapter returned invalid package records.")?;
    if items.iter().any(|row|row.identity.manager!=manager||!valid_identity(&row.identity)||!safe_version(&row.version)){
        return Err("External adapter returned an invalid package identity or version.".into());
    }
    normalize_rows(items,manager,limit)
}
pub fn inventory(dir:&Path,enabled:&[String],manager:&str)->Result<Vec<InstalledPackage>,String>{
    let r=authorized(dir,enabled,manager)?;
    if !r.manifest.inventory{return Err("External adapter does not support inventory.".into());}
    rows(&execute(&r,"inventory",&[])?,manager,20_000)
}
pub fn search(dir:&Path,enabled:&[String],manager:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    let term=validate_term(term)?;
    let r=authorized(dir,enabled,manager)?;
    if !r.manifest.search{return Err("External adapter does not support search.".into());}
    rows(&execute(&r,"search",&[&term])?,manager,500)
}
pub fn version(dir:&Path,enabled:&[String],manager:&str)->Result<String,String>{
    let r=authorized(dir,enabled,manager)?;
    let value=execute(&r,"version",&[])?;
    value["version"].as_str().filter(|v|safe_version(v)).map(str::to_owned).ok_or("External adapter returned an invalid version.".into())
}
pub fn check_update(dir:&Path,enabled:&[String],p:&PackageIdentity)->Result<UpdateCheck,String>{
    if !valid_identity(p){return Err("Invalid package identity.".into());}
    let r=authorized(dir,enabled,&p.manager)?;
    if !r.manifest.update_check{return Err("External adapter does not support update queries.".into());}
    let installed=rows(&execute(&r,"inventory",&[])?,&p.manager,20_000)?.into_iter().find(|row|row.identity==*p).ok_or("Exact installed identity was not established.")?.version;
    if fingerprint(&r.manifest)?!=r.fingerprint{return Err("Adapter executable changed during the query.".into());}
    let value=execute(&r,"check-update",&[&p.source,&p.scope,&p.id])?;
    if serde_json::from_value::<PackageIdentity>(value["identity"].clone()).ok().as_ref()!=Some(p)||
        value["installedVersion"].as_str()!=Some(installed.as_str()){
        return Err("External adapter returned mismatched installed identity or version.".into());
    }
    let state=match value["state"].as_str(){Some("available")=>"available",Some("current")=>"current",Some("unknown")=>"unknown",_=>return Err("Invalid external update state.".into())};
    let candidate=match value.get("candidateVersion"){None|Some(serde_json::Value::Null)=>None,Some(v)=>Some(v.as_str().filter(|s|safe_version(s)).ok_or("Invalid external candidate version.")?.to_owned())};
    Ok(UpdateCheck{state,installed_version:Some(installed),candidate_version:candidate})
}
pub fn actions(dir:&Path,enabled:&[String],p:&PackageIdentity)->Result<Vec<String>,String>{
    if !enabled.contains(&p.manager){return Ok(vec![]);}
    let r=load(dir,&p.manager)?;
    Ok(if r.manifest.update_check{vec!["check-update".into()]}else{vec![]})
}
#[tauri::command]
pub async fn package_adapter_preview(manifest_path:String)->Result<Registration,String>{
    tauri::async_runtime::spawn_blocking(move||preview(Path::new(&manifest_path))).await.map_err(|_|"Adapter review failed.")?
}
#[tauri::command]
pub async fn package_adapter_register(app:tauri::AppHandle,manifest_path:String,fingerprint:String)->Result<(),String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||register(&dir,Path::new(&manifest_path),&fingerprint)).await.map_err(|_|"Adapter approval failed.")?
}
#[tauri::command]
pub fn package_adapter_remove(app:tauri::AppHandle,id:String)->Result<(),String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    if enabled_from_settings(&dir)?.contains(&id){return Err("Disable the adapter before removing approval.".into());}
    if !registry_exists(&dir)?{return Err("Adapter trust record is unavailable.".into());}
    // Removing malformed records is allowed; they cannot authorize execution.
    fs::remove_file(record_path(&dir,&id)?).map_err(|_|"Cannot remove adapter approval.".into())
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn ids_and_protocol_rows(){
        assert!(valid_id("ext-example"));for id in ["ext-","ext-../x","winget","ext-A","ext--x"]{assert!(!valid_id(id));}
        let value=serde_json::json!({"items":[{"identity":{"manager":"ext-example","source":"local","scope":"user","id":"foo"},"version":"1.0"}]});
        assert_eq!(rows(&value,"ext-example",1).unwrap().len(),1);
        assert!(rows(&value,"ext-other",1).is_err());
        assert!(rows(&value,"ext-example",0).is_err());
        assert!(!safe_version("github_pat_secret"));
    }
    #[test]fn invalid_approval_does_not_hide_other_registered_ids(){
        let dir=runner::TempDir::new().unwrap();
        fs::create_dir(registry(dir.path())).unwrap();
        fs::write(record_path(dir.path(),"ext-broken").unwrap(),b"invalid").unwrap();
        let list=discover(dir.path(),&[]).unwrap();
        assert_eq!(list.len(),1);
        assert_eq!(list[0].id,"ext-broken");
        assert!(!list[0].available);
        assert!(authorized(dir.path(),&["ext-broken".into()],"ext-broken").is_err());
    }
    #[test]fn disabled_and_unregistered_never_execute(){
        let dir=runner::TempDir::new().unwrap();
        assert!(authorized(dir.path(),&[],"ext-example").is_err());
        assert!(authorized(dir.path(),&["ext-example".into()],"ext-example").is_err());
        assert!(record_path(dir.path(),"../x").is_err());
        assert!(!native_binary(b"#!/bin/sh"));
    }
}
