//! Durable device-local native operation interlock. Never imported/exported.
use super::{actions::{Identity,Kind},adapters};
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::Path};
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
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct PendingReview {pub(super) record:PendingNative,pub(super) token:String}
fn valid(record:&PendingNative)->bool{
    let version=|v:&str|!v.is_empty()&&v.len()<=256&&v.trim()==v&&!v.chars().any(char::is_control);
    record.schema==1&&crate::external::valid_id(&record.attempt_id)&&crate::external::valid_id(&record.source_id)&&
        adapters::valid_identity(&record.identity)&&record.from.as_deref().is_none_or(version)&&record.to.as_deref().is_none_or(version)&&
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
    Ok(Some(PendingReview{record,token:crate::external_store::content_revision(&content)}))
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
       exact(&entry["from"],record.from.as_deref())&&exact(&entry["to"],record.to.as_deref())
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
pub(super) fn begin(dir:&Path,record:&PendingNative)->Result<String,String>{
    if !valid(record){return Err("Invalid native operation journal entry.".into());}
    let content=serde_json::to_string(record).map_err(|_|"Cannot encode native operation journal.")?;
    if content.len() as u64>MAX{return Err("Native operation journal exceeds its limit.".into());}
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(dir.join(NAME)).map_err(|_|"Cannot create native operation journal; review the pending operation first.")?;
    file.write_all(content.as_bytes()).and_then(|_|file.sync_all()).map_err(|_|"Cannot persist native operation journal.")?;
    drop(file);sync_directory(dir)?;
    Ok(crate::external_store::content_revision(&content))
}
pub(super) fn clear(dir:&Path,token:&str)->Result<(),String>{
    let pending=read(dir)?.ok_or("No pending native package operation.")?;
    if pending.token!=token{return Err("Native operation journal changed; review again.".into());}
    fs::remove_file(dir.join(NAME)).map_err(|_|"Cannot clear native operation journal.")?;
    sync_directory(dir)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn record()->PendingNative{PendingNative{schema:1,attempt_id:"attempt".into(),source_id:"app".into(),identity:Identity{manager:"apt".into(),id:"curl:amd64".into(),source:"apt".into(),scope:"system".into(),variant:None},kind:Kind::Update,from:Some("1".into()),to:Some("2".into())}}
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
