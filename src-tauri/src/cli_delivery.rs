//! Bounded device-local CLI acceptance receipt. No URI or credentials on disk.
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::{Path,PathBuf},time::{Duration,Instant}};
const MAX:u64=4096;
const LIFETIME:u64=8_000;
const RETENTION:u64=600_000;
const PREFIX:&str="delivery-";
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Receipt{schema:u8,id:String,digest:String,created:u64,status:String}
fn id_valid(id:&str)->bool{id.len()>=3&&id.len()<=96&&id.bytes().all(|b|b.is_ascii_digit()||b==b'-')}
fn dir(config:&Path,create:bool)->Result<PathBuf,String>{
    let path=config.join("cli-delivery");
    if create{
        fs::create_dir_all(config).map_err(|_|"Cannot create CLI delivery configuration.")?;
        let builder=fs::DirBuilder::new();
        #[cfg(unix)] let builder={use std::os::unix::fs::DirBuilderExt;let mut builder=builder;builder.mode(0o700);builder};
        match builder.create(&path){Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>(),Err(_)=>return Err("Cannot create CLI delivery directory.".into())}
    }
    crate::cache_permissions::validate_directory(&path)?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        let meta=fs::symlink_metadata(&path).map_err(|_|"Cannot inspect CLI delivery directory.")?;
        if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0{return Err("CLI delivery directory is not owner-only.".into());}
    }
    Ok(path)
}
fn path(dir:&Path,id:&str)->Result<PathBuf,String>{if !id_valid(id){return Err("Invalid CLI delivery ID.".into());}Ok(dir.join(format!("{PREFIX}{id}.json")))}
fn read(path:&Path,id:&str)->Result<Receipt,String>{
    let file=crate::open_regular_file(path)?;
    let meta=file.metadata().map_err(|_|"Cannot inspect CLI receipt.")?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0||meta.nlink()!=1{return Err("Invalid CLI receipt ownership.".into());}
    }
    if meta.len()>MAX{return Err("CLI receipt is oversized.".into());}
    let mut bytes=Vec::new();file.take(MAX+1).read_to_end(&mut bytes).map_err(|_|"Cannot read CLI receipt.")?;
    if bytes.len() as u64>MAX{return Err("CLI receipt is oversized.".into());}
    let row:Receipt=serde_json::from_slice(&bytes).map_err(|_|"Invalid CLI receipt.")?;
    if row.schema!=1||row.id!=id||row.digest.len()!=64||!row.digest.bytes().all(|b|b.is_ascii_hexdigit())||row.created==0||!matches!(row.status.as_str(),"pending"|"claimed"|"accepted"|"rejected"){return Err("Invalid CLI receipt identity.".into());}
    Ok(row)
}
fn write_new(path:&Path,row:&Receipt)->Result<(),String>{
    let mut opts=fs::OpenOptions::new();opts.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;opts.mode(0o600);}
    let mut file=opts.open(path).map_err(|_|"Cannot create CLI receipt.")?;
    let result=(||{
        file.write_all(&serde_json::to_vec(row).map_err(|_|"Cannot encode CLI receipt.")?).and_then(|_|file.sync_all()).map_err(|_|"Cannot write CLI receipt.".to_owned())
    })();
    drop(file);
    // Only remove a file that this invocation successfully created.
    if result.is_err(){let _=fs::remove_file(path);}
    result
}
fn replace(path:&Path,row:&Receipt)->Result<(),String>{
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let stage=path.with_extension(format!("{}.{}-{}-{}.pending",row.status,std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    write_new(&stage,row)?;
    let result=crate::external_store::replace_file(&stage,path).map_err(|_|"Cannot publish CLI receipt.".to_owned());
    if result.is_err(){let _=fs::remove_file(stage);}
    result
}
fn stage_identity(name:&str)->Option<(&str,&str)>{
    let rest=name.strip_prefix(PREFIX)?.strip_suffix(".pending")?;
    let mut parts=rest.split('.');
    let id=parts.next().filter(|v|id_valid(v))?;
    let status=parts.next().filter(|v|matches!(*v,"claimed"|"accepted"|"rejected"))?;
    // Accept the old deterministic stage names as well as new unique stages.
    if let Some(nonce)=parts.next(){if !id_valid(nonce)||parts.next().is_some(){return None;}}
    Some((id,status))
}
fn prune(dir:&Path)->Result<(),String>{
    let now=crate::external_store::now_ms();
    let entries=fs::read_dir(dir).map_err(|_|"Cannot inspect CLI receipt directory.")?.take(257).collect::<Result<Vec<_>,_>>().map_err(|_|"Cannot inspect CLI receipt directory.")?;
    let mut count=entries.len();
    for entry in entries{
        let name=entry.file_name();let Some(name)=name.to_str()else{continue;};
        let receipt_id=name.strip_prefix(PREFIX).and_then(|name|name.strip_suffix(".json")).filter(|id|id_valid(id));
        let identity=receipt_id.map(|id|(id,None)).or_else(||stage_identity(name).map(|(id,status)|(id,Some(status))));
        let Some((id,stage_status))=identity else{continue;};
        // Valid old staging receipts cannot be published by a live request
        // after the retention window. Malformed/unknown files are preserved.
        if let Ok(row)=read(&entry.path(),id){
            if now.saturating_sub(row.created)>RETENTION&&stage_status.is_none_or(|status|status==row.status)&&fs::remove_file(entry.path()).is_ok(){count=count.saturating_sub(1);}
        }
    }
    if count>=128{return Err("CLI receipt directory is full. Review expired delivery records.".into());}Ok(())
}
pub struct Request{id:String,path:PathBuf,digest:String,created:u64}
impl Request{
    pub fn id(&self)->&str{&self.id}
    pub fn await_status(&self)->Result<&'static str,String>{
        let started=Instant::now();
        let budget=Duration::from_millis(LIFETIME.saturating_sub(crate::external_store::now_ms().saturating_sub(self.created)));
        loop{
            if let Ok(row)=read(&self.path,&self.id){
                if row.digest!=self.digest||row.created!=self.created{return Err("CLI receipt identity changed; delivery is uncertain.".into());}
                match row.status.as_str(){
                "accepted"=>{let _=fs::remove_file(&self.path);return Ok("accepted");},
                "rejected"=>{let _=fs::remove_file(&self.path);return Ok("rejected");},
                _=>(),
            }}
            if started.elapsed()>=budget{return Ok("timeout");}
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    /// Spawn failed before the GUI could receive the envelope. Remove only
    /// this request's still-pending record, never another owner's receipt.
    pub fn abandon(&self){
        if read(&self.path,&self.id).is_ok_and(|row|row.status=="pending"&&row.digest==self.digest&&row.created==self.created){let _=fs::remove_file(&self.path);}
    }
}
pub fn begin(uri:&str)->Result<Request,String>{
    let dir=dir(&crate::external_store::device_config_dir()?,true)?;
    begin_at(&dir,uri)
}
fn begin_at(dir:&Path,uri:&str)->Result<Request,String>{
    prune(dir)?;
    use std::sync::atomic::{AtomicU64,Ordering};
    static NEXT:AtomicU64=AtomicU64::new(0);
    let id=format!("{}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos(),NEXT.fetch_add(1,Ordering::Relaxed));
    let path=path(dir,&id)?;
    let row=Receipt{schema:1,id:id.clone(),digest:crate::external_store::content_revision(uri),created:crate::external_store::now_ms(),status:"pending".into()};
    write_new(&path,&row)?;
    Ok(Request{id,path,digest:row.digest,created:row.created})
}
// Called by the bounded receipt worker for the URI's queue lane; exact URI digest binds replays to that lane.
pub(crate) struct Claim{path:PathBuf,row:Receipt}
fn live(row:&Receipt,now:u64)->bool{now>=row.created&&now-row.created<=LIFETIME}
pub(crate) fn claim(config:&Path,id:&str,uri:&str)->Result<Claim,String>{
    let path=path(&dir(config,false)?,id)?;
    let mut row=read(&path,id)?;
    if row.status!="pending"||row.digest!=crate::external_store::content_revision(uri)||!live(&row,crate::external_store::now_ms()){return Err("CLI delivery expired, changed or already claimed.".into());}
    row.status="claimed".into();replace(&path,&row)?;
    Ok(Claim{path,row})
}
/// Return true only if the exact claimed request was admitted within its
/// original delivery window. A late admission becomes an explicit rejection.
pub(crate) fn finish(claim:Claim,accepted:bool)->Result<bool,String>{
    let mut row=read(&claim.path,&claim.row.id)?;
    if row.status!="claimed"||row.digest!=claim.row.digest||row.created!=claim.row.created{return Err("CLI delivery claim changed.".into());}
    let accepted=accepted&&live(&row,crate::external_store::now_ms());
    row.status=if accepted{"accepted"}else{"rejected"}.into();
    replace(&claim.path,&row)?;
    Ok(accepted)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn expired_receipt_cannot_be_claimed_and_owned_stages_are_pruned(){
        let config=std::env::temp_dir().join(format!("updainium-cli-expiry-{}-{}",std::process::id(),crate::external_store::now_ms()));
        let folder=dir(&config,true).unwrap();
        let uri="updainium://action/open";
        let request=begin_at(&folder,uri).unwrap();
        let mut row=read(&request.path,request.id()).unwrap();
        row.created=crate::external_store::now_ms()-RETENTION-1;
        replace(&request.path,&row).unwrap();
        assert!(claim(&config,request.id(),uri).is_err());
        row.status="claimed".into();
        let stage=request.path.with_extension("claimed.123-456-0.pending");
        write_new(&stage,&row).unwrap();
        let unknown=folder.join("unknown.pending");fs::write(&unknown,b"keep").unwrap();
        assert!(write_new(&unknown,&row).is_err());
        assert_eq!(fs::read(&unknown).unwrap(),b"keep");
        prune(&folder).unwrap();
        assert!(!request.path.exists());assert!(!stage.exists());assert!(unknown.exists());
        fs::remove_dir_all(config).unwrap();
    }
    #[test]fn receipt_is_bound_to_exact_uri_and_claim_is_not_replayed(){
        let config=std::env::temp_dir().join(format!("updainium-cli-receipt-{}-{}",std::process::id(),crate::external_store::now_ms()));
        let folder=dir(&config,true).unwrap();
        let uri="updainium://action/open";
        let request=begin_at(&folder,uri).unwrap();
        assert!(claim(&config,request.id(),"updainium://action/library").is_err());
        let claimed=claim(&config,request.id(),uri).unwrap();
        assert!(claim(&config,request.id(),uri).is_err());
        assert!(finish(claimed,true).unwrap());
        assert_eq!(request.await_status().unwrap(),"accepted");
        assert!(claim(&config,request.id(),uri).is_err());
        let rejected=begin_at(&folder,uri).unwrap();let claimed=claim(&config,rejected.id(),uri).unwrap();assert!(!finish(claimed,false).unwrap());
        assert_eq!(rejected.await_status().unwrap(),"rejected");
        fs::remove_dir_all(config).unwrap();
    }
    #[test]fn late_claim_and_changed_receipt_cannot_authorize_admission(){
        let config=std::env::temp_dir().join(format!("updainium-cli-claim-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        let folder=dir(&config,true).unwrap();let uri="updainium://action/open";
        let request=begin_at(&folder,uri).unwrap();
        let mut row=read(&request.path,request.id()).unwrap();
        row.created=crate::external_store::now_ms()-LIFETIME-1;row.status="claimed".into();
        replace(&request.path,&row).unwrap();
        let expired_claim=Claim{path:request.path.clone(),row:row.clone()};
        assert!(!finish(expired_claim,true).unwrap());
        assert_eq!(read(&request.path,request.id()).unwrap().status,"rejected");
        let next=begin_at(&folder,uri).unwrap();
        let claimed=claim(&config,next.id(),uri).unwrap();
        let mut row=read(&next.path,next.id()).unwrap();
        row.digest="f".repeat(64);replace(&next.path,&row).unwrap();
        assert!(finish(claimed,true).is_err());
        assert!(next.await_status().is_err());
        let abandoned=begin_at(&folder,uri).unwrap();abandoned.abandon();assert!(!abandoned.path.exists());
        fs::remove_dir_all(config).unwrap();
    }
}
