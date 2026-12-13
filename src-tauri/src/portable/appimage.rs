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
#[derive(Debug)]
struct Mount{point:PathBuf,root:String,device:String,kind:String}
fn mount_path(raw:&str)->Result<String,String>{
    let mut bytes=Vec::new();let mut i=0;let raw=raw.as_bytes();
    while i<raw.len(){
        if raw[i]!=b'\\'{bytes.push(raw[i]);i+=1;continue}
        let escape=raw.get(i+1..i+4).ok_or("Malformed mount path.")?;
        bytes.push(match escape{b"040"=>b' ',b"011"=>b'\t',b"012"=>b'\n',b"134"=>b'\\',_=>return Err("Unknown mount escape.".into())});i+=4;
    }
    String::from_utf8(bytes).map_err(|_|"Non-Unicode mount inventory.".into())
}
fn parse_mounts(raw:&str)->Result<Vec<Mount>,String>{
    let mut mounts=Vec::new();
    for line in raw.lines(){
        let (left,right)=line.split_once(" - ").ok_or("Malformed mount inventory.")?;
        let fields=left.split_whitespace().collect::<Vec<_>>();
        let kind=right.split_whitespace().next().ok_or("Missing filesystem type.")?;
        if fields.len()<6||mounts.len()>=16384{return Err("Invalid mount inventory.".into());}
        let point=PathBuf::from(mount_path(fields[4])?);
        if !point.is_absolute(){return Err("Invalid mount point.".into());}
        mounts.push(Mount{point,root:mount_path(fields[3])?,device:fields[2].into(),kind:kind.into()});
    }
    if mounts.is_empty(){return Err("Mount inventory unavailable.".into());}Ok(mounts)
}
fn local_kind(kind:&str)->bool{matches!(kind,"ext2"|"ext3"|"ext4"|"xfs"|"btrfs"|"f2fs"|"zfs")}
fn fixed_mount(mount:&Mount)->bool{
    if mount.root!="/"||!local_kind(&mount.kind){return false;}
    let Some((major,minor))=mount.device.split_once(':')else{return false;};
    if major.parse::<u32>().is_err()||minor.parse::<u32>().is_err(){return false;}
    let Ok(device)=fs::canonicalize(Path::new("/sys/dev/block").join(&mount.device))else{return false;};
    if !device.starts_with("/sys/devices")||device.starts_with("/sys/devices/virtual")||device.components().any(|c|c.as_os_str().to_string_lossy().starts_with("usb")){return false;}
    // Require a native block device with explicit non-removable evidence.
    device.ancestors().take_while(|p|p.starts_with("/sys/devices")).find_map(|p|fs::read_to_string(p.join("removable")).ok()).is_some_and(|s|s.trim()=="0")
}
fn mount_inventory()->Result<Vec<Mount>,String>{
    let mut raw=String::new();
    fs::File::open("/proc/self/mountinfo").map_err(|_|"Mount inventory unavailable.")?.take(1024*1024+1).read_to_string(&mut raw).map_err(|_|"Mount inventory unavailable.")?;
    if raw.len()>1024*1024{return Err("Mount inventory too large.".into());}parse_mounts(&raw)
}
fn covering_mount<'a>(mounts:&'a [Mount],path:&Path)->Result<&'a Mount,String>{
    let mut candidates=mounts.iter().filter(|m|path.starts_with(&m.point)).collect::<Vec<_>>();
    candidates.sort_by_key(|m|std::cmp::Reverse(m.point.components().count()));
    let first=candidates.first().ok_or("No covering filesystem.")?;
    if candidates.get(1).is_some_and(|m|m.point==first.point){return Err("Ambiguous stacked mount.".into());}Ok(*first)
}
// Read-only inventory may inspect user-selected local filesystems, but must
// reject network, automount and unknown mounts before path traversal.
fn check_inventory_mounts(mounts:&[Mount],path:&Path)->Result<(),String>{
    let mut seen=HashSet::new();
    if !path.is_absolute(){return Err("Inventory requires an absolute path.".into());}
    for mount in mounts.iter().filter(|m|path.starts_with(&m.point)){
        if !seen.insert(&mount.point)||!(local_kind(&mount.kind)||matches!(mount.kind.as_str(),"tmpfs"|"vfat"|"exfat"|"ntfs3")){
            return Err("Remote, ambiguous or unsupported inventory filesystem.".into());
        }
    }
    covering_mount(mounts,path)?;
    Ok(())
}
pub(crate) fn validate_inventory_mount(path:&Path)->Result<(),String>{
    check_inventory_mounts(&mount_inventory()?,path)
}
pub(super) fn directory(raw:&str,create:bool)->Result<PathBuf,String>{
    let root=PathBuf::from(raw);
    if !root.is_absolute()||root.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Invalid AppImage directory.".into());}
    let home=std::env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Home directory unavailable.")?;
    if fs::canonicalize(&home).map_err(|e|e.to_string())?!=home{return Err("Home directory must have a canonical, non-linked path.".into());}
    let suffix=root.strip_prefix(&home).map_err(|_|"Choose an app-specific directory below your home directory.")?;
    if suffix.components().count()<1{return Err("The home directory cannot be managed as an app.".into());}
    let mounts=mount_inventory()?;
    let home_mount=covering_mount(&mounts,&home)?;
    if !local_kind(&home_mount.kind){return Err("Home filesystem is not a supported local filesystem.".into());}
    let uid=user_id()?;let mut dev=fs::metadata(&home).map_err(|e|e.to_string())?.dev();safe_owned_directory(&home,uid,dev)?;
    let mut path=home;
    for part in suffix.components(){
        if !matches!(part,Component::Normal(_)){return Err("Invalid directory component.".into());}
        let name=part.as_os_str().to_string_lossy();
        if name.starts_with(".updainium-"){return Err("Reserved managed package directory.".into());}
        if path.join(MARKER).exists()||path.join(super::unix_archive::MARKER).exists(){return Err("Choose a directory outside an existing managed application.".into());}
        path.push(part.as_os_str());
        let exact=mounts.iter().filter(|m|m.point==path).collect::<Vec<_>>();
        if !exact.is_empty(){
            if exact.len()!=1||path==root||!fixed_mount(exact[0]){return Err("Only dedicated folders below supported fixed local mounts are eligible.".into());}
            let next=fs::symlink_metadata(&path).map_err(|e|e.to_string())?.dev();
            if next==dev{return Err("Bind or same-device mount traversal is not supported.".into());}dev=next;
        }
        match fs::symlink_metadata(&path){
            Ok(_)=>safe_owned_directory(&path,uid,dev)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
                if create{fs::DirBuilder::new().create(&path).map_err(|e|e.to_string())?;safe_owned_directory(&path,uid,dev)?;}
            },
            Err(e)=>return Err(e.to_string()),
        }
    }
    if mounts.iter().any(|m|m.point.starts_with(&path)){return Err("A managed installation cannot contain a mount point.".into());}
    Ok(path)
}
pub(super) fn reject_nested_mounts(root:&Path)->Result<(),String>{
    if mount_inventory()?.iter().any(|m|m.point.starts_with(root)){return Err("Cleanup cannot traverse a mount point.".into());}Ok(())
}
pub(super) fn validate_root(raw:&str)->Result<String,String>{
    let root=directory(raw,false)?;
    if !root.is_dir()||root.join(MARKER).exists()||root.join(super::unix_archive::MARKER).exists(){return Err("Choose an existing application root outside managed apps.".into());}
    Ok(path_text(&root)?.into())
}
fn empty_state()->PortableState{PortableState{version:None,executable:None,rollback:false,snapshots:vec![],is_self:None,running:None,process_ids:vec![],cleanup_pending:None}}
fn read_manifest(root:&Path,url:&str)->Result<Manifest,String>{
    let path=root.join(MARKER);
    let meta=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
    if !meta.is_file()||meta.uid()!=user_id()?||meta.nlink()!=1||meta.mode()&0o022!=0||meta.len()>MAX_MANIFEST{return Err("Unsafe or oversized AppImage manifest.".into());}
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
    if meta.len()<20{return Ok(false);}
    let mut header=[0u8;20];file.read_exact(&mut header).map_err(|e|e.to_string())?;
    if !header_valid(&header){return Ok(false);}
    let mut sha=Sha256::new();sha.update(header);let mut buf=[0u8;65536];let mut bytes=20u64;let deadline=Instant::now()+Duration::from_secs(120);
    loop{if Instant::now()>=deadline{return Err("AppImage verification timed out.".into());}let n=file.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;if bytes>MAX_BYTES||bytes>meta.len(){return Err("AppImage changed during verification.".into());}sha.update(&buf[..n]);}
    Ok(bytes==meta.len()&&format!("{:x}",sha.finalize())==digest)
}
pub(crate) fn review_import(original:&Path,archive:&Path,expected:&str,deadline:Instant,control:&impl Fn()->Result<(),String>)->Result<crate::adoption::ImportEvidence,String>{
    let hash=|path:&Path,local:bool|->Result<String,String>{
        control()?;
        let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
        if !m.is_file()||m.nlink()!=1||m.uid()!=user_id()?||m.mode()&0o7022!=0||m.len()>MAX_BYTES||local&&m.mode()&0o100==0{return Err("Unsafe or non-executable AppImage file.".into());}
        let mut file=crate::open_regular_file(path)?;
        let opened=file.metadata().map_err(|e|e.to_string())?;
        if opened.ino()!=m.ino()||opened.dev()!=m.dev(){return Err("AppImage changed during review.".into());}
        let mut header=[0u8;20];file.read_exact(&mut header).map_err(|e|e.to_string())?;
        if !header_valid(&header){return Err("Unsupported AppImage architecture or format.".into());}
        let mut sha=Sha256::new();sha.update(header);let mut bytes=20u64;let mut buf=[0u8;65536];
        loop{control()?;if Instant::now()>=deadline{return Err("AppImage import timed out.".into());}
            let n=file.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;
            if bytes>m.len()||bytes>MAX_BYTES{return Err("AppImage changed during review.".into());}sha.update(&buf[..n]);}
        let after=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
        if bytes!=m.len()||after.ino()!=m.ino()||after.dev()!=m.dev()||after.mtime()!=m.mtime()||after.mtime_nsec()!=m.mtime_nsec(){return Err("AppImage changed during review.".into());}
        Ok(format!("{:x}",sha.finalize()))
    };
    if hash(original,true)?!=expected||hash(archive,false)?!=expected{return Err("Original or downloaded AppImage does not match the published checksum.".into());}
    let name=original.file_name().and_then(|v|v.to_str()).ok_or("Invalid AppImage filename.")?;
    Ok(crate::adoption::ImportEvidence{owned_count:1,extra_count:0,owned_sample:vec![name.into()],extra_sample:vec![],fingerprint:expected.into()})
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
fn recovery_file_exists(path:&Path)->Result<bool,String>{
    match fs::symlink_metadata(path){
        Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>Ok(true),
        Ok(_)=>Err("Pending AppImage path is not a regular file; recovery blocked.".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e.to_string()),
    }
}
fn recover(root:&Path,store:&Path,m:&mut Manifest)->Result<(),String>{
    recover_with_running(root,store,m,&running)
}
fn require_previous_stopped(store:&Path,m:&Manifest,observe:&impl Fn(&Path)->Result<bool,String>)->Result<(),String>{
    if let Some(active)=m.current.as_deref(){
        if observe(&package_path(store,active))?{return Err("Close the previously active AppImage before completing recovery.".into());}
    }
    Ok(())
}
fn recover_with_running(root:&Path,store:&Path,m:&mut Manifest,observe:&impl Fn(&Path)->Result<bool,String>)->Result<(),String>{
    let Some(p)=m.pending.clone()else{return Ok(());};
    let final_path=package_path(store,&p.package.digest);let stage_path=store.join("stage.partial");
    if recovery_file_exists(&final_path)?{
        if !verified(&final_path,&p.package.digest)?{return Err("Pending AppImage has changed; recovery blocked.".into());}
        require_previous_stopped(store,m,observe)?;
        if recovery_file_exists(&stage_path)?{crate::check_regular_file(&stage_path)?;fs::remove_file(&stage_path).map_err(|e|e.to_string())?;}
    }else if recovery_file_exists(&stage_path)?&&verified(&stage_path,&p.package.digest)?{
        require_previous_stopped(store,m,observe)?;
        fs::rename(&stage_path,&final_path).map_err(|e|e.to_string())?;
        fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    }else{
        if recovery_file_exists(&stage_path)?{crate::check_regular_file(&stage_path)?;fs::remove_file(&stage_path).map_err(|e|e.to_string())?;}
        m.pending=None;return write_manifest(root,m);
    }
    require_previous_stopped(store,m,observe)?;
    promote(m,p.package,p.retention);trim_budget(m,store,p.budget_gib);write_manifest(root,m)
}
pub(super) fn running(path:&Path)->Result<bool,String>{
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
fn retired_evidence(store:&Path,p:&Package,deadline:Instant)->Result<(u64,String),String>{
    let path=package_path(store,&p.digest);
    if running(&path)?{return Err("Retired AppImage is still running.".into());}
    let mut file=crate::open_regular_file(&path)?;let mut header=[0u8;20];file.read_exact(&mut header).map_err(|e|e.to_string())?;
    if !header_valid(&header){return Err("Invalid retired AppImage header.".into());}
    super::relocate_unix::retired_file_evidence(&path,&p.digest,deadline)
}
fn remove_retired_file(store:&Path,p:&Package,revision:Option<&str>,deadline:Instant)->Result<(),String>{
    let path=package_path(store,&p.digest);
    let (_,observed)=retired_evidence(store,p,deadline)?;
    if revision.is_some_and(|expected|observed!=expected){return Err("Retired AppImage changed; review again.".into());}
    fs::remove_file(&path).map_err(|e|e.to_string())?;
    fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())
}
fn cleanup(root:&Path,store:&Path,m:&mut Manifest)->Result<(),String>{
    let deadline=Instant::now()+Duration::from_secs(30);
    let mut blocked=0usize;
    for p in m.retired.clone().into_iter().take(2){
        if Instant::now()>=deadline{break;}
        let candidate_deadline=deadline.min(Instant::now()+Duration::from_secs(10));
        match fs::symlink_metadata(package_path(store,&p.digest)){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
            Ok(_)=>{
                if remove_retired_file(store,&p,None,candidate_deadline).is_err(){blocked+=1;continue;}
            },
            _=>{blocked+=1;continue;},
        }
        m.retired.retain(|r|r.digest!=p.digest);
    }
    super::rotate_retired(&mut m.retired,blocked);
    write_manifest(root,m)
}
fn locked_uninstalled(raw:&str,url:&str)->Result<(PathBuf,PathBuf,fs::File,Manifest),String>{
    let root=directory(raw,false)?;let store=root.join(STORE);
    let dev=fs::metadata(&root).map_err(|e|e.to_string())?.dev();
    read_manifest(&root,url)?;
    let lock=super::relocate_unix::operation_lock(&root,STORE,dev)?.ok_or("Managed package store is missing.")?;
    let m=read_manifest(&root,url)?;
    if m.current.is_some()||m.pending.is_some(){return Err("Verified uninstall and no pending transaction are required.".into());}
    Ok((root,store,lock,m))
}
pub(super) fn retired_candidates(raw:&str,url:&str)->Result<Vec<super::RetiredCandidate>,String>{
    let (_root,store,_lock,m)=locked_uninstalled(raw,url)?;
    let deadline=Instant::now()+Duration::from_secs(30);
    let mut rows=vec![];
    for p in &m.retired{
        if rows.len()>=8||Instant::now()>=deadline{break;}
        let candidate_deadline=deadline.min(Instant::now()+Duration::from_secs(3));
        if let Ok((bytes,revision))=retired_evidence(&store,p,candidate_deadline){
            rows.push(super::RetiredCandidate{id:p.digest.clone(),path:package_path(&store,&p.digest),bytes,revision});
        }
    }Ok(rows)
}
pub(super) fn remove_retired(raw:&str,url:&str,id:&str,revision:&str)->Result<(),String>{
    let (root,store,_lock,mut m)=locked_uninstalled(raw,url)?;
    let p=m.retired.iter().find(|p|p.digest==id).cloned().ok_or("Retired package is not eligible.")?;
    remove_retired_file(&store,&p,Some(revision),Instant::now()+Duration::from_secs(120))?;
    m.retired.retain(|p|p.digest!=id);write_manifest(&root,&m)
}
pub(super) fn reclaim_evidence(root:&Path,url:&str,original:&str)->Result<(String,Vec<String>),String>{
    let mut m=read_manifest(root,url)?;
    if m.pending.is_some()||m.current.is_none(){return Err("Destination no longer has a confirmed active AppImage.".into());}
    let packages=m.packages.iter().chain(&m.retired).map(|p|p.digest.clone()).collect();
    m.directory=original.into();
    let raw=serde_json::to_vec(&m).map_err(|e|e.to_string())?;
    Ok((format!("{:x}",Sha256::digest(raw)),packages))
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
    if input["freshImport"].as_bool()==Some(true)&&fs::symlink_metadata(&marker).is_ok(){return Err("Import destination is already managed.".into());}
    if !marker.exists(){
        if fs::read_dir(&root).map_err(|e|e.to_string())?.next().is_some(){return Err("Non-empty directory is not managed; adoption requires explicit ownership review.".into());}
        if op=="status"{return Ok(empty_state());}
        if op!="install"{return Err("No managed AppImage installed.".into());}
        let m=Manifest{schema:1,source_url:url.into(),directory:path_text(&root)?.into(),current:None,packages:vec![],retired:vec![],pending:None};
        validate(&m,&root,url)?;
        super::relocate_unix::initialize_record(&marker,&serde_json::to_vec(&m).map_err(|e|e.to_string())?)?;
    }
    let mut m=read_manifest(&root,url)?;
    if !super::relocate_unix::ensure_package_store(&store,op,!m.packages.is_empty()||!m.retired.is_empty()||m.pending.is_some())?{return Ok(empty_state());}
    safe_owned_directory(&store,user_id()?,fs::metadata(&root).map_err(|e|e.to_string())?.dev())?;
    let dev=fs::metadata(&root).map_err(|e|e.to_string())?.dev();
    let _lock=super::relocate_unix::operation_lock(&root,STORE,dev)?.ok_or("Managed AppImage store is missing.")?;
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
        let moved=super::relocate_unix::relocate(&root,field("destination")?,url,MARKER,STORE,&raw,&names,deadline,verified_all,|_|Ok(()))?;
        let manifest=read_manifest(&moved,url)?;
        return Ok(state(&moved.join(STORE),&manifest));
    }
    if op=="open-folder"{
        if m.pending.is_some()||m.current.is_none(){return Err("Finish recovery and install a managed version before opening its folder.".into());}
        return Ok(state(&store,&m));
    }
    recover(&root,&store,&mut m)?;
    if op=="status"{
        let mut observed=state(&store,&m);
        if op=="status"&&input["checkRunning"].as_bool()==Some(true){
            if let Some(digest)=m.current.as_deref(){observed.running=Some(running(&package_path(&store,digest))?);}
        }
        return Ok(observed);
    }
    if op=="launch"{
        let mut state=state(&store,&m);
        let digest=m.current.as_deref().ok_or("No managed AppImage installed.")?;let path=package_path(&store,digest);
        if !verified(&path,digest)?{return Err("Managed AppImage was modified; verification failed.".into());}
        state.running=Some(running(&path)?);return Ok(state);
    }
    if !matches!(op,"install"|"rollback"|"uninstall"){return Err("Unsupported managed AppImage operation.".into());}
    if let Some(digest)=m.current.as_deref(){if running(&package_path(&store,digest))?{return Err("Close the managed AppImage before changing its version.".into());}}
    if let Some(from)=input["automaticFrom"].as_str(){let digest=m.current.as_deref().ok_or("No managed AppImage installed.")?;if !m.packages.iter().any(|p|p.digest==digest&&p.version==from)||!verified(&package_path(&store,digest),digest)?{return Err("Automatic update requires an unchanged intact managed AppImage.".into());}}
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
#[cfg(test)]mod tests{use super::*;use std::os::unix::fs::DirBuilderExt;
#[test]fn atomic_selection_keeps_retained_and_retired_separate(){
 let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:"/home/user/app".into(),current:None,packages:vec![],retired:vec![],pending:None};
 let p=|v:&str|Package{digest:v.repeat(64),version:v.into()};
 promote(&mut m,p("a"),1);promote(&mut m,p("b"),1);promote(&mut m,p("c"),1);
 assert_eq!(m.current,Some("c".repeat(64)));assert_eq!(m.packages.len(),2);assert_eq!(m.retired[0],p("a"));
 promote(&mut m,p("b"),1);assert_eq!(m.current,Some("b".repeat(64)));assert_eq!(m.packages.len(),2);
}
#[test]fn appimage_import_verifies_both_files_and_never_mutates_original(){
 let nonce=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
 let root=std::env::temp_dir().join(format!("updainium-appimage-import-{}-{nonce}",std::process::id()));
 fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
 let original=root.join("existing.AppImage");let cached=root.join("cached.AppImage");
 let mut bytes=[0u8;32];bytes[..4].copy_from_slice(b"\x7fELF");bytes[5]=1;bytes[8..11].copy_from_slice(b"AI\x02");
 let (class,machine):(u8,u16)=match std::env::consts::ARCH{"x86_64"=>(2,62),"aarch64"=>(2,183),"x86"=>(1,3),"arm"=>(1,40),_=>{fs::remove_dir(root).unwrap();return;}};
 bytes[4]=class;bytes[18..20].copy_from_slice(&machine.to_le_bytes());
 fs::write(&original,bytes).unwrap();fs::set_permissions(&original,fs::Permissions::from_mode(0o700)).unwrap();fs::write(&cached,bytes).unwrap();
 let digest=format!("{:x}",Sha256::digest(bytes));let deadline=Instant::now()+Duration::from_secs(5);
 assert_eq!(review_import(&original,&cached,&digest,deadline,&||Ok(())).unwrap().owned_count,1);
 assert!(review_import(&original,&cached,&digest,deadline,&||Err("cancelled".into())).is_err());
 bytes[31]=1;fs::write(&cached,bytes).unwrap();
 assert!(review_import(&original,&cached,&digest,deadline,&||Ok(())).is_err());
 assert_eq!(fs::read(&original).unwrap()[31],0);
 fs::remove_dir_all(root).unwrap();
}
#[test]fn recovery_keeps_previous_selection_while_running_or_unknown(){
 let root=std::env::temp_dir().join(format!("updainium-appimage-running-recovery-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
 fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
 let store=root.join("store");fs::DirBuilder::new().mode(0o700).create(&store).unwrap();
 let mut bytes=[0u8;32];bytes[..4].copy_from_slice(b"\x7fELF");bytes[5]=1;bytes[8..11].copy_from_slice(b"AI\x02");
 let (class,machine):(u8,u16)=match std::env::consts::ARCH{"x86_64"=>(2,62),"aarch64"=>(2,183),"x86"=>(1,3),"arm"=>(1,40),_=>{fs::remove_dir_all(root).unwrap();return;}};
 bytes[4]=class;bytes[18..20].copy_from_slice(&machine.to_le_bytes());
 let old=Package{digest:"a".repeat(64),version:"1".into()};
 let next=Package{digest:format!("{:x}",Sha256::digest(bytes)),version:"2".into()};
 let previous_path=package_path(&store,&old.digest);
 let stage=store.join("stage.partial");fs::write(&stage,bytes).unwrap();
 let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:path_text(&root).unwrap().into(),current:Some(old.digest.clone()),packages:vec![old.clone()],retired:vec![],pending:Some(Pending{package:next.clone(),retention:1,budget_gib:1})};
 write_manifest(&root,&m).unwrap();
 assert!(recover_with_running(&root,&store,&mut m,&|p|{assert_eq!(p,previous_path);Ok(true)}).is_err());
 assert!(recover_with_running(&root,&store,&mut m,&|p|{assert_eq!(p,previous_path);Err("unknown".into())}).is_err());
 assert!(stage.exists());assert_eq!(read_manifest(&root,&m.source_url).unwrap().current,Some(old.digest.clone()));
 recover_with_running(&root,&store,&mut m,&|p|{assert_eq!(p,previous_path);Ok(false)}).unwrap();
 assert_eq!(m.current,Some(next.digest.clone()));assert!(m.pending.is_none());assert!(!stage.exists());
 assert!(package_path(&store,&next.digest).exists());fs::remove_dir_all(root).unwrap();
}
#[test]fn rejects_unverified_package_shapes(){assert!(!header_valid(b"not an executable"));assert!(!digest_valid("../app"));assert!(digest_valid(&"a".repeat(64)));}
}

#[cfg(test)]mod mount_tests{use super::*;
#[test]fn mount_inventory_parses_escaped_paths_and_chooses_specific_mount(){
 let mounts=parse_mounts("1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 8:2 / /home/me/Apps\\040Disk rw - xfs /dev/sda2 rw\n").unwrap();
 assert_eq!(covering_mount(&mounts,Path::new("/home/me/Apps Disk/app")).unwrap().device,"8:2");
 assert_eq!(covering_mount(&mounts,Path::new("/home/me/Apps Disk2/app")).unwrap().device,"8:1");
 assert!(mount_path("bad\\777").is_err());
 let stacked=parse_mounts("1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 8:2 / / rw - xfs /dev/sda2 rw\n").unwrap();
 assert!(covering_mount(&stacked,Path::new("/home")).is_err());
 assert!(!local_kind("nfs"));
 let mounts=parse_mounts("1 0 8:1 / / rw - ext4 /dev/sda1 rw\n2 1 0:1 / /mnt/remote rw - nfs remote:/ rw\n3 2 8:2 / /mnt/remote/local rw - xfs /dev/sdb1 rw\n4 1 0:2 / /tmp rw - tmpfs tmpfs rw\n").unwrap();
 assert!(check_inventory_mounts(&mounts,Path::new("/mnt/remote/local/game")).is_err());
 assert!(check_inventory_mounts(&mounts,Path::new("/mnt/remote2/game")).is_ok());
 assert!(check_inventory_mounts(&mounts,Path::new("/tmp/fixture")).is_ok());
 assert!(check_inventory_mounts(&stacked,Path::new("/home")).is_err());
}}

#[cfg(test)]
#[test]fn appimage_recovery_does_not_discard_unsafe_or_unreadable_stage(){
 let root=std::env::temp_dir().join(format!("updainium-appimage-recovery-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
 fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
 let store=root.join("store");fs::DirBuilder::new().mode(0o700).create(&store).unwrap();
 let package=Package{digest:"a".repeat(64),version:"1".into()};
 let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:path_text(&root).unwrap().into(),current:None,packages:vec![],retired:vec![],pending:Some(Pending{package,retention:1,budget_gib:1})};
 write_manifest(&root,&m).unwrap();let stage=store.join("stage.partial");
 std::os::unix::fs::symlink(root.join("missing"),&stage).unwrap();
 assert!(recover(&root,&store,&mut m).is_err());assert!(m.pending.is_some());assert!(fs::symlink_metadata(&stage).unwrap().file_type().is_symlink());
 assert!(read_manifest(&root,&m.source_url).unwrap().pending.is_some());
 fs::remove_file(&stage).unwrap();fs::write(&stage,b"partial").unwrap();
 recover(&root,&store,&mut m).unwrap();assert!(m.pending.is_none());assert!(!stage.exists());
 fs::remove_dir_all(root).unwrap();
}
