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
