//! Bounded device-local CLI acceptance receipt. No URI or credentials on disk.
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::{Path,PathBuf},time::{Duration,Instant}};
const MAX:u64=4096;
const LIFETIME:u64=15_000;
const PREFIX:&str="delivery-";
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields,rename_all="camelCase")]
struct Receipt{schema:u8,id:String,digest:String,created:u64,status:String}
fn id_valid(id:&str)->bool{id.len()>=3&&id.len()<=96&&id.bytes().all(|b|b.is_ascii_digit()||b==b'-')}
fn dir(config:&Path,create:bool)->Result<PathBuf,String>{
    let path=config.join("cli-delivery");
    if create{
        fs::create_dir_all(config).map_err(|_|"Cannot create CLI delivery configuration.")?;
        let mut builder=fs::DirBuilder::new();
        #[cfg(unix)]{use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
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
    file.write_all(&serde_json::to_vec(row).map_err(|_|"Cannot encode CLI receipt.")?).and_then(|_|file.sync_all()).map_err(|_|"Cannot write CLI receipt.".into())
}
fn replace(path:&Path,row:&Receipt)->Result<(),String>{
    let stage=path.with_extension(format!("{}.pending",row.status));
    let result=(||{write_new(&stage,row)?;crate::external_store::replace_file(&stage,path).map_err(|_|"Cannot publish CLI receipt.".into())})();
    if result.is_err(){let _=fs::remove_file(stage);}result
}
fn prune(dir:&Path)->Result<(),String>{
    let now=crate::external_store::now_ms();
    let entries=fs::read_dir(dir).map_err(|_|"Cannot inspect CLI receipt directory.")?.take(257).collect::<Result<Vec<_>,_>>().map_err(|_|"Cannot inspect CLI receipt directory.")?;
    let mut count=entries.len();
    for entry in entries{
        let name=entry.file_name();let Some(name)=name.to_str()else{continue;};
        let Some(id)=name.strip_prefix(PREFIX).and_then(|name|name.strip_suffix(".json")).filter(|id|id_valid(id))else{continue;};
        if let Ok(row)=read(&entry.path(),id){if now.saturating_sub(row.created)>600_000&&fs::remove_file(entry.path()).is_ok(){count=count.saturating_sub(1);}}
    }
    if count>=128{return Err("CLI receipt directory is full. Review expired delivery records.".into());}Ok(())
}
pub struct Request{id:String,path:PathBuf}
impl Request{
    pub fn id(&self)->&str{&self.id}
    pub fn await_status(&self)->Result<&'static str,String>{
        let started=Instant::now();
        loop{
            let row=read(&self.path,&self.id)?;
            match row.status.as_str(){
                "accepted"=>{let _=fs::remove_file(&self.path);return Ok("accepted");},
                "rejected"=>{let _=fs::remove_file(&self.path);return Ok("rejected");},
                _=>(),
            }
            if started.elapsed()>=Duration::from_secs(8){return Ok("timeout");}
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
pub fn begin(uri:&str)->Result<Request,String>{
    let dir=dir(&crate::external_store::device_config_dir()?,true)?;
    begin_at(&dir,uri)
}
fn begin_at(dir:&Path,uri:&str)->Result<Request,String>{
    prune(dir)?;
    let id=format!("{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos());
    let path=path(dir,&id)?;
    let row=Receipt{schema:1,id:id.clone(),digest:crate::external_store::content_revision(uri),created:crate::external_store::now_ms(),status:"pending".into()};
    write_new(&path,&row)?;
    Ok(Request{id,path})
}
// Called under the GUI queue mutex, so replay cannot claim the same request twice.
pub(crate) fn claim(config:&Path,id:&str,uri:&str)->Result<(),String>{
    let path=path(&dir(config,false)?,id)?;
    let mut row=read(&path,id)?;
    let now=crate::external_store::now_ms();
    if row.status!="pending"||row.digest!=crate::external_store::content_revision(uri)||now<row.created||now-row.created>LIFETIME{return Err("CLI delivery expired, changed or already claimed.".into());}
    row.status="claimed".into();replace(&path,&row)
}
pub(crate) fn finish(config:&Path,id:&str,accepted:bool)->Result<(),String>{
    let path=path(&dir(config,false)?,id)?;
    let mut row=read(&path,id)?;
    if row.status!="claimed"{return Err("CLI delivery was not claimed.".into());}
    row.status=if accepted{"accepted"}else{"rejected"}.into();replace(&path,&row)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn receipt_is_bound_to_exact_uri_and_claim_is_not_replayed(){
        let config=std::env::temp_dir().join(format!("updainium-cli-receipt-{}-{}",std::process::id(),crate::external_store::now_ms()));
        let folder=dir(&config,true).unwrap();
        let uri="updainium://action/open";
        let request=begin_at(&folder,uri).unwrap();
        assert!(claim(&config,request.id(),"updainium://action/library").is_err());
        claim(&config,request.id(),uri).unwrap();
        assert!(claim(&config,request.id(),uri).is_err());
        finish(&config,request.id(),true).unwrap();
        assert_eq!(request.await_status().unwrap(),"accepted");
        assert!(claim(&config,request.id(),uri).is_err());
        let rejected=begin_at(&folder,uri).unwrap();claim(&config,rejected.id(),uri).unwrap();finish(&config,rejected.id(),false).unwrap();
        assert_eq!(rejected.await_status().unwrap(),"rejected");
        fs::remove_dir_all(config).unwrap();
    }
}
