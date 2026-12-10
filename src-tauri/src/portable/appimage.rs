//! Linux AppImage packages are immutable, with an atomic manifest selecting the active version.
use super::{PortableState,RollbackSnapshot,validate_retention,validate_retention_budget};
use serde::{Serialize,Deserialize};
use serde_json::Value;
use sha2::{Sha256,Digest};
use std::{fs,io::{Read,Write},os::unix::fs::{MetadataExt,OpenOptionsExt,PermissionsExt},path::{Path,PathBuf,Component},collections::HashSet,time::{Instant,Duration,SystemTime,UNIX_EPOCH}};
const MARKER:&str=".updainium-appimage.json";
const STORE:&str=".updainium-appimage-packages";
const MAX_BYTES:u64=8*1024*1024*1024;
const MAX_MANIFEST:u64=128*1024;
const MAX_PACKAGES:usize=64;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
struct Package{digest:String,version:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
struct Pending{package:Package,retention:u8,#[serde(default="default_budget")]budget_gib:u16}
fn default_budget()->u16{16}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct Manifest{schema:u32,source_url:String,directory:String,current:Option<String>,packages:Vec<Package>,retired:Vec<Package>,pending:Option<Pending>}
fn digest_valid(v:&str)->bool{v.len()==64&&v.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn version_valid(v:&str)->bool{!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control)}
fn path_text(p:&Path)->Result<&str,String>{p.to_str().ok_or("Non-UTF-8 installation path.".into())}
fn user_id()->Result<u32,String>{fs::metadata("/proc/self").map(|m|m.uid()).map_err(|_|"Cannot confirm current user.".into())}
fn safe_owned_directory(path:&Path,uid:u32,dev:u64)->Result<(),String>{
    let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !m.is_dir()||m.file_type().is_symlink()||m.uid()!=uid||m.dev()!=dev||m.mode()&0o022!=0{return Err("Unsafe, shared, or mounted installation directory.".into());}
    Ok(())
}
fn home()->Result<PathBuf,String>{
    let home=std::env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Home directory unavailable.")?;
    if fs::canonicalize(&home).map_err(|e|e.to_string())?!=home{return Err("Home directory must have a canonical, non-linked path.".into());}
    let mut mountinfo=String::new();
    fs::File::open("/proc/self/mountinfo").map_err(|_|"Mount inventory unavailable.")?.take(1024*1024+1).read_to_string(&mut mountinfo).map_err(|_|"Mount inventory unavailable.")?;
    if mountinfo.len()>1024*1024{return Err("Mount inventory too large.".into());}
    let mut best:Option<(usize,&str)>=None;
    for line in mountinfo.lines(){let Some((left,right))=line.split_once(" - ")else{continue;};let Some(mount)=left.split_whitespace().nth(4)else{continue;};let mount=mount.replace("\\040"," ").replace("\\134","\\");let p=Path::new(&mount);
        if home.starts_with(p)&&best.is_none_or(|(len,_)|mount.len()>len){if let Some(kind)=right.split_whitespace().next(){best=Some((mount.len(),kind));}}
    }
    if !best.is_some_and(|(_,kind)|matches!(kind,"ext2"|"ext3"|"ext4"|"xfs"|"btrfs"|"f2fs"|"zfs")){return Err("Only supported local home filesystems are eligible for managed AppImages.".into());}
    Ok(home)
}
pub(super) fn directory(raw:&str,create:bool)->Result<PathBuf,String>{
    let root=PathBuf::from(raw);
    if !root.is_absolute()||root.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Invalid AppImage directory.".into());}
    let home=home()?;
    let suffix=root.strip_prefix(&home).map_err(|_|"Choose an app-specific directory below your home directory.")?;
    if suffix.components().count()<1{return Err("The home directory cannot be managed as an app.".into());}
    let uid=user_id()?;let dev=fs::metadata(&home).map_err(|e|e.to_string())?.dev();safe_owned_directory(&home,uid,dev)?;
    let mut path=home;
    for part in suffix.components(){
        if !matches!(part,Component::Normal(_)){return Err("Invalid directory component.".into());}
        let name=part.as_os_str().to_string_lossy();
        if name.starts_with(".updainium-"){return Err("Reserved managed package directory.".into());}
        if path.join(MARKER).exists()||path.join(super::unix_archive::MARKER).exists(){return Err("Choose a directory outside an existing managed application.".into());}
        path.push(part.as_os_str());
        match fs::symlink_metadata(&path){
            Ok(_)=>safe_owned_directory(&path,uid,dev)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
                if create{fs::DirBuilder::new().create(&path).map_err(|e|e.to_string())?;safe_owned_directory(&path,uid,dev)?;}
            },
            Err(e)=>return Err(e.to_string()),
        }
    }
    Ok(path)
}
pub(super) fn validate_root(raw:&str)->Result<String,String>{
    let root=directory(raw,false)?;
    if !root.is_dir()||root.join(MARKER).exists()||root.join(super::unix_archive::MARKER).exists(){return Err("Choose an existing application root outside managed apps.".into());}
    Ok(path_text(&root)?.into())
}
fn empty_state()->PortableState{PortableState{version:None,executable:None,rollback:false,snapshots:vec![],is_self:None,running:None,process_ids:vec![],cleanup_pending:None}}
fn read_manifest(root:&Path,url:&str)->Result<Manifest,String>{
    let path=root.join(MARKER);
    let mut raw=Vec::new();crate::open_regular_file(&path)?.take(MAX_MANIFEST+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;
    if raw.len() as u64>MAX_MANIFEST{return Err("Managed AppImage manifest too large.".into());}
    let m:Manifest=serde_json::from_slice(&raw).map_err(|_|"Invalid AppImage manifest.")?;
    validate(&m,root,url)?;Ok(m)
}
fn validate(m:&Manifest,root:&Path,url:&str)->Result<(),String>{
    if m.schema!=1||m.source_url!=url||m.directory!=path_text(root)?||m.packages.len()+m.retired.len()>MAX_PACKAGES{return Err("AppImage ownership or manifest schema not confirmed.".into());}
    let mut ids=HashSet::new();
    for p in m.packages.iter().chain(&m.retired){if !digest_valid(&p.digest)||!version_valid(&p.version)||!ids.insert(p.digest.clone()){return Err("Invalid AppImage package record.".into());}}
    if m.current.as_ref().is_some_and(|d|!m.packages.iter().any(|p|&p.digest==d)){return Err("Active package is not retained.".into());}
    if let Some(p)=&m.pending{if !digest_valid(&p.package.digest)||!version_valid(&p.package.version)||!(1..=5).contains(&p.retention)||!(1..=128).contains(&p.budget_gib){return Err("Invalid AppImage pending transaction.".into());}}
    Ok(())
}
fn write_manifest(root:&Path,m:&Manifest)->Result<(),String>{
    validate(m,root,&m.source_url)?;
    let raw=serde_json::to_vec(m).map_err(|e|e.to_string())?;
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
    let tmp=root.join(format!(".updainium-manifest-{}-{nonce}.tmp",std::process::id()));
    let result=(||->Result<(),String>{
        let mut file=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&tmp).map_err(|e|e.to_string())?;
        file.write_all(&raw).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;drop(file);
        fs::rename(&tmp,root.join(MARKER)).map_err(|e|e.to_string())?;
        fs::File::open(root).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;Ok(())
    })();if result.is_err(){let _=fs::remove_file(tmp);}result
}
fn package_path(store:&Path,digest:&str)->PathBuf{store.join(format!("{digest}.AppImage"))}
fn header_valid(header:&[u8])->bool{
    if header.len()<20||&header[..4]!=b"\x7fELF"||&header[8..11]!=b"AI\x02"||header[5]!=1{return false;}
    let machine=u16::from_le_bytes([header[18],header[19]]);
    match std::env::consts::ARCH{"x86_64"=>header[4]==2&&machine==62,"aarch64"=>header[4]==2&&machine==183,"x86"=>header[4]==1&&machine==3,"arm"=>header[4]==1&&machine==40,_=>false}
}
fn verified(path:&Path,digest:&str)->Result<bool,String>{
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !meta.is_file()||meta.len()>MAX_BYTES{return Err("Invalid AppImage file.".into());}
    let mut file=crate::open_regular_file(path)?;
    let mut header=[0u8;20];file.read_exact(&mut header).map_err(|e|e.to_string())?;
    if !header_valid(&header){return Ok(false);}
    let mut sha=Sha256::new();sha.update(header);let mut buf=[0u8;65536];let mut bytes=20u64;let deadline=Instant::now()+Duration::from_secs(120);
    loop{if Instant::now()>=deadline{return Err("AppImage verification timed out.".into());}let n=file.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;if bytes>MAX_BYTES||bytes>meta.len(){return Err("AppImage changed during verification.".into());}sha.update(&buf[..n]);}
    Ok(bytes==meta.len()&&format!("{:x}",sha.finalize())==digest)
}
fn stage(source:&Path,dest:&Path,digest:&str)->Result<(),String>{
    let mut input=crate::open_regular_file(source)?;let mut output=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dest).map_err(|e|e.to_string())?;
    let mut header=[0u8;20];input.read_exact(&mut header).map_err(|e|e.to_string())?;
    if !header_valid(&header){return Err("The file is not a supported native type-2 AppImage.".into());}
    output.write_all(&header).map_err(|e|e.to_string())?;let mut sha=Sha256::new();sha.update(header);let mut total=20u64;let mut buffer=[0u8;65536];let deadline=Instant::now()+Duration::from_secs(120);
    loop{if Instant::now()>=deadline{return Err("AppImage staging timed out.".into());}let n=input.read(&mut buffer).map_err(|e|e.to_string())?;if n==0{break;}total+=n as u64;if total>MAX_BYTES{return Err("AppImage exceeds managed package limit.".into());}sha.update(&buffer[..n]);output.write_all(&buffer[..n]).map_err(|e|e.to_string())?;}
    if format!("{:x}",sha.finalize())!=digest{return Err("AppImage checksum mismatch.".into());}
    output.set_permissions(fs::Permissions::from_mode(0o700)).and_then(|_|output.sync_all()).map_err(|e|e.to_string())?;Ok(())
}
fn promote(m:&mut Manifest,p:Package,retention:u8){
    m.packages.retain(|v|v.digest!=p.digest);m.retired.retain(|v|v.digest!=p.digest);
    m.current=Some(p.digest.clone());m.packages.insert(0,p);
    while m.packages.len()>retention as usize+1{if let Some(old)=m.packages.pop(){m.retired.push(old);}}
    m.pending=None;
}
fn trim_budget(m:&mut Manifest,store:&Path,budget_gib:u16){
    let limit=(budget_gib as u64)*1024*1024*1024;
    let mut retained=0usize;let mut total=0u64;let mut kept=Vec::new();
    for package in std::mem::take(&mut m.packages){
        if m.current.as_ref()==Some(&package.digest){kept.push(package);continue;}
        let size=fs::symlink_metadata(package_path(store,&package.digest)).ok().filter(|v|v.is_file()&&!v.file_type().is_symlink()).map(|v|v.len());
        // Always preserve the newest rollback. Unknown metadata stays retained for review.
        let keep=retained==0||size.is_none()||total.saturating_add(size.unwrap_or(0))<=limit;
        if keep{retained+=1;total=total.saturating_add(size.unwrap_or(0));kept.push(package);}else{m.retired.push(package);}
    }
    m.packages=kept;
}
fn recover(root:&Path,store:&Path,m:&mut Manifest)->Result<(),String>{
    let Some(p)=m.pending.clone()else{return Ok(());};
    let final_path=package_path(store,&p.package.digest);let stage_path=store.join("stage.partial");
    if final_path.exists(){
        if !verified(&final_path,&p.package.digest)?{return Err("Pending AppImage has changed; recovery blocked.".into());}
        if stage_path.exists(){crate::check_regular_file(&stage_path)?;fs::remove_file(&stage_path).map_err(|e|e.to_string())?;}
    }else if stage_path.exists()&&verified(&stage_path,&p.package.digest).unwrap_or(false){
        fs::rename(&stage_path,&final_path).map_err(|e|e.to_string())?;
        fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    }else{
        if stage_path.exists(){crate::check_regular_file(&stage_path)?;fs::remove_file(&stage_path).map_err(|e|e.to_string())?;}
        m.pending=None;return write_manifest(root,m);
    }
    promote(m,p.package,p.retention);trim_budget(m,store,p.budget_gib);write_manifest(root,m)
}
fn running(path:&Path)->Result<bool,String>{
    let uid=user_id()?;let expected=path_text(path)?.as_bytes();let deadline=Instant::now()+Duration::from_secs(5);let mut unknown=false;
    for (count,item) in fs::read_dir("/proc").map_err(|_|"Process inventory unavailable.")?.enumerate(){
        if count>32768||Instant::now()>=deadline{return Err("Process inventory incomplete.".into());}
        let Ok(item)=item else{unknown=true;continue;};let name=item.file_name();let Some(pid)=name.to_str().and_then(|s|s.parse::<u32>().ok())else{continue;};if pid==std::process::id(){continue;}
        let Ok(meta)=item.metadata()else{continue;};if meta.uid()!=uid{continue;}
        let dir=item.path();
        match fs::read_link(dir.join("exe")){Ok(exe) if exe==path=>return Ok(true),Ok(_)=>(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>unknown=true}
        match fs::File::open(dir.join("environ")){
            Ok(file)=>{let mut data=Vec::new();if file.take(1024*1024+1).read_to_end(&mut data).is_err()||data.len()>1024*1024{unknown=true;continue;}if data.split(|b|*b==0).any(|entry|entry.strip_prefix(b"APPIMAGE=")==Some(expected)){return Ok(true);}},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),Err(_)=>unknown=true,
        }
    }
    if unknown{Err("Cannot confirm that the managed AppImage is stopped.".into())}else{Ok(false)}
}
fn cleanup(root:&Path,store:&Path,m:&mut Manifest)->Result<(),String>{
    let old=m.retired.clone();
    for p in old.into_iter().take(2){
        let path=package_path(store,&p.digest);
        if path.exists(){
            if running(&path)!=Ok(false)||verified(&path,&p.digest)!=Ok(true){continue;}
            if fs::remove_file(&path).is_err(){continue;}
        }
        m.retired.retain(|r|r.digest!=p.digest);
    }
    write_manifest(root,m)
}
pub(crate) struct StoragePackage{pub path:PathBuf,pub digest:String,pub active:bool}
pub(crate) struct StorageInfo{pub root:PathBuf,pub store:PathBuf,pub packages:Vec<StoragePackage>}
pub(crate) fn storage_info(raw:&str,url:&str)->Result<StorageInfo,String>{
    let root=directory(raw,false)?;let m=read_manifest(&root,url)?;
    if m.pending.is_some(){return Err("AppImage transaction requires recovery.".into());}
    let store=root.join(STORE);safe_owned_directory(&store,user_id()?,fs::metadata(&root).map_err(|e|e.to_string())?.dev())?;
    let packages=m.packages.iter().chain(&m.retired).map(|p|StoragePackage{path:package_path(&store,&p.digest),digest:p.digest.clone(),active:m.current.as_ref()==Some(&p.digest)}).collect();
    Ok(StorageInfo{root,store,packages})
}
fn state(store:&Path,m:&Manifest)->PortableState{
    let active=m.current.as_ref().and_then(|d|m.packages.iter().find(|p|&p.digest==d));
    let snapshots=m.packages.iter().filter(|p|m.current.as_ref()!=Some(&p.digest)).map(|p|RollbackSnapshot{id:p.digest.clone(),version:p.version.clone()}).collect::<Vec<_>>();
    PortableState{version:active.map(|p|p.version.clone()),executable:active.and_then(|p|{let path=package_path(store,&p.digest);crate::check_regular_file(&path).ok().map(|_|path.to_string_lossy().into_owned())}),rollback:!snapshots.is_empty(),snapshots,is_self:None,running:None,process_ids:vec![],cleanup_pending:Some(m.retired.len())}
}
pub(super) fn run(input:Value)->Result<PortableState,String>{
    let field=|key:&str|input.get(key).and_then(Value::as_str).ok_or("Missing AppImage operation field.");
    let op=field("operation")?;let url=field("sourceUrl")?;
    let root=directory(field("directory")?,op=="install")?;
    if !root.exists(){return if op=="status"{Ok(empty_state())}else{Err("Managed AppImage directory does not exist.".into())};}
    let marker=root.join(MARKER);let store=root.join(STORE);
    if !marker.exists(){
        if fs::read_dir(&root).map_err(|e|e.to_string())?.next().is_some(){return Err("Non-empty directory is not managed; adoption requires explicit ownership review.".into());}
        if op=="status"{return Ok(empty_state());}
        if op!="install"{return Err("No managed AppImage installed.".into());}
        write_manifest(&root,&Manifest{schema:1,source_url:url.into(),directory:path_text(&root)?.into(),current:None,packages:vec![],retired:vec![],pending:None})?;
    }
    let mut m=read_manifest(&root,url)?;
    if !store.exists(){if op!="install"&&m.current.is_some(){return Err("Managed package store is missing.".into());}fs::DirBuilder::new().create(&store).map_err(|e|e.to_string())?;fs::set_permissions(&store,fs::Permissions::from_mode(0o700)).map_err(|e|e.to_string())?;}
    safe_owned_directory(&store,user_id()?,fs::metadata(&root).map_err(|e|e.to_string())?.dev())?;
    let lock_path=store.join("lock");if lock_path.exists(){crate::check_regular_file(&lock_path)?;}
    let lock=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(lock_path).map_err(|e|e.to_string())?;
    lock.try_lock().map_err(|_|"Another AppImage operation is active.")?;
    m=read_manifest(&root,url)?;
    if op=="relocate"{
        if m.pending.is_some()||m.current.is_none(){return Err("Finish recovery and install a managed version before relocation.".into());}
        let dest=directory(field("destination")?,false)?;
        let mut target=m.clone();target.directory=path_text(&dest)?.into();
        let raw=serde_json::to_vec(&target).map_err(|e|e.to_string())?;
        let packages=m.packages.iter().chain(&m.retired).collect::<Vec<_>>();
        let names=packages.iter().map(|p|format!("{}.AppImage",p.digest)).collect::<HashSet<_>>();
        let deadline=Instant::now()+Duration::from_secs(180);
        let expected_manifest=serde_json::to_vec(&m).map_err(|e|e.to_string())?;
        let verified_all=||->Result<(),String>{
            if serde_json::to_vec(&read_manifest(&root,url)?).map_err(|e|e.to_string())?!=expected_manifest{
                return Err("The original managed manifest changed.".into());
            }
            for p in &packages{
                if Instant::now()>=deadline{return Err("Relocation verification timed out.".into());}
                let path=package_path(&store,&p.digest);
                if running(&path)?||!verified(&path,&p.digest)?{return Err("Close all retained packages and repair modified files before relocation.".into());}
            }Ok(())
        };
        let moved=super::relocate_linux::relocate(&root,field("destination")?,url,MARKER,STORE,&raw,&names,deadline,verified_all)?;
        let manifest=read_manifest(&moved,url)?;
        return Ok(state(&moved.join(STORE),&manifest));
    }
    recover(&root,&store,&mut m)?;
    if op=="status"||op=="open-folder"{return Ok(state(&store,&m));}
    if op=="launch"{
        let mut state=state(&store,&m);
        let digest=m.current.as_deref().ok_or("No managed AppImage installed.")?;let path=package_path(&store,digest);
        if !verified(&path,digest)?{return Err("Managed AppImage was modified; verification failed.".into());}
        state.running=Some(running(&path)?);return Ok(state);
    }
    if !matches!(op,"install"|"rollback"|"uninstall"){return Err("Unsupported managed AppImage operation.".into());}
    if let Some(digest)=m.current.as_deref(){if running(&package_path(&store,digest))?{return Err("Close the managed AppImage before changing its version.".into());}}
    let retention=validate_retention(input.get("retention").and_then(Value::as_u64).map(|v|u8::try_from(v).unwrap_or(0)))?;
    let budget_gib=validate_retention_budget(input.get("retentionBudgetGiB").and_then(Value::as_u64).map(|v|u16::try_from(v).unwrap_or(0)))?;
    cleanup(&root,&store,&mut m)?;
    if op=="install"{
        if m.packages.len()+m.retired.len()>=MAX_PACKAGES{return Err("Retained package budget reached; unresolved cleanup must be reviewed.".into());}
        if input.get("executable").and_then(Value::as_str).is_some_and(|v|!v.is_empty()){return Err("AppImage executable is determined by the verified package.".into());}
        let digest=field("sha256")?.to_ascii_lowercase();let version=field("version")?;
        if !digest_valid(&digest)||!version_valid(version){return Err("Invalid AppImage package identity.".into());}
        if input.get("repair").and_then(Value::as_bool)==Some(true)&&(!m.current.as_ref().is_some_and(|d|d==&digest)||!m.packages.iter().any(|p|p.digest==digest&&p.version==version)){return Err("Repair requires the exact installed AppImage version and digest.".into());}
        let package=Package{digest:digest.clone(),version:version.into()};
        m.pending=Some(Pending{package,retention,budget_gib});write_manifest(&root,&m)?;
        let final_path=package_path(&store,&digest);let stage_path=store.join("stage.partial");
        if final_path.exists()&&!verified(&final_path,&digest)?{
            m.pending=None;write_manifest(&root,&m)?;return Err("Existing AppImage content was modified. Move it aside explicitly before repair; it will not be overwritten.".into());
        }
        if !final_path.exists(){
            if let Err(error)=stage(Path::new(field("archive")?),&stage_path,&digest){
                if stage_path.exists()&&crate::check_regular_file(&stage_path).is_ok(){let _=fs::remove_file(&stage_path);}
                m.pending=None;write_manifest(&root,&m)?;return Err(error);
            }
        }
        recover(&root,&store,&mut m)?;
        if m.current.as_deref()!=Some(&digest){return Err("AppImage staging was not committed.".into());}
    }else if op=="rollback"{
        let requested=input.get("snapshotId").and_then(Value::as_str).unwrap_or("previous");
        let p=m.packages.iter().find(|p|m.current.as_ref()!=Some(&p.digest)&&(requested=="previous"||requested==p.digest)).cloned().ok_or("Requested retained AppImage is unavailable.")?;
        if !verified(&package_path(&store,&p.digest),&p.digest)?{return Err("Retained AppImage was modified.".into());}
        promote(&mut m,p,retention);trim_budget(&mut m,&store,budget_gib);write_manifest(&root,&m)?;
    }else{
        m.current=None;
        while m.packages.len()>retention as usize{if let Some(p)=m.packages.pop(){m.retired.push(p);}}
        trim_budget(&mut m,&store,budget_gib);write_manifest(&root,&m)?;
    }
    cleanup(&root,&store,&mut m)?;
    Ok(state(&store,&m))
}
#[cfg(test)]mod tests{use super::*;
#[test]fn atomic_selection_keeps_retained_and_retired_separate(){
 let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:"/home/user/app".into(),current:None,packages:vec![],retired:vec![],pending:None};
 let p=|v:&str|Package{digest:v.repeat(64),version:v.into()};
 promote(&mut m,p("a"),1);promote(&mut m,p("b"),1);promote(&mut m,p("c"),1);
 assert_eq!(m.current,Some("c".repeat(64)));assert_eq!(m.packages.len(),2);assert_eq!(m.retired[0],p("a"));
 promote(&mut m,p("b"),1);assert_eq!(m.current,Some("b".repeat(64)));assert_eq!(m.packages.len(),2);
}
#[test]fn rejects_unverified_package_shapes(){assert!(!header_valid(b"not an executable"));assert!(!digest_valid("../app"));assert!(digest_valid(&"a".repeat(64)));}
}
