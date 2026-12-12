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
pub(super) fn absent(p:&Path)->Result<bool,String>{match fs::symlink_metadata(p){Ok(_)=>Ok(false),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(true),Err(e)=>Err(e.to_string())}}
/// Missing storage is only recoverable automatically before the first package
/// transaction. Never recreate a missing store that contains journaled evidence.
pub(super) fn ensure_package_store(path:&Path,operation:&str,has_records:bool)->Result<bool,String>{
    match fs::symlink_metadata(path){
        Ok(m) if m.is_dir()&&!m.file_type().is_symlink()=>Ok(true),
        Ok(_)=>Err("Managed package store is not a regular directory.".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            if has_records{return Err("Managed package store is missing; retained or pending records require reconciliation.".into());}
            if operation=="status"{return Ok(false);}
            if operation!="install"{return Err("Managed package store is missing.".into());}
            fs::DirBuilder::new().mode(0o700).create(path).map_err(|e|e.to_string())?;
            let parent=path.parent().ok_or("Missing package store parent.")?;
            fs::File::open(parent).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
            Ok(true)
        },
        Err(e)=>Err(e.to_string()),
    }
}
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
    if raw.is_empty()||raw.len()>4096||raw.split('/').count()>128||raw.split('/').any(|part|part.is_empty()||matches!(part,"."|".."))||raw.contains('\\')||raw.chars().any(char::is_control)||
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
fn inventory(root:&Path,store:&str,dev:u64,deadline:Instant,skip_operation_lock:bool)->Result<Vec<Entry>,String>{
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
                if skip_operation_lock&&path==folder&&item.file_name()=="lock"{
                    let lock=meta(&item.path(),dev)?;
                    if !lock.is_file()||lock.len()!=0{return Err("Unsafe managed operation lock.".into());}
                    let file=crate::open_regular_file(&item.path())?;no_extra_metadata(&file,&lock)?;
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
    inventory(root,store,dev,deadline,true)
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
pub(super) fn publish(from:&Path,to:&Path)->Result<(),String>{
    let from=CString::new(from.as_os_str().as_bytes()).map_err(|_|"Invalid stage path.")?;
    let to=CString::new(to.as_os_str().as_bytes()).map_err(|_|"Invalid destination path.")?;
    #[cfg(target_os="linux")]
    let result=unsafe{libc::syscall(libc::SYS_renameat2,libc::AT_FDCWD,from.as_ptr(),libc::AT_FDCWD,to.as_ptr(),libc::RENAME_NOREPLACE)};
    #[cfg(target_os="macos")]
    let result=unsafe{libc::renamex_np(from.as_ptr(),to.as_ptr(),libc::RENAME_EXCL)};
    if result!=0{return Err(format!("Exclusive relocation publication failed: {}",std::io::Error::last_os_error()));}Ok(())
}
pub(super) fn initialize_record(path:&Path,raw:&[u8])->Result<(),String>{
    let parent=path.parent().ok_or("Missing initial manifest parent.")?;
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
    let tmp=parent.join(format!(".updainium-init-{}-{nonce}",std::process::id()));
    write_new(&tmp,raw)?;
    let result=publish(&tmp,path).and_then(|_|sync_dir(parent));
    if result.is_err(){let _=fs::remove_file(&tmp);}
    result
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
        if read_bounded(&path.join(marker),dest_dev,8*1024*1024)?!=target_manifest||inventory(path,store,dest_dev,deadline,true)?!=plan.entries{return Err("Relocation destination does not match the reviewed plan.".into());}
        Ok(())
    };
    if !absent(&dest)?{complete(&dest)?;verify_target(&dest)?;complete(&dest)?;verify()?;if read_bounded(&root.join(marker),source_dev,8*1024*1024)?!=original{return Err("Original installation changed during relocation retry.".into());}return Ok(dest);}
    mkdir(&payload,0o700,dest_dev)?;mkdir(&scratch,0o700,dest_dev)?;
    let stage_items=names(&stage,5)?;
    if stage_items!=HashSet::from(["plan.json".to_owned(),"payload".to_owned(),"scratch".to_owned()]){return Err("Unknown relocation stage data is protected.".into());}
    // Bounded scratch inventory; no scratch item is reused or deleted.
    let scratch_items=names(&scratch,MAX_ENTRIES)?;
    if scratch_items.iter().any(|name|!name.starts_with("copy-")){return Err("Unknown relocation scratch data is protected.".into());}
    let current=inventory(&payload,store,dest_dev,deadline,true)?;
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
    assert!(safe_relative(Path::new("store//file")).is_err());
    assert!(safe_relative(Path::new("store/./file")).is_err());
    assert!(safe_relative(Path::new("store/file\\other")).is_err());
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

fn digest_shape(v:&str)->bool{v.len()==64&&v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn plan_packages(plan:&Plan)->Result<HashSet<String>,String>{
    if plan.schema!=1||!digest_shape(&plan.source_digest)||!digest_shape(&plan.target_digest){return Err("Invalid relocation plan.".into());}
    validated_entries(&plan.store,&plan.entries)
}
fn validated_entries(store:&str,entries:&[Entry])->Result<HashSet<String>,String>{
    if entries.is_empty()||entries.len()>MAX_ENTRIES{return Err("Invalid package plan size.".into());}
    let mut dirs=HashSet::new();let mut packages=HashSet::new();let mut prior=None;let mut total=0u64;
    let store=Path::new(store);
    for e in entries{
        let path=Path::new(&e.path);
        if safe_relative(path)?!=e.path||!path.starts_with(store)||prior.is_some_and(|p:&str|p>=e.path.as_str())||
           e.mode&!0o777!=0||e.mode&0o022!=0||e.directory&&(e.bytes!=0||e.digest.is_some())||
           !e.directory&&!e.digest.as_deref().is_some_and(digest_shape){return Err("Invalid relocation entry evidence.".into());}
        prior=Some(e.path.as_str());
        if path==store{
            if !e.directory{return Err("Invalid package store evidence.".into());}
        }else{
            let parent=path.parent().ok_or("Missing package parent.")?;
            if !dirs.contains(parent){return Err("Missing parent in relocation plan.".into());}
            if parent==store{packages.insert(text(Path::new(path.file_name().ok_or("Invalid package name.")?))?.to_owned());}
        }
        if e.directory{dirs.insert(path);}
        total=total.checked_add(e.bytes).filter(|n|*n<=MAX_BYTES).ok_or("Relocation plan size exceeds limit.")?;
    }
    if packages.is_empty()||packages.contains("lock"){return Err("No verified package evidence.".into());}Ok(packages)
}
fn check_reclaim_tree(root:&Path,plan:&Plan,dev:u64,original:bool,partial:bool,deadline:Instant)->Result<Vec<Entry>,String>{
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(root)?;
    #[cfg(target_os="macos")]
    super::unix_archive::reject_nested_mounts(root)?;
    directory(root,dev)?;
    let names=names(root,3)?;
    let marker=root.join(&plan.marker);let store=root.join(&plan.store);
    if !names.iter().all(|n|n==&plan.marker||n==&plan.store)||!partial&&names.len()!=2{return Err("Unexpected or missing relocation tree data.".into());}
    let digest=if original{&plan.source_digest}else{&plan.target_digest};
    if !absent(&marker)?{
        if &hash(&read_bounded(&marker,dev,8*1024*1024)?)!=digest{return Err("Relocation manifest changed.".into());}
    }else if !partial||!absent(&store)?{return Err("Relocation manifest is missing.".into());}
    let actual=inventory(root,&plan.store,dev,deadline,true)?;
    if if partial{!subset(&actual,&plan.entries)}else{actual!=plan.entries}{return Err("Relocation copy contains changed, missing or additional data.".into());}
    Ok(actual)
}
pub(super) fn operation_lock(root:&Path,store:&str,dev:u64)->Result<Option<fs::File>,String>{
    if !meta(root,dev)?.is_dir(){return Err("Managed root is not a directory.".into());}
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(root)?;
    #[cfg(target_os="macos")]
    super::unix_archive::reject_nested_mounts(root)?;
    let folder=root.join(store);
    if absent(&folder)?{return Ok(None);}
    if !meta(&folder,dev)?.is_dir(){return Err("Managed store is not a directory.".into());}
    let path=folder.join("lock");
    if !absent(&path)?{
        let existing=meta(&path,dev)?;
        if !existing.is_file()||existing.len()!=0{return Err("Invalid native operation lock.".into());}
    }
    let file=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK).open(&path).map_err(|e|e.to_string())?;
    let m=meta(&path,dev)?;
    if !m.is_file()||m.len()!=0{return Err("Unexpected native operation lock contents.".into());}
    no_extra_metadata(&file,&m)?;
    file.try_lock().map_err(|_|"Another native portable operation is active.")?;
    Ok(Some(file))
}
fn reclaim_lock(root:&Path,store:&str,dev:u64)->Result<Option<fs::File>,String>{
    directory(root,dev)?;
    let folder=root.join(store);
    if !absent(&folder)?{directory(&folder,dev)?;}
    operation_lock(root,store,dev)
}
fn stopped(root:&Path,plan:&Plan,packages:&HashSet<String>,deadline:Instant)->Result<(),String>{
    for name in packages{
        check(deadline)?;
        let path=root.join(&plan.store).join(name);
        if absent(&path)?{continue;}
        let running=match plan.marker.as_str(){
            #[cfg(target_os="linux")]
            ".updainium-appimage.json"=>super::appimage::running(&path)?,
            ".updainium-archive.json"=>super::unix_archive::running(&path)?,
            _=>return Err("Unsupported managed relocation source.".into()),
        };
        if running{return Err("Close original and destination packages before reclaiming files.".into());}
    }Ok(())
}
pub(super) struct ArchiveOwnership{
    pub digest:String,pub tree_digest:String,pub entries:Vec<super::unix_archive::TreeEntry>
}
fn match_archive_payload<'a>(entries:impl Iterator<Item=&'a Entry>,prefix:&str,expected:Vec<super::unix_archive::TreeEntry>)->Result<(),String>{
    let mut planned=entries.filter_map(|e|e.path.strip_prefix(prefix).map(|path|(path,e))).collect::<BTreeMap<_,_>>();
    if planned.len()!=expected.len(){return Err("Plan contains additional or missing package-owned paths.".into());}
    for e in expected{
        let found=planned.remove(e.path.as_str()).ok_or("Plan contains unowned package paths.")?;
        if found.directory!=e.directory||found.bytes!=e.bytes||found.digest!=e.digest||
           (!e.directory&&(found.mode&0o100!=0)!=e.executable){return Err("Plan differs from the verified package tree.".into());}
    }
    if !planned.is_empty(){return Err("Unexpected package payload.".into());}Ok(())
}
fn known_packages(dest:&Path,plan:&Plan,deadline:Instant)->Result<HashSet<String>,String>{
    let mut matched=HashSet::new();
    let observed=match plan.marker.as_str(){
        #[cfg(target_os="linux")]
        ".updainium-appimage.json" if plan.store==".updainium-appimage-packages"=>{
            let (original,packages)=super::appimage::reclaim_evidence(dest,&plan.source_url,&plan.source)?;
            for digest in packages{
                let name=format!("{digest}.AppImage");
                let path=format!("{}/{name}",plan.store);
                let found=plan.entries.iter().find(|e|e.path==path).ok_or("Missing AppImage evidence.")?;
                if found.directory||found.digest.as_deref()!=Some(digest.as_str())||found.mode&0o100==0{return Err("Relocation plan is not bound to the exact AppImage digest.".into());}
                if plan.entries.iter().any(|e|e.path.starts_with(&format!("{path}/"))){return Err("Unexpected AppImage subtree.".into());}
                matched.insert(name);
            }
            original
        },
        ".updainium-archive.json" if plan.store==".updainium-archive-packages"=>{
            let (original,packages)=super::unix_archive::reclaim_evidence(dest,&plan.source_url,&plan.source,deadline)?;
            for p in packages{
                check(deadline)?;
                let prefix=format!("{}/{}",plan.store,p.digest);
                let tree_path=format!("{prefix}/tree.json");let payload_path=format!("{prefix}/payload");
                let index=plan.entries.iter().find(|e|e.path==prefix).ok_or("Missing archive package directory.")?;
                let tree=plan.entries.iter().find(|e|e.path==tree_path).ok_or("Missing archive ownership record.")?;
                let payload=plan.entries.iter().find(|e|e.path==payload_path).ok_or("Missing archive payload.")?;
                if !index.directory||tree.directory||tree.digest.as_deref()!=Some(p.tree_digest.as_str())||!payload.directory{return Err("Archive plan does not match native package identity.".into());}
                if plan.entries.iter().any(|e|e.path.starts_with(&format!("{prefix}/"))&&e.path!=tree_path&&e.path!=payload_path&&!e.path.starts_with(&format!("{payload_path}/"))){return Err("Additional archive package data is protected.".into());}
                match_archive_payload(plan.entries.iter(),&format!("{payload_path}/"),p.entries)?;
                matched.insert(p.digest);
            }
            original
        },
        _=>return Err("Unsupported relocation journal.".into()),
    };
    if observed!=plan.source_digest{return Err("Original manifest is not the exact source counterpart of the current destination.".into());}
    Ok(matched)
}
fn erase_reviewed_tree(root:&Path,plan:&Plan,dev:u64,deadline:Instant)->Result<(),String>{
    let actual=check_reclaim_tree(root,plan,dev,true,true,deadline)?;
    for e in actual.iter().rev(){
        check(deadline)?;
        if e.path==plan.store{continue;}
        let path=root.join(&e.path);
        for ancestor in path.ancestors().skip(1).take_while(|p|p.starts_with(root)){directory(ancestor,dev)?;}
        if inspect(&path,root,dev,deadline)?!=*e{return Err("Reviewed recovery file changed during cleanup.".into());}
        if e.directory{fs::remove_dir(&path)}else{fs::remove_file(&path)}.map_err(|e|e.to_string())?;
    }
    let store=root.join(&plan.store);
    if !absent(&store)?{
        directory(&store,dev)?;
        let lock=store.join("lock");
        if !absent(&lock)?{
            if !read_bounded(&lock,dev,0)?.is_empty(){return Err("Operation lock changed.".into());}
            fs::remove_file(&lock).map_err(|e|e.to_string())?;
        }
        fs::remove_dir(&store).map_err(|e|e.to_string())?;
    }
    let marker=root.join(&plan.marker);
    if !absent(&marker)?{
        if hash(&read_bounded(&marker,dev,8*1024*1024)?)!=plan.source_digest{return Err("Original manifest changed.".into());}
        fs::remove_file(&marker).map_err(|e|e.to_string())?;
    }
    fs::remove_dir(root).map_err(|e|e.to_string())?;
    sync_dir(root.parent().ok_or("Missing recovery parent.")?)
}
fn recovery_phase(source:bool,quarantine:bool,pending:bool,moved:bool)->Result<(),String>{
    if source&&(quarantine||moved)||quarantine&&!pending||moved&&!pending||!source&&!quarantine&&!moved{
        return Err("Original relocation copy is missing, reappeared or ambiguous.".into());
    }Ok(())
}
pub(super) fn reclaim(source:&Path,dest:&Path,id:&str,url:&str,expected:Option<&str>,catalog:impl Fn()->Result<(),String>)->Result<super::ReclaimPreview,String>{
    let deadline=Instant::now()+Duration::from_secs(180);
    let source_parent=source.parent().ok_or("Missing original parent.")?;
    let dest_parent=dest.parent().ok_or("Missing destination parent.")?;
    if source==dest||source.starts_with(dest)||dest.starts_with(source)||fs::canonicalize(source_parent).map_err(|e|e.to_string())?!=source_parent||
       fs::canonicalize(dest).map_err(|e|e.to_string())?!=dest{return Err("Relocation paths changed.".into());}
    let source_dev=fs::metadata(source_parent).map_err(|e|e.to_string())?.dev();
    let dest_dev=fs::metadata(dest).map_err(|e|e.to_string())?.dev();
    directory(source_parent,source_dev)?;directory(dest_parent,dest_dev)?;
    let key=hash(format!("{}\0{}",text(source)?,text(dest)?).as_bytes());
    let stage=dest_parent.join(format!(".updainium-move-{}",&key[..32]));
    directory(&stage,dest_dev)?;
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(&stage)?;
    #[cfg(target_os="macos")]
    super::unix_archive::reject_nested_mounts(&stage)?;
    let raw=read_bounded(&stage.join("plan.json"),dest_dev,MAX_PLAN)?;
    let plan:Plan=serde_json::from_slice(&raw).map_err(|_|"Invalid relocation journal.")?;
    if plan.source!=text(source)?||plan.destination!=text(dest)?||plan.source_url!=url{return Err("Relocation journal does not match the reviewed catalog source.".into());}
    let packages=plan_packages(&plan)?;
    let revision=hash(&raw);
    let pending=stage.join("reclaim.pending");let moved=stage.join("reclaim.moved");let done=stage.join("reclaim.done");
    let receipt=serde_json::to_vec(&(id,url,&revision)).map_err(|e|e.to_string())?;
    if !absent(&done)?{return Err("This relocation copy has already been reclaimed.".into());}
    let recovering=!absent(&pending)?;
    if recovering&&read_bounded(&pending,dest_dev,16384)?!=receipt{return Err("Different recovery authorization exists.".into());}
    let quarantine=source_parent.join(format!(".updainium-reclaim-{}",&key[..32]));
    let source_exists=!absent(source)?;let quarantined=!absent(&quarantine)?;
    let renamed=!absent(&moved)?;
    if renamed&&(!recovering||read_bounded(&moved,dest_dev,16384)?!=receipt){return Err("Invalid recovery move receipt.".into());}
    recovery_phase(source_exists,quarantined,recovering,renamed)?;
    let old=if source_exists{Some(source)}else if quarantined{Some(quarantine.as_path())}else{None};
    // Validate the native destination manifest before opening its store lock.
    if known_packages(dest,&plan,deadline)?!=packages{return Err("Destination package identities changed.".into());}
    let _dst=reclaim_lock(dest,&plan.store,dest_dev)?.ok_or("Destination store is missing.")?;
    if known_packages(dest,&plan,deadline)?!=packages{return Err("Destination package identities changed.".into());}
    check_reclaim_tree(dest,&plan,dest_dev,false,false,deadline)?;
    if let Some(old)=old{check_reclaim_tree(old,&plan,source_dev,true,quarantined,deadline)?;}
    let _src=if let Some(old)=old{reclaim_lock(old,&plan.store,source_dev)?}else{None};
    let entries=if let Some(old)=old{check_reclaim_tree(old,&plan,source_dev,true,quarantined,deadline)?}else{vec![]};
    stopped(dest,&plan,&packages,deadline)?;
    if let Some(old)=old{stopped(old,&plan,&packages,deadline)?;}
    catalog()?;
    let preview=super::ReclaimPreview{original_path:text(source)?.into(),bytes:entries.iter().map(|e|e.bytes).sum(),files:entries.iter().filter(|e|!e.directory).count(),revision:revision.clone(),recovering};
    let Some(expected)=expected else{return Ok(preview);};
    if expected!=revision{return Err("Relocation journal changed; review again.".into());}
    if !recovering{write_new(&pending,&receipt)?;sync_dir(&stage)?;}
    if source_exists{
        check_reclaim_tree(source,&plan,source_dev,true,false,deadline)?;
        stopped(source,&plan,&packages,deadline)?;
        catalog()?;
        publish(source,&quarantine)?;sync_dir(source_parent)?;
    }
    if !absent(&quarantine)?{
        if !absent(source)?{return Err("Original installation reappeared during recovery; both trees remain protected.".into());}
        if !renamed{write_new(&moved,&receipt)?;sync_dir(&stage)?;}
        check_reclaim_tree(dest,&plan,dest_dev,false,false,deadline)?;
        stopped(dest,&plan,&packages,deadline)?;stopped(&quarantine,&plan,&packages,deadline)?;
        catalog()?;
        if !absent(source)?{return Err("Original installation reappeared during recovery; both trees remain protected.".into());}
        erase_reviewed_tree(&quarantine,&plan,source_dev,deadline)?;
    }
    write_new(&done,&receipt)?;sync_dir(&stage)?;
    Ok(preview)
}
#[cfg(test)]mod reclaim_tests{use super::*;
 #[test]fn initial_manifest_never_overwrites_an_existing_record(){
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir=std::env::temp_dir().join(format!("updainium-init-test-{}-{nonce}",std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
    let target=dir.join("marker");
    initialize_record(&target,b"first").unwrap();
    assert!(initialize_record(&target,b"second").is_err());
    assert_eq!(fs::read(&target).unwrap(),b"first");
    assert_eq!(fs::read_dir(&dir).unwrap().count(),1);
    fs::remove_dir_all(dir).unwrap();
 }
 #[test]fn durable_move_receipt_prevents_replaying_cleanup_against_recreated_source(){
    assert!(recovery_phase(true,false,false,false).is_ok());
    assert!(recovery_phase(true,false,true,false).is_ok());
    assert!(recovery_phase(false,true,true,false).is_ok());
    assert!(recovery_phase(false,true,true,true).is_ok());
    assert!(recovery_phase(false,false,true,true).is_ok());
    assert!(recovery_phase(true,false,true,true).is_err());
    assert!(recovery_phase(false,false,true,false).is_err());
    assert!(recovery_phase(false,true,false,false).is_err());
 }
 #[test]fn reclaim_plan_rejects_duplicate_outside_and_missing_parent_paths(){
    let store=Entry{path:"store".into(),directory:true,mode:0o700,bytes:0,digest:None};
    let file=Entry{path:"store/file".into(),directory:false,mode:0o700,bytes:4,digest:Some("a".repeat(64))};
    let mut p=Plan{schema:1,source:"/old".into(),destination:"/new".into(),source_url:"https://github.com/a/b".into(),marker:"marker".into(),store:"store".into(),source_digest:"a".repeat(64),target_digest:"b".repeat(64),entries:vec![store.clone(),file.clone()]};
    assert_eq!(plan_packages(&p).unwrap(),HashSet::from(["file".into()]));
    p.entries.push(file.clone());assert!(plan_packages(&p).is_err());
    p.entries=vec![store.clone(),Entry{path:"store/missing/file".into(),..file.clone()}];assert!(plan_packages(&p).is_err());
    p.entries=vec![store,Entry{path:"other/file".into(),..file}];assert!(plan_packages(&p).is_err());
 }
}

pub(super) fn retired_file_evidence(path:&Path,expected:&str,deadline:Instant)->Result<(u64,String),String>{
    let root=path.parent().ok_or("Missing package store.")?;
    let dev=fs::metadata(root).map_err(|e|e.to_string())?.dev();
    directory(root,dev)?;
    let e=inspect(path,root,dev,deadline)?;
    if e.directory||e.digest.as_deref()!=Some(expected){return Err("Retired package is modified or unverified.".into());}
    let raw=serde_json::to_vec(&e).map_err(|e|e.to_string())?;
    Ok((e.bytes,hash(&raw)))
}
#[derive(Serialize,Deserialize)]
struct RetirementPlan{schema:u32,digest:String,tree_digest:String,entries:Vec<Entry>}
fn retirement_plan(store:&Path,digest:&str,tree_digest:&str,deadline:Instant,read_tree:impl Fn()->Result<Vec<super::unix_archive::TreeEntry>,String>)->Result<(RetirementPlan,Vec<u8>,Vec<Entry>,bool),String>{
    if !digest_shape(digest)||!digest_shape(tree_digest){return Err("Invalid retirement identity.".into());}
    let dev=fs::metadata(store).map_err(|e|e.to_string())?.dev();
    directory(store,dev)?;
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(store)?;
    #[cfg(target_os="macos")]
    super::unix_archive::reject_nested_mounts(store)?;
    let journal=store.join(format!(".cleanup-{digest}.json"));
    let dir=store.join(digest);
    let pending=!absent(&journal)?;
    let (plan,raw)=if pending{
        let raw=read_bounded(&journal,dev,MAX_PLAN)?;
        let plan:RetirementPlan=serde_json::from_slice(&raw).map_err(|_|"Invalid retirement plan.")?;
        (plan,raw)
    }else{
        let entries=inventory(store,digest,dev,deadline,false)?;
        let plan=RetirementPlan{schema:1,digest:digest.into(),tree_digest:tree_digest.into(),entries};
        let raw=serde_json::to_vec(&plan).map_err(|e|e.to_string())?;
        (plan,raw)
    };
    if raw.len() as u64>MAX_PLAN||plan.schema!=1||plan.digest!=digest||plan.tree_digest!=tree_digest||
       validated_entries(digest,&plan.entries)?!=HashSet::from(["payload".into(),"tree.json".into()])||
       !plan.entries.iter().any(|e|e.path==format!("{digest}/tree.json")&&!e.directory&&e.digest.as_deref()==Some(tree_digest))||
       !plan.entries.iter().any(|e|e.path==format!("{digest}/payload")&&e.directory){
        return Err("Retirement plan is not bound to the exact package tree.".into());
    }
    if !absent(&dir)?{
        let items=names(&dir,3)?;
        if !items.iter().all(|n|matches!(n.as_str(),"payload"|"tree.json"))||!pending&&items.len()!=2{return Err("Additional package data is protected.".into());}
    }
    let actual=if pending{inventory(store,digest,dev,deadline,false)?}else{plan.entries.clone()};
    if pending&&!subset(&actual,&plan.entries){return Err("Retired package changed; cleanup is protected.".into());}
    let tree_path=dir.join("tree.json");
    if !absent(&tree_path)?{
        // Reconcile the complete deletion plan against the immutable package ownership manifest,
        // not merely against a previous filesystem scan.
        let expected=read_tree()?;
        match_archive_payload(plan.entries.iter(),&format!("{digest}/payload/"),expected)?;
    }else if !pending||actual.iter().any(|e|e.path!=digest){return Err("Package ownership record missing before payload cleanup completed.".into());}
    Ok((plan,raw,actual,pending))
}
pub(super) fn retired_tree_evidence(store:&Path,digest:&str,tree_digest:&str,deadline:Instant,read_tree:impl Fn()->Result<Vec<super::unix_archive::TreeEntry>,String>)->Result<(u64,String),String>{
    let (_,raw,actual,_)=retirement_plan(store,digest,tree_digest,deadline,read_tree)?;
    Ok((actual.iter().map(|e|e.bytes).sum(),hash(&raw)))
}
pub(super) fn retired_tree_remove(store:&Path,digest:&str,tree_digest:&str,revision:Option<&str>,deadline:Instant,read_tree:impl Fn()->Result<Vec<super::unix_archive::TreeEntry>,String>)->Result<(),String>{
    let (plan,raw,actual,pending)=retirement_plan(store,digest,tree_digest,deadline,read_tree)?;
    if revision.is_some_and(|expected|hash(&raw)!=expected){return Err("Retired package review changed.".into());}
    let dev=fs::metadata(store).map_err(|e|e.to_string())?.dev();
    let journal=store.join(format!(".cleanup-{digest}.json"));
    if !pending{write_new(&journal,&raw)?;sync_dir(store)?;}
    let dir=store.join(digest);
    // Keep tree.json until all reviewed payload paths have been removed.
    let tree=format!("{digest}/tree.json");
    for e in actual.iter().rev().filter(|e|e.path!=digest&&e.path!=tree){
        check(deadline)?;
        let path=store.join(&e.path);
        for ancestor in path.ancestors().skip(1).take_while(|p|p.starts_with(store)){directory(ancestor,dev)?;}
        if inspect(&path,store,dev,deadline)?!=*e{return Err("Retired file changed during cleanup.".into());}
        if e.directory{fs::remove_dir(&path)}else{fs::remove_file(&path)}.map_err(|e|e.to_string())?;
    }
    if !absent(&dir)?{
        let path=dir.join("tree.json");
        if !absent(&path)?{
            let expected=plan.entries.iter().find(|e|e.path==tree).ok_or("Missing tree evidence.")?;
            if inspect(&path,store,dev,deadline)?!=*expected{return Err("Retired tree record changed.".into());}
            fs::remove_file(&path).map_err(|e|e.to_string())?;
        }
        fs::remove_dir(&dir).map_err(|e|e.to_string())?;
    }
    sync_dir(store)?;
    if read_bounded(&journal,dev,MAX_PLAN)?!=raw{return Err("Retirement journal changed.".into());}
    fs::remove_file(&journal).map_err(|e|e.to_string())?;sync_dir(store)
}
#[cfg(test)]mod retirement_tests{use super::*;
 #[test]fn retired_tree_rejects_unknown_file_and_resumes_exact_subset(){
    let base=fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("updainium-retire-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::DirBuilder::new().mode(0o700).create(&base).unwrap();
    let digest="a".repeat(64);let dir=base.join(&digest);
    fs::create_dir(&dir).unwrap();fs::create_dir(dir.join("payload")).unwrap();
    fs::write(dir.join("payload/app"),b"package").unwrap();fs::write(dir.join("tree.json"),b"manifest").unwrap();
    let td=hash(b"manifest");let deadline=Instant::now()+Duration::from_secs(30);
    let expected=||Ok(vec![super::super::unix_archive::TreeEntry{path:"app".into(),directory:false,bytes:7,digest:Some(hash(b"package")),executable:false}]);
    fs::write(dir.join("payload/extra"),b"unowned").unwrap();
    assert!(retirement_plan(&base,&digest,&td,deadline,expected).is_err());
    fs::remove_file(dir.join("payload/extra")).unwrap();
    fs::write(dir.join("lock"),b"").unwrap();
    assert!(retirement_plan(&base,&digest,&td,deadline,expected).is_err());
    fs::remove_file(dir.join("lock")).unwrap();
    let (plan,raw,_,_)=retirement_plan(&base,&digest,&td,deadline,expected).unwrap();
    assert_eq!(plan.entries.len(),4);
    let revision=hash(&raw);write_new(&base.join(format!(".cleanup-{digest}.json")),&raw).unwrap();
    fs::remove_file(dir.join("payload/app")).unwrap();fs::write(dir.join("payload/new-data"),b"keep").unwrap();
    assert!(retired_tree_remove(&base,&digest,&td,Some(&revision),deadline,expected).is_err());
    assert_eq!(fs::read(dir.join("payload/new-data")).unwrap(),b"keep");
    fs::remove_file(dir.join("payload/new-data")).unwrap();
    retired_tree_remove(&base,&digest,&td,Some(&revision),deadline,expected).unwrap();
    assert!(!dir.exists());assert!(!base.join(format!(".cleanup-{digest}.json")).exists());
    fs::remove_dir(base).unwrap();
 }
}

#[cfg(test)]
#[test]fn missing_package_store_never_erases_retained_or_pending_evidence(){
    let root=std::env::temp_dir().join(format!("updainium-missing-store-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
    let store=root.join("store");
    for op in ["status","install","rollback","uninstall"]{assert!(ensure_package_store(&store,op,true).is_err());assert!(!store.exists());}
    assert!(!ensure_package_store(&store,"status",false).unwrap());assert!(!store.exists());
    assert!(ensure_package_store(&store,"install",false).unwrap());assert!(store.is_dir());
    fs::remove_dir(&store).unwrap();std::os::unix::fs::symlink(root.join("missing"),&store).unwrap();
    assert!(ensure_package_store(&store,"install",false).is_err());assert!(fs::symlink_metadata(&store).unwrap().file_type().is_symlink());
    fs::remove_dir_all(root).unwrap();
}
