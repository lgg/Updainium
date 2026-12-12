//! Durable device-local native operation interlock. Never imported/exported.
use super::{actions::{Identity,Kind},adapters};
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::Path};
mod process_identity;
const NAME:&str="native-package-pending.json";
const MAX:u64=16*1024;
#[derive(Clone,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct PendingNative {
    pub(super) schema:u8,
    pub(super) attempt_id:String,
    pub(super) source_id:String,
    pub(super) identity:Identity,
    pub(super) kind:Kind,
    pub(super) from:Option<String>,
    pub(super) to:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) from_revision:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) to_revision:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    pub(super) process:Option<process_identity::Identity>,
    #[serde(default)]
    pub(super) exit_observed:bool,
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct PendingReview {pub(super) record:PendingNative,pub(super) token:String,pub(super) process_status:&'static str}
fn valid(record:&PendingNative)->bool{
    let version=|v:&str|!v.is_empty()&&v.len()<=256&&v.trim()==v&&!v.chars().any(char::is_control);
    matches!(record.schema,1|2)&&(!record.exit_observed||record.schema==2)&&record.process.as_ref().is_none_or(|p|record.schema==2&&p.pid>0&&!p.creation.is_empty()&&p.creation.len()<=128&&!p.creation.chars().any(char::is_control))&&crate::external::valid_id(&record.attempt_id)&&crate::external::valid_id(&record.source_id)&&
        adapters::valid_identity(&record.identity)&&record.from.as_deref().is_none_or(version)&&record.to.as_deref().is_none_or(version)&&
        match (&record.from_revision,&record.to_revision){(None,None)=>true,(Some(from),Some(to))=>record.schema==2&&record.kind==Kind::Update&&from!=to&&super::actions::valid_revision(&record.identity.manager,from)&&super::actions::valid_revision(&record.identity.manager,to),_=>false}&&
        match record.kind{Kind::Install=>record.from.is_none(),Kind::Update=>record.from.is_some()&&record.to.is_some(),Kind::Uninstall=>record.from.is_some()&&record.to.is_none()}
}
fn sync_directory(dir:&Path)->Result<(),String>{
    #[cfg(unix)] {fs::File::open(dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush the native operation journal.")?;}
    #[cfg(not(unix))] {let _=dir;}
    Ok(())
}
pub(super) fn read(dir:&Path)->Result<Option<PendingReview>,String>{
    let path=dir.join(NAME);
    match fs::symlink_metadata(&path){
        Ok(_)=>(),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err("Cannot inspect the native operation journal.".into()),
    }
    let file=crate::open_regular_file(&path).map_err(|_|"Native operation journal is not a safe regular file.")?;
    let metadata=file.metadata().map_err(|_|"Cannot inspect native operation journal.")?;
    #[cfg(unix)] {use std::os::unix::fs::MetadataExt;if metadata.nlink()!=1{return Err("Linked native operation journal is not supported.".into());}}
    if metadata.len()>MAX{return Err("Native operation journal exceeds its limit.".into());}
    let mut bytes=Vec::new();file.take(MAX+1).read_to_end(&mut bytes).map_err(|_|"Cannot read native operation journal.")?;
    if bytes.len() as u64>MAX{return Err("Native operation journal exceeds its limit.".into());}
    let content=String::from_utf8(bytes).map_err(|_|"Native operation journal is damaged.")?;
    let record:PendingNative=serde_json::from_str(&content).map_err(|_|"Native operation journal needs manual recovery; its format is damaged or unsupported.")?;
    if !valid(&record){return Err("Native operation journal is invalid.".into());}
    let process_status=if record.exit_observed{"exited"}else{process_identity::status(record.process.as_ref()).label()};
    Ok(Some(PendingReview{record,token:crate::external_store::content_revision(&content),process_status}))
}
pub(super) fn require_idle(dir:&Path)->Result<(),String>{
    if read(dir)?.is_some(){return Err("A previous native package operation needs review. Confirm that its installer has stopped before retrying.".into());}
    Ok(())
}
fn preserves_pending(record:&PendingNative,next:&serde_json::Value)->bool{
    let id=&record.identity;
    let Some(rows)=next["sources"].as_array()else{return false;};
    let mut sources=rows.iter().filter(|row|row["id"].as_str()==Some(record.source_id.as_str()));
    let Some(source)=sources.next()else{return false;};
    if sources.next().is_some()||serde_json::from_value::<Identity>(source["packageIdentity"].clone()).ok().as_ref()!=Some(id){return false;}
    let Some(history)=next["operationHistory"].as_array()else{return false;};
    let mut entries=history.iter().filter(|row|row["id"].as_str()==Some(record.attempt_id.as_str()));
    let Some(entry)=entries.next()else{return false;};
    let mut parts=vec![id.manager.as_str(),id.source.as_str(),id.id.as_str(),id.scope.as_str()];
    if let Some(variant)=id.variant.as_deref(){parts.push(variant);}
    let reference=parts.join(" / ");
    let exact=|value:&serde_json::Value,expected:Option<&str>|match expected{Some(v)=>value.as_str()==Some(v),None=>value.is_null()};
    entries.next().is_none()&&entry["sourceId"].as_str()==Some(record.source_id.as_str())&&entry["sourceRef"].as_str()==Some(reference.as_str())&&
       entry["operation"].as_str()==Some(record.kind.name())&&entry["outcome"]=="reconciliation-required"&&
       exact(&entry["from"],record.from.as_deref())&&exact(&entry["to"],record.to.as_deref())&&exact(&entry["fromRevision"],record.from_revision.as_deref())&&exact(&entry["toRevision"],record.to_revision.as_deref())
}
pub(super) fn guard_catalog_write(dir:&Path,next:&serde_json::Value)->Result<(),String>{
    let Some(pending)=read(dir)?else{return Ok(());};
    if !preserves_pending(&pending.record,next){return Err("A pending native operation requires reconciliation before changing or removing its catalog evidence.".into());}
    let current=crate::external_store::read_settings(dir)?.ok_or("Pending native operation catalog is unavailable.")?;
    let old:serde_json::Value=serde_json::from_str(&current).map_err(|_|"Pending native operation catalog is invalid.")?;
    let source=|root:&serde_json::Value|root["sources"].as_array().and_then(|rows|rows.iter().find(|row|row["id"].as_str()==Some(pending.record.source_id.as_str()))).cloned();
    let (Some(before),Some(after))=(source(&old),source(next))else{return Err("Pending native operation source is unavailable.".into());};
    for field in ["url","packageIdentity","nativeOptions","trackingOnly","updateAuthority","appIdentifier","portableDirectory","portableExecutable","installerDirectory","pinnedVersion","skippedVersion","skippedVersions"]{
        if before[field]!=after[field]{return Err("Reconcile the pending native operation before changing its execution preferences.".into());}
    }
    Ok(())
}
// Publish a complete, flushed file without replacing an unresolved operation.
// A crash before publication leaves only an uncommitted staging file.
#[cfg(target_os="linux")]
fn publish_new(from:&Path,to:&Path)->std::io::Result<()>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let from=CString::new(from.as_os_str().as_bytes())?;
    let to=CString::new(to.as_os_str().as_bytes())?;
    if unsafe{libc::renameat2(libc::AT_FDCWD,from.as_ptr(),libc::AT_FDCWD,to.as_ptr(),libc::RENAME_NOREPLACE)}==0{Ok(())}
    else{Err(std::io::Error::last_os_error())}
}
#[cfg(target_os="macos")]
fn publish_new(from:&Path,to:&Path)->std::io::Result<()>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let from=CString::new(from.as_os_str().as_bytes())?;
    let to=CString::new(to.as_os_str().as_bytes())?;
    extern "C"{fn renamex_np(from:*const libc::c_char,to:*const libc::c_char,flags:libc::c_uint)->libc::c_int;}
    const RENAME_EXCL:libc::c_uint=0x00000004;
    if unsafe{renamex_np(from.as_ptr(),to.as_ptr(),RENAME_EXCL)}==0{Ok(())}
    else{Err(std::io::Error::last_os_error())}
}
#[cfg(windows)]
fn publish_new(from:&Path,to:&Path)->std::io::Result<()>{
    use std::os::windows::ffi::OsStrExt;
    #[link(name="kernel32")]
    extern "system"{fn MoveFileExW(from:*const u16,to:*const u16,flags:u32)->i32;}
    let from:Vec<_>=from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to:Vec<_>=to.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),0x8)}!=0{Ok(())}
    else{Err(std::io::Error::last_os_error())}
}
#[cfg(not(any(target_os="linux",target_os="macos",windows)))]
fn publish_new(_: &Path,_: &Path)->std::io::Result<()>{
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported,"Atomic no-replace journal publication is unavailable."))
}
pub(super) fn begin(dir:&Path,record:&PendingNative)->Result<String,String>{
    if !valid(record){return Err("Invalid native operation journal entry.".into());}
    let content=serde_json::to_string(record).map_err(|_|"Cannot encode native operation journal.")?;
    if content.len() as u64>MAX{return Err("Native operation journal exceeds its limit.".into());}
    require_idle(dir)?;
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let stage=dir.join(format!(".native-package-stage-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&stage).map_err(|_|"Cannot stage native operation journal.")?;
    let written=file.write_all(content.as_bytes()).and_then(|_|file.sync_all());
    drop(file);
    if written.is_err(){let _=fs::remove_file(&stage);return Err("Cannot persist native operation journal stage.".into());}
    if publish_new(&stage,&dir.join(NAME)).is_err(){
        let _=fs::remove_file(&stage);
        return Err("Cannot publish native operation journal without replacing existing evidence.".into());
    }
    sync_directory(dir)?;
    Ok(crate::external_store::content_revision(&content))
}
pub(super) fn record_child(dir:&Path,token:&str,pid:u32)->Result<String,String>{
    update_process_evidence(dir,token,|record|{record.process=process_identity::capture(pid);record.exit_observed=false;})
}
/// Only called after a successful wait on the original owned child handle.
pub(super) fn record_exit(dir:&Path,token:&str)->Result<String,String>{
    update_process_evidence(dir,token,|record|record.exit_observed=true)
}
fn update_process_evidence(dir:&Path,token:&str,change:impl FnOnce(&mut PendingNative))->Result<String,String>{
    let pending=read(dir)?.ok_or("Native launch intent disappeared.")?;
    if pending.token!=token{return Err("Native launch intent changed.".into());}
    let mut record=pending.record;record.schema=2;
    change(&mut record);
    let content=serde_json::to_string(&record).map_err(|_|"Cannot encode native process evidence.")?;
    if !valid(&record)||content.len() as u64>MAX{return Err("Invalid native process evidence.".into());}
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let stage=dir.join(format!(".native-package-process-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&stage).map_err(|_|"Cannot stage native process evidence.")?;
    let result=(||->Result<(),String>{
        file.write_all(content.as_bytes()).and_then(|_|file.sync_all()).map_err(|_|"Cannot flush native process evidence.")?;
        drop(file);
        if read(dir)?.is_none_or(|row|row.token!=token){return Err("Native launch intent changed.".into());}
        crate::external_store::replace_file(&stage,&dir.join(NAME)).map_err(|_|"Cannot publish native process evidence.")?;
        sync_directory(dir)
    })();
    if result.is_err(){let _=fs::remove_file(&stage);}
    result?;
    Ok(crate::external_store::content_revision(&content))
}
pub(super) fn clear(dir:&Path,token:&str)->Result<(),String>{
    let pending=read(dir)?.ok_or("No pending native package operation.")?;
    if pending.token!=token{return Err("Native operation journal changed; review again.".into());}
    if pending.process_status=="running"{return Err("The original native manager process is still running; wait before reconciliation.".into());}
    fs::remove_file(dir.join(NAME)).map_err(|_|"Cannot clear native operation journal.")?;
    sync_directory(dir)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn record()->PendingNative{PendingNative{schema:1,attempt_id:"attempt".into(),source_id:"app".into(),identity:Identity{manager:"apt".into(),id:"curl:amd64".into(),source:"apt".into(),scope:"system".into(),variant:None},kind:Kind::Update,from:Some("1".into()),to:Some("2".into()),from_revision:None,to_revision:None,process:None,exit_observed:false}}
    #[test]fn catalog_cannot_erase_or_reassign_pending_native_evidence(){
        let pending=record();
        let data=serde_json::json!({"sources":[{"id":"app","packageIdentity":{"manager":"apt","id":"curl:amd64","source":"apt","scope":"system"}}],"operationHistory":[{"id":"attempt","sourceId":"app","sourceRef":"apt / apt / curl:amd64 / system","operation":"update","outcome":"reconciliation-required","from":"1","to":"2"}]});
        assert!(preserves_pending(&pending,&data));
        let mut next=data.clone();next["sources"]=serde_json::json!([]);assert!(!preserves_pending(&pending,&next));
        let mut next=data.clone();next["sources"][0]["packageIdentity"]["id"]="other:amd64".into();assert!(!preserves_pending(&pending,&next));
        let mut next=data.clone();next["operationHistory"][0]["outcome"]="completed".into();assert!(!preserves_pending(&pending,&next));
        let mut next=data.clone();next["operationHistory"][0]["to"]="3".into();assert!(!preserves_pending(&pending,&next));
        let mut next=data.clone();next["operationHistory"][0]["errorCode"]="conflict".into();assert!(preserves_pending(&pending,&next));
        let mut next=data;next["operationHistory"]=serde_json::json!([]);assert!(!preserves_pending(&pending,&next));
    }
    #[test]fn incomplete_stage_is_not_pending_and_publication_never_replaces(){
        let dir=std::env::temp_dir().join(format!("updainium-native-stage-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        let stage=dir.join(".native-package-stage-interrupted.tmp");
        fs::write(&stage,b"{partial").unwrap();
        assert!(require_idle(&dir).is_ok());
        let token=begin(&dir,&record()).unwrap();
        let original=fs::read(dir.join(NAME)).unwrap();
        assert!(publish_new(&stage,&dir.join(NAME)).is_err());
        assert_eq!(fs::read(dir.join(NAME)).unwrap(),original);
        assert!(stage.exists());
        clear(&dir,&token).unwrap();
        assert!(require_idle(&dir).is_ok());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn observed_exit_is_durable_and_requires_new_review_token(){
        let dir=std::env::temp_dir().join(format!("updainium-native-exit-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        let token=begin(&dir,&record()).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().process_status,"unknown");
        let exit=record_exit(&dir,&token).unwrap();
        assert_ne!(exit,token);
        let reopened=read(&dir).unwrap().unwrap();
        assert_eq!(reopened.process_status,"exited");
        assert!(reopened.record.exit_observed);
        assert!(clear(&dir,&token).is_err());
        assert!(record_exit(&dir,&token).is_err());
        clear(&dir,&exit).unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(any(windows,target_os="linux",target_os="macos"))]
    #[test]fn known_running_process_cannot_be_acknowledged(){
        let dir=std::env::temp_dir().join(format!("updainium-native-running-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        let token=begin(&dir,&record()).unwrap();
        let token=record_child(&dir,&token,std::process::id()).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().process_status,"running");
        assert!(clear(&dir,&token).is_err());
        assert!(require_idle(&dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn journal_survives_restart_and_requires_exact_review(){
        let dir=std::env::temp_dir().join(format!("updainium-native-journal-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        assert!(require_idle(&dir).is_ok());
        let pending=record();let token=begin(&dir,&pending).unwrap();
        assert_eq!(read(&dir).unwrap().unwrap().record,pending);
        assert!(require_idle(&dir).is_err());assert!(begin(&dir,&pending).is_err());assert!(clear(&dir,"stale").is_err());
        clear(&dir,&token).unwrap();assert!(require_idle(&dir).is_ok());
        fs::write(dir.join(NAME),b"{partial").unwrap();
        assert!(require_idle(&dir).is_err());assert!(clear(&dir,&token).is_err());assert!(begin(&dir,&pending).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
