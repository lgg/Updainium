//! Bounded device-local evidence for explicit startup mutations. Never a source of consent.
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::Path,sync::atomic::{AtomicU64,Ordering}};
const FILE:&str="startup-history.json";
const MAX:u64=512*1024;
const LIMIT:usize=200;
static NEXT:AtomicU64=AtomicU64::new(0);
#[derive(Clone,Debug,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Record{
    pub attempt:String,pub adapter:String,pub entry_id:String,pub action:String,pub before:String,
    pub after:String,pub at:u64,pub outcome:String,
}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal{version:u32,rows:Vec<Record>}
fn valid(row:&Record)->bool{
    crate::external::valid_id(&row.attempt)&&super::clean(&row.entry_id)&&super::ADAPTERS.iter().any(|a|a.id==row.adapter)&&
    matches!(row.action.as_str(),"enable"|"disable"|"start"|"stop"|"restart")&&
    super::clean(&row.before)&&super::clean(&row.after)&&row.at>0&&matches!(row.outcome.as_str(),"reconciliation-required"|"completed"|"reviewed")
}
fn read_raw(dir:&Path)->Result<Option<String>,String>{
    let path=dir.join(FILE);
    match fs::symlink_metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err("Cannot inspect startup history.".into()),Ok(_)=>{}
    }
    let mut file=crate::open_regular_file(&path)?;
    let meta=file.metadata().map_err(|_|"Cannot inspect startup history.")?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0||meta.nlink()!=1{return Err("Startup history is not a private user-owned file.".into());}
    }
    let mut raw=String::new();
    if meta.len()>MAX{return Err("Startup history exceeds its limit.".into());}
    (&mut file).take(MAX+1).read_to_string(&mut raw).map_err(|_|"Cannot read startup history.")?;
    let after=file.metadata().map_err(|_|"Cannot inspect startup history.")?;
    if raw.len() as u64!=meta.len()||after.len()!=meta.len()||meta.modified().map_err(|_|"Cannot inspect startup history revision.")?!=after.modified().map_err(|_|"Cannot inspect startup history revision.")?{
        return Err("Startup history changed while being read; refresh before retrying.".into());
    }
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if after.uid()!=meta.uid()||after.mode()!=meta.mode()||after.nlink()!=meta.nlink()||after.ctime()!=meta.ctime()||after.ctime_nsec()!=meta.ctime_nsec(){return Err("Startup history ownership or revision changed.".into());}
    }
    Ok(Some(raw))
}
fn parse(raw:Option<&str>)->Result<Journal,String>{
    let Some(raw)=raw else{return Ok(Journal{version:1,rows:vec![]});};
    let journal:Journal=serde_json::from_str(raw).map_err(|_|"Invalid startup history.")?;
    let mut ids=std::collections::HashSet::new();
    if journal.version!=1||journal.rows.len()>LIMIT||journal.rows.iter().any(|row|!valid(row)||!ids.insert(&row.attempt)){
        return Err("Invalid startup history.".into());
    }
    Ok(journal)
}
pub(super) fn read(dir:&Path)->Result<Vec<Record>,String>{Ok(parse(read_raw(dir)?.as_deref())?.rows)}
pub(super) fn pending_for(rows:&[Record],adapter:&str,id:&str)->bool{
    rows.iter().any(|row|row.outcome=="reconciliation-required"&&row.adapter==adapter&&
        (row.entry_id==id||adapter.starts_with("windows-")&&row.entry_id.to_lowercase()==id.to_lowercase()))
}
fn require_reconciled(rows:&[Record],adapter:&str,id:&str)->Result<(),String>{
    if pending_for(rows,adapter,id){return Err("A previous startup operation for this entry needs reconciliation. Inspect native state and acknowledge its history before retrying.".into());}
    Ok(())
}
fn write(dir:&Path,journal:&Journal,expected:Option<&str>)->Result<(),String>{
    if !super::safe_directory(dir){return Err("Startup history directory is unsafe or unavailable.".into());}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        let meta=fs::symlink_metadata(dir).map_err(|_|"Startup history directory unavailable.")?;
        if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0{return Err("Startup history directory is not safely user-owned.".into());}
    }
    let bytes=serde_json::to_vec(journal).map_err(|_|"Cannot encode startup history.")?;
    if bytes.len() as u64>MAX{return Err("Startup history exceeds its limit.".into());}
    let path=dir.join(FILE);
    let temp=dir.join(format!(".startup-history-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temp).map_err(|_|"Cannot stage startup history.")?;
    let result=(||->Result<(),String>{
        file.write_all(&bytes).and_then(|_|file.sync_all()).map_err(|_|"Cannot persist startup history.")?;
        drop(file);
        if read_raw(dir)?.as_deref()!=expected{return Err("Startup history changed; review before retrying.".into());}
        crate::external_store::replace_file(&temp,&path).map_err(|_|"Cannot publish startup history.")?;
        #[cfg(unix)]fs::File::open(dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot confirm startup history durability.")?;
        Ok(())
    })();
    if result.is_err(){let _=fs::remove_file(temp);}
    result
}
fn begin(dir:&Path,adapter:&str,id:&str,action:&str,before:&str,after:&str)->Result<String,String>{
    let raw=read_raw(dir)?;let mut journal=parse(raw.as_deref())?;
    require_reconciled(&journal.rows,adapter,id)?;
    let at=crate::external_store::now_ms();
    let attempt=format!("startup-{}-{at}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed));
    let record=Record{attempt:attempt.clone(),adapter:adapter.into(),entry_id:id.into(),action:action.into(),before:before.into(),after:after.into(),at,outcome:"reconciliation-required".into()};
    if !valid(&record)||journal.rows.iter().any(|row|row.attempt==attempt){return Err("Invalid startup attempt.".into());}
    if journal.rows.len()==LIMIT{
        // Keep unresolved evidence instead of evicting it for a new attempt.
        let index=journal.rows.iter().position(|row|row.outcome!="reconciliation-required").ok_or("Startup history is full of unresolved attempts; review its local evidence before continuing.")?;
        journal.rows.remove(index);
    }
    journal.rows.push(record);write(dir,&journal,raw.as_deref())?;Ok(attempt)
}
fn settle(dir:&Path,attempt:&str,outcome:&str)->Result<(),String>{
    if !matches!(outcome,"completed"|"reviewed"){return Err("Invalid startup history outcome.".into());}
    let raw=read_raw(dir)?;let mut journal=parse(raw.as_deref())?;
    let row=journal.rows.iter_mut().find(|row|row.attempt==attempt&&row.outcome=="reconciliation-required").ok_or("Startup attempt no longer matches its journal.")?;
    row.outcome=outcome.into();write(dir,&journal,raw.as_deref())
}
pub(super) fn perform<T>(dir:&Path,adapter:&str,id:&str,action:&str,before:&str,after:&str,work:impl FnOnce(&dyn Fn()->Result<(),String>)->Result<T,String>)->Result<T,String>{
    // Check journal integrity before review; publish uncertainty only at the
    // side-effect boundary, not for rejected or no-op reviews.
    require_reconciled(&read(dir)?,adapter,id)?;
    let attempt=std::cell::RefCell::new(None::<String>);
    let dispatch=||{
        if attempt.borrow().is_none(){
            let id=begin(dir,adapter,id,action,before,after)?;
            *attempt.borrow_mut()=Some(id);
        }
        Ok(())
    };
    let value=work(&dispatch)?;
    if let Some(id)=attempt.into_inner(){
        settle(dir,&id,"completed").map_err(|_|"Native change requires reconciliation; startup history completion could not be persisted.")?;
    }
    Ok(value)
}
pub(super) fn acknowledge(dir:&Path,attempt:&str)->Result<(),String>{settle(dir,attempt,"reviewed")}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn unresolved_windows_task_identity_is_case_insensitive(){
        let row=Record{attempt:"fixture".into(),adapter:"windows-tasks".into(),entry_id:"\\Folder\\Task".into(),action:"disable".into(),before:"enabled".into(),after:"disabled".into(),at:1,outcome:"reconciliation-required".into()};
        assert!(pending_for(&[row.clone()],"windows-tasks","\\folder\\task"));
        assert!(!pending_for(&[row.clone()],"windows-tasks","\\folder\\other"));
        assert!(!pending_for(&[row],"xdg","\\folder\\task"));
    }
    #[test]fn uncertain_attempt_survives_restart_and_corrupt_history_prevents_mutation(){
        let dir=std::env::temp_dir().join(format!("updainium-startup-history-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();let dir=fs::canonicalize(dir).unwrap();
        let failed=perform(&dir,"xdg","fixture.desktop","disable","enabled","disabled",|dispatch|{dispatch()?;Err::<(),_>("native error".into())});
        assert!(failed.is_err());assert_eq!(read(&dir).unwrap()[0].outcome,"reconciliation-required");
        let unresolved=read(&dir).unwrap()[0].clone();
        assert!(perform(&dir,"xdg","fixture.desktop","enable","disabled","enabled",|_|->Result<(),String>{panic!("unreconciled operation must prevent replay")}).is_err());
        assert_eq!(perform(&dir,"xdg","unrelated.desktop","enable","disabled","enabled",|_|Ok(42)).unwrap(),42);
        acknowledge(&dir,&unresolved.attempt).unwrap();
        assert_eq!(perform(&dir,"xdg","fixture.desktop","enable","disabled","enabled",|dispatch|{dispatch()?;Ok(42)}).unwrap(),42);
        for _ in 0..250{
            assert!(perform(&dir,"xdg","fixture.desktop","disable","enabled","disabled",|_|Err::<(),_>("stale review".into())).is_err());
        }
        assert_eq!(perform(&dir,"xdg","fixture.desktop","enable","enabled","enabled",|_|Ok(7)).unwrap(),7);
        let rows=read(&dir).unwrap();assert_eq!(rows.len(),2);assert_eq!(rows[1].outcome,"completed");
        assert_eq!(read(&dir).unwrap()[0].outcome,"reviewed");
        assert!(acknowledge(&dir,&rows[0].attempt).is_err());
        fs::write(dir.join(FILE),b"{broken").unwrap();
        assert!(perform(&dir,"xdg","fixture.desktop","enable","disabled","enabled",|_|->Result<(),String>{panic!("corrupt history must prevent native mutation")}).is_err());
        assert_eq!(fs::read(dir.join(FILE)).unwrap(),b"{broken");
        fs::remove_dir_all(dir).unwrap();
    }
}
