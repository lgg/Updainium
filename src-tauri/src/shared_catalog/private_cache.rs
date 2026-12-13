//! Device-only private catalog cache. Never serialized into settings or backup.
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::{Path,PathBuf}};
const MAX:usize=2*1024*1024;
#[derive(Serialize,Deserialize)]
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
    let path=dir.join(format!("{location}.cache"));
    match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Ok(_)=>{crate::check_regular_file(&path)?;fs::remove_file(path).map_err(|_|"Cannot revoke cached catalog.".into())},Err(_)=>Err("Cannot inspect cached catalog.".into())}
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
        let Some(location)=name.strip_suffix(".cache").filter(|v|hex(v))else{continue;};
        let record=read_record(&entry.path(),location)?;
        if record.scope==scope{matched.push(location.to_owned());}
    }
    for location in matched{remove(config,&location)?;}
    #[cfg(unix)]{fs::File::open(&dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush private catalog revocation.")?;}
    Ok(())
}
pub(super) fn write(config:&Path,record:&Stored)->Result<(),String>{
    if !valid(record){return Err("Invalid private catalog cache record.".into());}
    let dir=directory(config,true)?.ok_or("Private catalog cache unavailable.")?;
    let path=dir.join(format!("{}.cache",record.location));
    if path.exists(){crate::check_regular_file(&path)?;}
    else{
        let entries=fs::read_dir(&dir).map_err(|_|"Cannot inspect private catalog cache directory.")?.take(33).collect::<Result<Vec<_>,_>>().map_err(|_|"Cannot inspect private catalog cache directory.")?;
        if entries.len()>=32{return Err("Private catalog cache limit reached; remove unused subscriptions.".into());}
    }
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
