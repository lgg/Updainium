//! Verified, non-destructive Unix relocation. The destination is published only after
//! an exact copy has been checked; the old installation remains available for recovery.
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,HashSet},ffi::CString,fs,io::{Read,Write},os::{fd::AsRawFd,unix::{ffi::OsStrExt,fs::{DirBuilderExt,MetadataExt,OpenOptionsExt,PermissionsExt}}},path::{Path,PathBuf},time::{Duration,Instant,SystemTime,UNIX_EPOCH}};
const MAX_ENTRIES:usize=100_000;
const MAX_BYTES:u64=128*1024*1024*1024;
const MAX_PLAN:u64=32*1024*1024;
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
struct Entry{path:String,directory:bool,mode:u32,bytes:u64,digest:Option<String>}
#[derive(Debug,PartialEq,Eq,Serialize,Deserialize)]
struct Plan{schema:u32,source:String,destination:String,source_url:String,marker:String,store:String,source_digest:String,target_digest:String,entries:Vec<Entry>}
fn check(deadline:Instant)->Result<(),String>{if Instant::now()>=deadline{Err("Relocation time budget exceeded; original files retained.".into())}else{Ok(())}}
fn hash(raw:&[u8])->String{format!("{:x}",Sha256::digest(raw))}
fn text(p:&Path)->Result<&str,String>{p.to_str().ok_or("Non-UTF-8 relocation path.".into())}
fn absent(p:&Path)->Result<bool,String>{match fs::symlink_metadata(p){Ok(_)=>Ok(false),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(true),Err(e)=>Err(e.to_string())}}
fn meta(path:&Path,dev:u64)->Result<fs::Metadata,String>{
    let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if m.dev()!=dev||m.uid()!=unsafe{libc::geteuid()}||m.file_type().is_symlink()||m.mode()&0o7022!=0||(!m.is_dir()&&(!m.is_file()||m.nlink()!=1)){
        return Err("Linked, shared, special or mounted relocation data is protected.".into());
    }
    Ok(m)
}
fn no_extra_metadata(file:&fs::File,m:&fs::Metadata)->Result<(),String>{
    let observed=file.metadata().map_err(|e|e.to_string())?;
    if observed.dev()!=m.dev()||observed.ino()!=m.ino()||observed.mode()!=m.mode()||observed.uid()!=m.uid(){return Err("Relocation path changed during inspection.".into());}
    #[cfg(target_os="linux")]
    let attributes=unsafe{libc::flistxattr(file.as_raw_fd(),std::ptr::null_mut(),0)};
    #[cfg(target_os="macos")]
    let attributes=unsafe{libc::flistxattr(file.as_raw_fd(),std::ptr::null_mut(),0,0)};
    if attributes!=0{return Err("Extended metadata is present or cannot be verified; relocation is not safe.".into());}
    #[cfg(target_os="macos")]
    {
        // Darwin acl_get_fd_np returns ENOENT on a valid descriptor without an extended ACL.
        extern "C"{fn acl_get_fd_np(fd:libc::c_int,kind:libc::c_uint)->*mut libc::c_void;fn acl_free(acl:*mut libc::c_void)->libc::c_int;}
        let acl=unsafe{acl_get_fd_np(file.as_raw_fd(),0x100)};
        if !acl.is_null(){unsafe{acl_free(acl)};return Err("Extended ACL is present; relocation is protected.".into());}
        if std::io::Error::last_os_error().raw_os_error()!=Some(libc::ENOENT){return Err("ACL state could not be verified.".into());}
        let mut st=std::mem::MaybeUninit::<libc::stat>::uninit();
        if unsafe{libc::fstat(file.as_raw_fd(),st.as_mut_ptr())}!=0||unsafe{st.assume_init()}.st_flags!=0{return Err("Native file flags are present or unknown.".into());}
    }
    Ok(())
}
fn directory(path:&Path,dev:u64)->Result<(),String>{
    let m=meta(path,dev)?;
    if !m.is_dir()||m.mode()&0o700!=0o700{return Err("An owner-writable directory is required.".into());}
    let file=fs::File::open(path).map_err(|e|e.to_string())?;no_extra_metadata(&file,&m)
}
fn read_bounded(path:&Path,dev:u64,limit:u64)->Result<Vec<u8>,String>{
    let m=meta(path,dev)?;if !m.is_file()||m.len()>limit{return Err("Invalid relocation record.".into());}
    let file=crate::open_regular_file(path)?;no_extra_metadata(&file,&m)?;
    let mut bytes=vec![];file.take(limit+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len() as u64!=m.len(){return Err("Relocation record changed.".into());}Ok(bytes)
}
fn names(path:&Path,limit:usize)->Result<HashSet<String>,String>{
    let mut out=HashSet::new();
    for item in fs::read_dir(path).map_err(|e|e.to_string())?{
        if out.len()>=limit{return Err("Relocation directory exceeds inventory limit.".into());}
        let name=item.map_err(|e|e.to_string())?.file_name().into_string().map_err(|_|"Invalid relocation name.")?;
        out.insert(name);
    }Ok(out)
}
fn safe_relative(path:&Path)->Result<String,String>{
    let raw=text(path)?;
    if raw.is_empty()||raw.len()>4096||raw.split('/').count()>128||raw.chars().any(char::is_control)||
       path.components().any(|c|!matches!(c,std::path::Component::Normal(_))){return Err("Unsafe relocation relative path.".into());}Ok(raw.into())
}
fn inspect(path:&Path,root:&Path,dev:u64,deadline:Instant)->Result<Entry,String>{
    check(deadline)?;
    let relative=safe_relative(path.strip_prefix(root).map_err(|_|"Invalid relative path.")?)?;
    let m=meta(path,dev)?;
    let mode=m.mode()&0o777;
    if m.is_dir(){directory(path,dev)?;return Ok(Entry{path:relative,directory:true,mode,bytes:0,digest:None});}
    let mut f=crate::open_regular_file(path)?;no_extra_metadata(&f,&m)?;
    let mut buf=[0u8;65536];let mut bytes=0u64;let mut sha=Sha256::new();
    loop{check(deadline)?;let n=f.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;if bytes>m.len()||bytes>MAX_BYTES{return Err("Relocation file changed or exceeds budget.".into());}sha.update(&buf[..n]);}
    let after=meta(path,dev)?;
    if bytes!=m.len()||after.ino()!=m.ino()||after.len()!=m.len()||after.mtime()!=m.mtime()||after.mtime_nsec()!=m.mtime_nsec()||after.mode()!=m.mode(){return Err("Relocation source changed.".into());}
    Ok(Entry{path:relative,directory:false,mode,bytes,digest:Some(format!("{:x}",sha.finalize()))})
}
fn inventory(root:&Path,store:&str,dev:u64,deadline:Instant)->Result<Vec<Entry>,String>{
    directory(root,dev)?;
    let folder=root.join(store);
    if absent(&folder)?{return Ok(vec![]);}
    let mut pending=vec![folder.clone()];let mut out=vec![];let mut total=0u64;
    while let Some(path)=pending.pop(){
        if out.len()>=MAX_ENTRIES{return Err("Relocation entry budget exceeded.".into());}
        let entry=inspect(&path,root,dev,deadline)?;
        total=total.checked_add(entry.bytes).filter(|n|*n<=MAX_BYTES).ok_or("Relocation size budget exceeded.")?;
        if entry.directory{
            for item in fs::read_dir(&path).map_err(|e|e.to_string())?{
                check(deadline)?;
                let item=item.map_err(|e|e.to_string())?;
                if path==folder&&item.file_name()=="lock"{
                    let lock=meta(&item.path(),dev)?;
                    if !lock.is_file()||lock.len()>4096{return Err("Unsafe managed operation lock.".into());}
                    continue;
                }
                if pending.len()+out.len()>=MAX_ENTRIES{return Err("Relocation inventory budget exceeded.".into());}
                pending.push(item.path());
            }
        }
        out.push(entry);
    }
    out.sort_by(|a,b|a.path.cmp(&b.path));Ok(out)
}
fn source_entries(root:&Path,marker:&str,store:&str,allowed:&HashSet<String>,dev:u64,deadline:Instant)->Result<Vec<Entry>,String>{
    if names(root,3)?!=HashSet::from([marker.to_owned(),store.to_owned()]){return Err("Additional user data or recovery metadata exists; no files moved.".into());}
    let mut found=names(&root.join(store),allowed.len()+2)?;found.remove("lock");
    if &found!=allowed{return Err("Unknown or missing package data prevents relocation.".into());}
    inventory(root,store,dev,deadline)
}
fn subset(actual:&[Entry],expected:&[Entry])->bool{
    let planned:BTreeMap<_,_>=expected.iter().map(|e|(&e.path,e)).collect();
    actual.iter().all(|e|planned.get(&e.path).is_some_and(|p|*p==e))
}
fn write_new(path:&Path,raw:&[u8])->Result<(),String>{
    let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|e|e.to_string())?;
    f.write_all(raw).and_then(|_|f.sync_all()).map_err(|e|e.to_string())
}
fn sync_dir(path:&Path)->Result<(),String>{fs::File::open(path).and_then(|f|f.sync_all()).map_err(|e|e.to_string())}
fn mkdir(path:&Path,mode:u32,dev:u64)->Result<(),String>{
    if absent(path)?{fs::DirBuilder::new().mode(mode).create(path).map_err(|e|e.to_string())?;fs::set_permissions(path,fs::Permissions::from_mode(mode)).map_err(|e|e.to_string())?;}
    directory(path,dev)
}
fn publish(from:&Path,to:&Path)->Result<(),String>{
    let from=CString::new(from.as_os_str().as_bytes()).map_err(|_|"Invalid stage path.")?;
    let to=CString::new(to.as_os_str().as_bytes()).map_err(|_|"Invalid destination path.")?;
    #[cfg(target_os="linux")]
    let result=unsafe{libc::syscall(libc::SYS_renameat2,libc::AT_FDCWD,from.as_ptr(),libc::AT_FDCWD,to.as_ptr(),libc::RENAME_NOREPLACE)};
    #[cfg(target_os="macos")]
    let result=unsafe{libc::renamex_np(from.as_ptr(),to.as_ptr(),libc::RENAME_EXCL)};
    if result!=0{return Err(format!("Exclusive relocation publication failed: {}",std::io::Error::last_os_error()));}Ok(())
}
fn free_bytes(path:&Path)->Result<u64,String>{
    let path=CString::new(path.as_os_str().as_bytes()).map_err(|_|"Invalid destination path.")?;
    let mut result=std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe{libc::statvfs(path.as_ptr(),result.as_mut_ptr())}!=0{return Err("Destination free space unavailable.".into());}
    let v=unsafe{result.assume_init()};Ok((v.f_bavail as u64).saturating_mul(v.f_frsize as u64))
}
fn copy_file(source:&Path,target:&Path,scratch:&Path,e:&Entry,dev:u64,deadline:Instant)->Result<(),String>{
    let m=meta(source,dev)?;
    let mut input=crate::open_regular_file(source)?;no_extra_metadata(&input,&m)?;
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
    let tmp=scratch.join(format!("copy-{}-{nonce}",std::process::id()));
    let mut output=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{
        let mut buf=[0u8;65536];let mut bytes=0u64;let mut sha=Sha256::new();
        loop{check(deadline)?;let n=input.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;if bytes>e.bytes{return Err("Relocation file changed.".into());}sha.update(&buf[..n]);output.write_all(&buf[..n]).map_err(|e|e.to_string())?;}
        if bytes!=e.bytes||e.digest.as_deref()!=Some(format!("{:x}",sha.finalize()).as_str()){return Err("Relocation copy digest mismatch.".into());}
        output.set_permissions(fs::Permissions::from_mode(e.mode)).map_err(|e|e.to_string())?;
        if let Ok(modified)=m.modified(){output.set_times(fs::FileTimes::new().set_modified(modified)).map_err(|e|e.to_string())?;}
        output.sync_all().map_err(|e|e.to_string())?;drop(output);
        publish(&tmp,target)?;sync_dir(target.parent().ok_or("Missing destination parent.")?)
    })();
    // Incomplete scratch files remain in the protected stage; retries only consume
    // completely verified payload files, not scratch contents.
    result
}
pub(super) fn relocate(root:&Path,destination:&str,url:&str,marker:&str,store:&str,target_manifest:&[u8],allowed:&HashSet<String>,deadline:Instant,verify:impl Fn()->Result<(),String>,verify_target:impl Fn(&Path)->Result<(),String>)->Result<PathBuf,String>{
    #[cfg(target_os="linux")]
    let dest=super::appimage::directory(destination,false)?;
    #[cfg(target_os="macos")]
    let dest=super::unix_archive::directory(destination,false)?;
    relocate_verified(root,&dest,url,marker,store,target_manifest,allowed,deadline,verify,verify_target)
}
fn relocate_verified(root:&Path,dest:&Path,url:&str,marker:&str,store:&str,target_manifest:&[u8],allowed:&HashSet<String>,deadline:Instant,verify:impl Fn()->Result<(),String>,verify_target:impl Fn(&Path)->Result<(),String>)->Result<PathBuf,String>{
    let dest=dest.to_path_buf();
    let parent=dest.parent().ok_or("Invalid relocation destination.")?;
    if root==dest||root.starts_with(&dest)||dest.starts_with(root)||fs::canonicalize(root).map_err(|e|e.to_string())?!=root||
       fs::canonicalize(parent).map_err(|e|e.to_string())?!=parent{return Err("Use non-overlapping canonical application paths and an existing destination parent.".into());}
    let source_dev=fs::metadata(root).map_err(|e|e.to_string())?.dev();
    let dest_dev=fs::metadata(parent).map_err(|e|e.to_string())?.dev();
    directory(parent,dest_dev)?;
    verify()?;
    let original=read_bounded(&root.join(marker),source_dev,8*1024*1024)?;
    let entries=source_entries(root,marker,store,allowed,source_dev,deadline)?;
    let plan=Plan{schema:1,source:text(root)?.into(),destination:text(&dest)?.into(),source_url:url.into(),marker:marker.into(),store:store.into(),source_digest:hash(&original),target_digest:hash(target_manifest),entries};
    let raw=serde_json::to_vec(&plan).map_err(|e|e.to_string())?;
    if raw.len() as u64>MAX_PLAN{return Err("Relocation plan too large.".into());}
    let stage=parent.join(format!(".updainium-move-{}",&hash(format!("{}\0{}",plan.source,plan.destination).as_bytes())[..32]));
    let journal=stage.join("plan.json");
    let payload=stage.join("payload");
    let scratch=stage.join("scratch");
    if absent(&stage)?{
        if !absent(&dest)?{return Err("Destination already exists; no files overwritten.".into());}
        fs::DirBuilder::new().mode(0o700).create(&stage).map_err(|e|e.to_string())?;
        write_new(&journal,&raw)?;sync_dir(&stage)?;sync_dir(parent)?;
    }else{
        directory(&stage,dest_dev)?;
        if read_bounded(&journal,dest_dev,MAX_PLAN)?!=raw{return Err("A different relocation plan exists; review the protected stage.".into());}
    }
    let complete=|path:&Path|->Result<(),String>{
        let names_here=names(path,4)?;
        if names_here!=HashSet::from([marker.to_owned(),store.to_owned()]){return Err("Relocation destination contains unexpected data.".into());}
        if read_bounded(&path.join(marker),dest_dev,8*1024*1024)?!=target_manifest||inventory(path,store,dest_dev,deadline)?!=plan.entries{return Err("Relocation destination does not match the reviewed plan.".into());}
        Ok(())
    };
    if !absent(&dest)?{complete(&dest)?;verify_target(&dest)?;complete(&dest)?;verify()?;if read_bounded(&root.join(marker),source_dev,8*1024*1024)?!=original{return Err("Original installation changed during relocation retry.".into());}return Ok(dest);}
    mkdir(&payload,0o700,dest_dev)?;mkdir(&scratch,0o700,dest_dev)?;
    let stage_items=names(&stage,5)?;
    if stage_items!=HashSet::from(["plan.json".to_owned(),"payload".to_owned(),"scratch".to_owned()]){return Err("Unknown relocation stage data is protected.".into());}
    // Bounded scratch inventory; no scratch item is reused or deleted.
    let scratch_items=names(&scratch,MAX_ENTRIES)?;
    if scratch_items.iter().any(|name|!name.starts_with("copy-")){return Err("Unknown relocation scratch data is protected.".into());}
    let current=inventory(&payload,store,dest_dev,deadline)?;
    if !subset(&current,&plan.entries)||!names(&payload,3)?.iter().all(|n|n==store||n==marker){return Err("Relocation stage contains changed data; review before retry.".into());}
    let have:HashSet<_>=current.iter().map(|e|e.path.as_str()).collect();
    let remaining=plan.entries.iter().filter(|e|!have.contains(e.path.as_str())).map(|e|e.bytes).sum::<u64>();
    if free_bytes(parent)?<remaining.saturating_add(16*1024*1024){return Err("Insufficient free space for verified relocation copy.".into());}
    for e in &plan.entries{
        check(deadline)?;if have.contains(e.path.as_str()){continue;}
        let target=payload.join(&e.path);
        if e.directory{mkdir(&target,e.mode,dest_dev)?;sync_dir(target.parent().ok_or("Missing parent.")?)?;}
        else{directory(target.parent().ok_or("Missing parent.")?,dest_dev)?;copy_file(&root.join(&e.path),&target,&scratch,e,source_dev,deadline)?;}
    }
    let manifest=payload.join(marker);
    if absent(&manifest)?{write_new(&manifest,target_manifest)?;sync_dir(&payload)?;}
    complete(&payload)?;
    verify_target(&payload)?;complete(&payload)?;
    if read_bounded(&root.join(marker),source_dev,8*1024*1024)?!=original||source_entries(root,marker,store,allowed,source_dev,deadline)?!=plan.entries{return Err("Original installation changed during relocation.".into());}
    verify()?;check(deadline)?;
    publish(&payload,&dest)?;sync_dir(parent)?;sync_dir(&stage)?;
    complete(&dest)?;verify_target(&dest)?;complete(&dest)?;Ok(dest)
}
#[cfg(test)]mod tests{use super::*;
#[test]fn relocation_paths_and_subset_are_strict(){
    assert!(safe_relative(Path::new("../file")).is_err());
    assert!(safe_relative(Path::new("/file")).is_err());
    let a=Entry{path:"store/a".into(),directory:false,mode:0o700,bytes:1,digest:Some("a".repeat(64))};
    let mut b=a.clone();b.digest=Some("b".repeat(64));
    assert!(subset(&[a.clone()],&[a.clone()]));
    assert!(!subset(&[b],&[a]));
}}

#[cfg(test)]mod transaction_tests{use super::*;use std::cell::Cell;
    fn fixture()->PathBuf{
        let root=std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("updainium-unix-move-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();root
    }
    #[test]fn verified_retry_preserves_original_and_never_replaces_destination(){
        let base=fixture();let source=base.join("old");let target=base.join("new");
        fs::create_dir(&source).unwrap();fs::create_dir(source.join("store")).unwrap();
        fs::write(source.join("marker.json"),b"original manifest").unwrap();fs::write(source.join("store/app"),b"package bytes").unwrap();
        fs::set_permissions(source.join("store/app"),fs::Permissions::from_mode(0o700)).unwrap();
        let allowed=HashSet::from(["app".into()]);let checks=Cell::new(0);
        let run=|verify:&dyn Fn()->Result<(),String>|relocate_verified(&source,&target,"https://github.com/a/b","marker.json","store",b"target manifest",&allowed,Instant::now()+Duration::from_secs(30),verify,|_|Ok(()));
        assert!(run(&||{checks.set(checks.get()+1);if checks.get()==2{Err("interrupted before publish".into())}else{Ok(())}}).is_err());
        assert!(!target.exists());assert_eq!(fs::read(source.join("store/app")).unwrap(),b"package bytes");
        assert_eq!(run(&||Ok(())).unwrap(),target);
        assert_eq!(fs::read(target.join("store/app")).unwrap(),b"package bytes");
        assert_eq!(fs::metadata(target.join("store/app")).unwrap().mode()&0o777,0o700);
        assert_eq!(run(&||Ok(())).unwrap(),target);
        fs::write(target.join("store/app"),b"externally changed").unwrap();
        assert!(run(&||Ok(())).is_err());
        assert_eq!(fs::read(target.join("store/app")).unwrap(),b"externally changed");
        assert_eq!(fs::read(source.join("store/app")).unwrap(),b"package bytes");
        fs::remove_dir_all(base).unwrap();
    }
    #[test]fn existing_destination_and_unowned_source_data_are_protected(){
        let base=fixture();let source=base.join("old");let target=base.join("new");
        fs::create_dir(&source).unwrap();fs::create_dir(source.join("store")).unwrap();
        fs::write(source.join("marker.json"),b"original").unwrap();fs::write(source.join("store/app"),b"package").unwrap();
        fs::create_dir(&target).unwrap();fs::write(target.join("user"),b"keep").unwrap();
        let allowed=HashSet::from(["app".into()]);
        let run=||relocate_verified(&source,&target,"https://github.com/a/b","marker.json","store",b"new",&allowed,Instant::now()+Duration::from_secs(30),||Ok(()),|_|Ok(()));
        assert!(run().is_err());assert_eq!(fs::read(target.join("user")).unwrap(),b"keep");
        fs::remove_dir_all(&target).unwrap();fs::write(source.join("settings"),b"user data").unwrap();
        assert!(run().is_err());assert!(!target.exists());assert_eq!(fs::read(source.join("settings")).unwrap(),b"user data");
        fs::remove_file(source.join("settings")).unwrap();
        std::os::unix::fs::symlink(source.join("store/app"),source.join("store/link")).unwrap();
        assert!(run().is_err());assert!(!target.exists());
        fs::remove_dir_all(base).unwrap();
    }
}
