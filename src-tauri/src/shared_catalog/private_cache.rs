//! Device-only private catalog cache. Never serialized into settings or backup.
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{fs,io::{Read,Write},path::{Path,PathBuf}};
const MAX:usize=2*1024*1024;
#[derive(Clone,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stored{
    pub schema:u8,pub location:String,pub scope:String,pub key:String,pub body:String,pub etag:Option<String>,pub modified:Option<String>,
}
fn hex(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_hexdigit())}
fn directory(config:&Path,create:bool)->Result<Option<PathBuf>,String>{
    let dir=config.join("private-catalog-cache");
    if !dir.exists(){
        if !create{return Ok(None);}
        let builder=fs::DirBuilder::new();
        #[cfg(unix)] let builder={use std::os::unix::fs::DirBuilderExt;let mut builder=builder;builder.mode(0o700);builder};
        match builder.create(&dir){Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>(),Err(_)=>return Err("Cannot create protected catalog cache.".into())}
    }
    crate::cache_permissions::validate_directory(&dir)?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        let meta=fs::symlink_metadata(&dir).map_err(|_|"Cannot inspect private cache.")?;
        if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0{return Err("Private catalog cache directory is not owner-only.".into());}
    }
    Ok(Some(dir))
}
#[cfg(windows)]
fn crypt(input:&[u8],encrypt:bool)->Result<Vec<u8>,String>{
    #[repr(C)]struct Blob{len:u32,data:*mut u8}
    #[link(name="crypt32")]
    extern "system"{
        fn CryptProtectData(input:*const Blob,description:*const u16,entropy:*const Blob,reserved:*mut std::ffi::c_void,prompt:*mut std::ffi::c_void,flags:u32,output:*mut Blob)->i32;
        fn CryptUnprotectData(input:*const Blob,description:*mut *mut u16,entropy:*const Blob,reserved:*mut std::ffi::c_void,prompt:*mut std::ffi::c_void,flags:u32,output:*mut Blob)->i32;
    }
    #[link(name="kernel32")]
    extern "system"{fn LocalFree(value:*mut std::ffi::c_void)->*mut std::ffi::c_void;}
    let input=Blob{len:input.len().try_into().map_err(|_|"Private catalog cache is oversized.")?,data:input.as_ptr() as *mut u8};
    let mut output=Blob{len:0,data:std::ptr::null_mut()};
    let ok=unsafe{if encrypt{CryptProtectData(&input,std::ptr::null(),std::ptr::null(),std::ptr::null_mut(),std::ptr::null_mut(),1,&mut output)}else{CryptUnprotectData(&input,std::ptr::null_mut(),std::ptr::null(),std::ptr::null_mut(),std::ptr::null_mut(),1,&mut output)}};
    let result=if ok!=0&&!output.data.is_null()&&output.len as usize<=MAX{Ok(unsafe{std::slice::from_raw_parts(output.data,output.len as usize)}.to_vec())}else{Err("Windows user-bound catalog cache protection failed.".into())};
    if !output.data.is_null(){unsafe{LocalFree(output.data.cast());}}
    result
}
#[cfg(unix)]
fn crypt(input:&[u8],_:bool)->Result<Vec<u8>,String>{Ok(input.to_vec())}
#[cfg(not(any(windows,unix)))]
fn crypt(_: &[u8],_:bool)->Result<Vec<u8>,String>{Err("Protected private catalog cache is unavailable.".into())}
fn valid(record:&Stored)->bool{
    record.schema==1&&hex(&record.location)&&hex(&record.scope)&&hex(&record.key)&&record.body.len()<=super::LIMIT&&
      [&record.etag,&record.modified].iter().all(|value|value.as_ref().is_none_or(|v|v.len()<=4096&&reqwest::header::HeaderValue::from_str(v).is_ok()))&&
      serde_json::from_str::<serde_json::Value>(&record.body).is_ok_and(|v|v["format"]=="updainium-catalog"&&v["version"]==1)
}
pub(super) fn remove(config:&Path,location:&str)->Result<(),String>{
    if !hex(location){return Err("Invalid private catalog location.".into());}
    let Some(dir)=directory(config,false)?else{return Ok(());};
    for suffix in [".cache",".baseline-a.cache",".baseline-b.cache"]{
        let path=dir.join(format!("{location}{suffix}"));
        match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),Ok(_)=>{crate::check_regular_file(&path)?;fs::remove_file(path).map_err(|_|"Cannot revoke cached catalog.")?;},Err(_)=>return Err("Cannot inspect cached catalog.".into())}
    }
    #[cfg(unix)]{fs::File::open(&dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush private catalog revocation.")?;}
    Ok(())
}
pub(super) fn read(config:&Path,location:&str,scope:&str,key:&str)->Result<Option<Stored>,String>{
    if !hex(location)||!hex(scope)||!hex(key){return Err("Invalid private catalog cache identity.".into());}
    let Some(dir)=directory(config,false)?else{return Ok(None);};
    let path=dir.join(format!("{location}.cache"));
    match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Cannot inspect private catalog cache.".into()),Ok(_)=>()}
    let record=read_record(&path,location)?;
    if record.scope!=scope||record.key!=key{remove(config,location)?;return Ok(None);}
    Ok(Some(record))
}
fn read_record(path:&Path,location:&str)->Result<Stored,String>{
    let file=crate::open_regular_file(path)?;
    let meta=file.metadata().map_err(|_|"Cannot inspect private cache.")?;
    #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0||meta.nlink()!=1{return Err("Private catalog cache is not owner-only.".into());}}
    if meta.len()>MAX as u64{return Err("Private catalog cache is oversized.".into());}
    let mut bytes=Vec::new();file.take(MAX as u64+1).read_to_end(&mut bytes).map_err(|_|"Cannot read private catalog cache.")?;
    if bytes.len()>MAX{return Err("Private catalog cache is oversized.".into());}
    let record:Stored=serde_json::from_slice(&crypt(&bytes,false)?).map_err(|_|"Invalid private catalog cache.")?;
    if !valid(&record)||record.location!=location{return Err("Invalid private catalog cache identity.".into());}
    Ok(record)
}
/// Revocation of a credential is scope-wide, not just for the selected feed.
/// Never interpret an unknown name or malformed record as owned cache data.
pub(super) fn revoke_scope(config:&Path,scope:&str)->Result<(),String>{
    if !hex(scope){return Err("Invalid private catalog credential scope.".into());}
    let Some(dir)=directory(config,false)?else{return Ok(());};
    let entries=fs::read_dir(&dir).map_err(|_|"Cannot inspect private catalog cache directory.")?.take(129).collect::<Result<Vec<_>,_>>().map_err(|_|"Cannot inspect private catalog cache directory.")?;
    if entries.len()>128{return Err("Private catalog cache directory exceeds its review budget.".into());}
    let mut matched=Vec::new();
    for entry in entries{
        let name=entry.file_name();let Some(name)=name.to_str()else{continue;};
        let Some(location)=[".cache",".baseline-a.cache",".baseline-b.cache"].iter().find_map(|suffix|name.strip_suffix(*suffix).filter(|v|hex(v)))else{continue;};
        let record=read_record(&entry.path(),location)?;
        if record.scope==scope{matched.push(entry.path());}
    }
    for path in matched{crate::check_regular_file(&path)?;fs::remove_file(path).map_err(|_|"Cannot revoke private catalog cache.")?;}
    #[cfg(unix)]{fs::File::open(&dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush private catalog revocation.")?;}
    Ok(())
}
pub(super) fn write(config:&Path,record:&Stored)->Result<(),String>{
    if !valid(record){return Err("Invalid private catalog cache record.".into());}
    let dir=directory(config,true)?.ok_or("Private catalog cache unavailable.")?;
    let path=dir.join(format!("{}.cache",record.location));
    if !path.exists(){
        let entries=fs::read_dir(&dir).map_err(|_|"Cannot inspect private catalog cache directory.")?.take(129).collect::<Result<Vec<_>,_>>().map_err(|_|"Cannot inspect private catalog cache directory.")?;
        if entries.len()>128||entries.iter().filter(|e|e.file_name().to_str().and_then(|n|n.strip_suffix(".cache")).is_some_and(hex)).count()>=32{return Err("Private catalog cache limit reached; remove unused subscriptions.".into());}
    }
    write_record(&dir,&path,record)
}
pub(super) fn revision(body:&str)->String{format!("{:x}",Sha256::digest(body.as_bytes()))}
fn baseline_slots(dir:&Path,location:&str)->[PathBuf;2]{[dir.join(format!("{location}.baseline-a.cache")),dir.join(format!("{location}.baseline-b.cache"))]}
fn read_slot(path:&Path,location:&str)->Result<Option<Stored>,String>{
    match fs::symlink_metadata(path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(None),Err(_)=>Err("Cannot inspect catalog baseline.".into()),Ok(_)=>read_record(path,location).map(Some)}
}
pub(super) fn find_baseline(config:&Path,location:&str,scope:&str,expected:&str)->Result<Option<Stored>,String>{
    if !hex(location)||!hex(scope)||!hex(expected){return Err("Invalid private catalog baseline identity.".into());}
    let Some(dir)=directory(config,false)?else{return Ok(None);};
    for path in baseline_slots(&dir,location){
        if let Some(record)=read_slot(&path,location)?{
            if record.scope==scope&&revision(&record.body)==expected{return Ok(Some(record));}
        }
    }
    Ok(None)
}
#[cfg(test)]
pub(super) fn read_baseline(config:&Path,location:&str,scope:&str,expected:&str)->Result<Stored,String>{
    find_baseline(config,location,scope,expected)?.ok_or_else(||"Reviewed catalog baseline unavailable; reauthorize the subscription.".into())
}
/// Stage the new snapshot without overwriting the old committed revision.
/// The settings CAS is the commit point; an interrupted write leaves the old
/// slot readable. A later retry can reuse the uncommitted slot.
pub(super) fn stage_baseline(config:&Path,record:&Stored,old:Option<&str>)->Result<String,String>{
    if !valid(record)||old.is_some_and(|v|!hex(v)){return Err("Invalid private catalog baseline.".into());}
    let dir=directory(config,true)?.ok_or("Private catalog cache unavailable.")?;
    let slots=baseline_slots(&dir,&record.location);
    let next=revision(&record.body);
    let mut committed=None;
    let mut candidate=None;
    for (i,path) in slots.iter().enumerate(){
        if let Some(prior)=read_slot(path,&record.location)?{
            if prior.scope==record.scope&&Some(revision(&prior.body).as_str())==old{committed=Some(i);}
            if prior.scope==record.scope&&revision(&prior.body)==next{candidate=Some(i);}
        }
    }
    if old.is_some()&&committed.is_none(){return Err("Reviewed catalog baseline unavailable; reauthorize the subscription.".into());}
    if candidate.is_some(){return Ok(next);}
    let slot=if committed==Some(0){1}else{0};
    write_record(&dir,&slots[slot],record)?;
    Ok(next)
}
fn write_record(dir:&Path,path:&Path,record:&Stored)->Result<(),String>{
    if !valid(record){return Err("Invalid private catalog cache record.".into());}
    if path.exists(){crate::check_regular_file(path)?;}
    let bytes=crypt(&serde_json::to_vec(record).map_err(|_|"Cannot encode private catalog cache.")?,true)?;
    if bytes.len()>MAX{return Err("Private catalog cache is oversized.".into());}
    let stage=dir.join(format!(".stage-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos()));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&stage).map_err(|_|"Cannot stage private catalog cache.")?;
    let result=(||->Result<(),String>{
        file.write_all(&bytes).and_then(|_|file.sync_all()).map_err(|_|"Cannot persist private catalog cache.")?;drop(file);
        crate::external_store::replace_file(&stage,&path).map_err(|_|"Cannot publish private catalog cache.")?;
        #[cfg(unix)]{fs::File::open(&dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush private catalog cache.")?;}
        Ok(())
    })();
    if result.is_err(){let _=fs::remove_file(stage);}result
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn private_snapshot_is_scope_bound_and_removable(){
        let config=std::env::temp_dir().join(format!("updainium-private-cache-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&config).unwrap();
        let record=Stored{schema:1,location:"a".repeat(64),scope:"b".repeat(64),key:"c".repeat(64),body:r#"{"format":"updainium-catalog","version":1,"id":"private"}"#.into(),etag:Some("\"abc\"".into()),modified:None};
        write(&config,&record).unwrap();
        let loaded=read(&config,&record.location,&record.scope,&record.key).unwrap().unwrap();
        assert_eq!(loaded.body,record.body);assert_eq!(loaded.etag,record.etag);
        assert!(read(&config,&record.location,&"d".repeat(64),&record.key).unwrap().is_none());
        assert!(read(&config,&record.location,&record.scope,&record.key).unwrap().is_none());
        fs::remove_dir_all(config).unwrap();
    }
    #[test]fn baseline_survives_failed_settings_commit_and_preview_changes(){
        let config=std::env::temp_dir().join(format!("updainium-baseline-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&config).unwrap();
        let mut record=Stored{schema:1,location:"a".repeat(64),scope:"b".repeat(64),key:"c".repeat(64),body:r#"{"format":"updainium-catalog","version":1,"id":"a"}"#.into(),etag:None,modified:None};
        let a=stage_baseline(&config,&record,None).unwrap();
        record.body=r#"{"format":"updainium-catalog","version":1,"id":"b"}"#.into();
        write(&config,&record).unwrap(); // Standalone transport preview.
        assert_eq!(revision(&read_baseline(&config,&record.location,&record.scope,&a).unwrap().body),a);
        let b=stage_baseline(&config,&record,Some(&a)).unwrap(); // Simulated CAS failure.
        record.body=r#"{"format":"updainium-catalog","version":1,"id":"c"}"#.into();
        let c=stage_baseline(&config,&record,Some(&a)).unwrap();
        assert!(read_baseline(&config,&record.location,&record.scope,&a).is_ok());
        assert!(read_baseline(&config,&record.location,&record.scope,&b).is_err());
        assert_eq!(read_baseline(&config,&record.location,&record.scope,&c).unwrap().body,record.body);
        revoke_scope(&config,&record.scope).unwrap();
        assert!(read_baseline(&config,&record.location,&record.scope,&a).is_err());
        assert!(read_baseline(&config,&record.location,&record.scope,&c).is_err());
        fs::remove_dir_all(config).unwrap();
    }
    #[test]fn revocation_removes_every_matching_feed_but_not_other_credentials(){
        let config=std::env::temp_dir().join(format!("updainium-private-revoke-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&config).unwrap();
        let body=r#"{"format":"updainium-catalog","version":1,"id":"private"}"#;
        for (location,scope) in [("a","d"),("b","d"),("c","e")]{
            write(&config,&Stored{schema:1,location:location.repeat(64),scope:scope.repeat(64),key:"f".repeat(64),body:body.into(),etag:Some("\"abc\"".into()),modified:None}).unwrap();
        }
        let folder=directory(&config,false).unwrap().unwrap();
        fs::write(folder.join("unrelated.txt"),b"preserve").unwrap();
        revoke_scope(&config,&"d".repeat(64)).unwrap();
        for location in ["a","b"]{assert!(read(&config,&location.repeat(64),&"d".repeat(64),&"f".repeat(64)).unwrap().is_none());}
        assert_eq!(read(&config,&"c".repeat(64),&"e".repeat(64),&"f".repeat(64)).unwrap().unwrap().body,body);
        assert_eq!(fs::read(folder.join("unrelated.txt")).unwrap(),b"preserve");
        fs::remove_dir_all(config).unwrap();
    }
}
