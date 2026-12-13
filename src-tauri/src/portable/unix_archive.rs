//! Managed Linux ZIP/TAR.GZ packages with immutable version directories and recoverable selection.
use super::{PortableState,RollbackSnapshot,validate_retention,validate_retention_budget};
use serde::{Serialize,Deserialize};
use serde_json::Value;
use sha2::{Sha256,Digest};
use std::{collections::{BTreeMap,HashSet},fs,io::{Read,Write},os::unix::fs::{MetadataExt,OpenOptionsExt,DirBuilderExt,PermissionsExt},path::{Path,PathBuf},time::{Instant,Duration,SystemTime,UNIX_EPOCH}};
pub(crate) const MARKER:&str=".updainium-archive.json";
const STORE:&str=".updainium-archive-packages";
const TREE:&str="tree.json";
const MAX_BYTES:u64=8*1024*1024*1024;
const MAX_ENTRIES:usize=100_000;
const MAX_RECORD:u64=8*1024*1024;
const MAX_PACKAGES:usize=64;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
struct Package{digest:String,version:String,format:String,launch:String,tree_digest:String,bytes:u64}
#[derive(Clone,Debug,Serialize,Deserialize)]
struct Pending{package:Package,retention:u8,budget:u16}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
struct Manifest{schema:u32,source_url:String,directory:String,current:Option<String>,packages:Vec<Package>,retired:Vec<Package>,pending:Option<Pending>}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
pub(crate) struct TreeEntry{pub path:String,pub directory:bool,pub bytes:u64,pub digest:Option<String>,pub executable:bool}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
struct Tree{schema:u32,launch:String,entries:Vec<TreeEntry>}
fn digest(s:&[u8])->String{format!("{:x}",Sha256::digest(s))}
fn valid_digest(s:&str)->bool{s.len()==64&&s.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
fn valid_version(s:&str)->bool{!s.is_empty()&&s.len()<=256&&!s.chars().any(char::is_control)}
fn path_text(p:&Path)->Result<&str,String>{p.to_str().ok_or("Non-UTF-8 managed archive path.".into())}
fn relative(s:&str)->Result<PathBuf,String>{
    if s.is_empty()||s.len()>4096||s.contains('\\')||s.split('/').count()>128{return Err("Invalid archive-relative path.".into());}
    let mut p=PathBuf::new();
    for c in s.split('/'){if c.is_empty()||matches!(c,"."|"..")||c.to_ascii_lowercase().starts_with(".updainium-")||c.chars().any(char::is_control){return Err("Unsafe archive-relative path.".into());}p.push(c);}
    Ok(p)
}
#[cfg(target_os="linux")]
fn uid()->Result<u32,String>{fs::metadata("/proc/self").map(|m|m.uid()).map_err(|_|"Current user unavailable.".into())}
#[cfg(target_os="macos")]
fn uid()->Result<u32,String>{Ok(unsafe{libc::geteuid()})}
#[cfg(target_os="linux")]
fn directory(raw:&str,create:bool)->Result<PathBuf,String>{super::appimage::directory(raw,create)}
#[cfg(target_os="macos")]
mod mac_mounts {
    use super::*;
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    fn field(raw:&[libc::c_char])->Result<&str,String>{
        let bytes=unsafe{std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(),raw.len())};
        std::ffi::CStr::from_bytes_until_nul(bytes).map_err(|_|"Invalid native filesystem field.".to_owned())?.to_str().map_err(|_|"Non-Unicode filesystem identity.".into())
    }
    fn stat(path:&Path)->Result<libc::statfs,String>{
        let c=CString::new(path.as_os_str().as_bytes()).map_err(|_|"Invalid filesystem path.")?;
        let mut st=std::mem::MaybeUninit::<libc::statfs>::uninit();
        if unsafe{libc::statfs(c.as_ptr(),st.as_mut_ptr())}!=0{return Err("Native filesystem information unavailable.".into());}
        Ok(unsafe{st.assume_init()})
    }
    fn local_writable(st:&libc::statfs)->Result<(),String>{
        if st.f_flags&(libc::MNT_LOCAL as u32)==0||
           st.f_flags&((libc::MNT_RDONLY|libc::MNT_IGNORE_OWNERSHIP|libc::MNT_SNAPSHOT) as u32)!=0||
           !matches!(field(&st.f_fstypename)?,"apfs"|"hfs"){return Err("Only writable local APFS/HFS volumes with ownership enabled are supported.".into());}
        Ok(())
    }
    fn entries()->Result<Vec<libc::statfs>,String>{
        const CAP:usize=4096;
        let mut entries=Vec::<libc::statfs>::with_capacity(CAP);
        let count=unsafe{libc::getfsstat(entries.as_mut_ptr(),(CAP*std::mem::size_of::<libc::statfs>()) as libc::c_int,libc::MNT_NOWAIT)};
        if count<=0||count as usize>=CAP{return Err("Native mount inventory unavailable or incomplete.".into());}
        unsafe{entries.set_len(count as usize);}
        Ok(entries)
    }
    pub(super) fn reject_nested(root:&Path)->Result<(),String>{
        for st in entries()?{
            let mount=Path::new(field(&st.f_mntonname)?);
            if !mount.is_absolute(){return Err("Invalid mount inventory.".into());}
            if mount.starts_with(root){return Err("Managed installation cannot contain a mount point.".into());}
        }Ok(())
    }
    pub(super) fn validate_inventory(path:&Path)->Result<(),String>{
        if !path.is_absolute(){return Err("Inventory requires an absolute path.".into());}
        let mut seen=std::collections::HashSet::new();
        let mut covered=false;
        for st in entries()?{
            let mount=Path::new(field(&st.f_mntonname)?);
            if !mount.is_absolute(){return Err("Invalid mount inventory.".into());}
            if !path.starts_with(mount){continue;}
            if !seen.insert(mount.to_path_buf())||st.f_flags&(libc::MNT_LOCAL as u32)==0||
               !matches!(field(&st.f_fstypename)?,"apfs"|"hfs"|"msdos"|"exfat"){
                return Err("Remote, ambiguous or unsupported inventory filesystem.".into());
            }
            covered=true;
        }
        if !covered{return Err("No covering local filesystem.".into());}
        Ok(())
    }
    fn disk_identity(s:&str)->bool{
        let Some(rest)=s.strip_prefix("disk")else{return false;};
        !rest.is_empty()&&rest.split('s').all(|part|!part.is_empty()&&part.bytes().all(|b|b.is_ascii_digit()))
    }
    fn confirmed_fixed(raw:&str,mount:&Path,device:&str)->Result<(),String>{
        let value=plist::Value::from_reader_xml(raw.as_bytes()).map_err(|_|"Unrecognized native disk information.")?;
        let info=value.as_dictionary().ok_or("Invalid native disk information.")?;
        let flag=|name:&str|info.get(name).and_then(plist::Value::as_boolean);
        let text=|name:&str|info.get(name).and_then(plist::Value::as_string);
        let node=text("DeviceNode").ok_or("Native device node missing.")?;
        let id=text("DeviceIdentifier").ok_or("Native device identifier missing.")?;
        if !disk_identity(id)||node!=format!("/dev/{id}")||node!=device||text("MountPoint")!=mount.to_str()||
           flag("Internal")!=Some(true)||flag("RemovableMedia")!=Some(false)||flag("Ejectable")!=Some(false)||
           flag("GlobalPermissionsEnabled")!=Some(true)||flag("RemovableMediaOrExternalDevice")==Some(true)||
           flag("SystemImage")==Some(true){return Err("The selected mount is not a verified fixed internal local volume.".into());}
        // A nonempty role is not a general application-data volume.
        for key in ["APFSVolumeRole","APFSVolumeRoles"]{
            if let Some(role)=info.get(key){
                let empty=role.as_string().is_some_and(str::is_empty)||role.as_array().is_some_and(|v|v.is_empty());
                if !empty{return Err("APFS role volumes are protected.".into());}
            }
        }
        Ok(())
    }
    pub(super) fn anchor(root:&Path,home:&Path)->Result<PathBuf,String>{
        if root.starts_with(home){
            local_writable(&stat(home)?)?;
            return Ok(home.to_path_buf());
        }
        let volumes=Path::new("/Volumes");
        let suffix=root.strip_prefix(volumes).map_err(|_|"Choose a managed directory below home or a verified fixed local volume.")?;
        let mut parts=suffix.components();
        let Some(std::path::Component::Normal(name))=parts.next()else{return Err("Select an app-specific volume directory.".into());};
        if parts.next().is_none(){return Err("A volume root cannot be managed as an app.".into());}
        let anchor=volumes.join(name);
        let system=fs::symlink_metadata(volumes).map_err(|e|e.to_string())?;
        let m=fs::symlink_metadata(&anchor).map_err(|e|e.to_string())?;
        if !system.is_dir()||system.file_type().is_symlink()||system.uid()!=0||system.mode()&0o022!=0||
           !m.is_dir()||m.file_type().is_symlink()||m.mode()&0o022!=0||!matches!(m.uid(),0)&&m.uid()!=uid()?||
           fs::canonicalize(&anchor).map_err(|e|e.to_string())?!=anchor{return Err("Unsafe or linked volume mount.".into());}
        let st=stat(&anchor)?;local_writable(&st)?;
        if Path::new(field(&st.f_mntonname)?)!=anchor{return Err("Selected volume is not an exact native mount point.".into());}
        let device=field(&st.f_mntfromname)?;
        if !device.strip_prefix("/dev/").is_some_and(disk_identity){return Err("Unsupported native mount device.".into());}
        let raw=crate::package_managers::query::run(Path::new("/usr/sbin/diskutil"),&["info".into(),"-plist".into(),path_text(&anchor)?.into()],Instant::now()+Duration::from_secs(8),false,None)?;
        confirmed_fixed(&raw,&anchor,device)?;
        Ok(anchor)
    }
    #[cfg(test)]mod tests{use super::*;
        #[test]fn fixed_volume_requires_exact_device_ownership_and_no_role(){
            let valid=r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>DeviceNode</key><string>/dev/disk4s1</string><key>DeviceIdentifier</key><string>disk4s1</string><key>MountPoint</key><string>/Volumes/Apps</string><key>Internal</key><true/><key>RemovableMedia</key><false/><key>Ejectable</key><false/><key>GlobalPermissionsEnabled</key><true/></dict></plist>"#;
            let mount=Path::new("/Volumes/Apps");
            assert!(confirmed_fixed(valid,mount,"/dev/disk4s1").is_ok());
            assert!(confirmed_fixed(valid,mount,"/dev/disk5s1").is_err());
            assert!(confirmed_fixed(&valid.replace("<key>Internal</key><true/>","<key>Internal</key><false/>"),mount,"/dev/disk4s1").is_err());
            assert!(confirmed_fixed(&valid.replace("</dict>","<key>APFSVolumeRole</key><string>System</string></dict>"),mount,"/dev/disk4s1").is_err());
        }
    }
}
#[cfg(target_os="macos")]
pub(super) fn reject_nested_mounts(root:&Path)->Result<(),String>{mac_mounts::reject_nested(root)}
#[cfg(target_os="macos")]
pub(crate) fn validate_inventory_mount(path:&Path)->Result<(),String>{mac_mounts::validate_inventory(path)}
#[cfg(target_os="macos")]
pub(super) fn directory(raw:&str,create:bool)->Result<PathBuf,String>{
    use std::path::Component;
    let root=PathBuf::from(raw);
    let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("Home unavailable.")?;
    if !root.is_absolute()||root.components().any(|c|matches!(c,Component::CurDir|Component::ParentDir))||fs::canonicalize(&home).map_err(|e|e.to_string())?!=home{return Err("Select a canonical app-specific local directory.".into());}
    let anchor=mac_mounts::anchor(&root,&home)?;
    let suffix=root.strip_prefix(&anchor).map_err(|_|"Invalid local volume path.")?;
    if suffix.components().count()<1{return Err("Home or a volume root itself cannot be managed.".into());}
    let dev=fs::metadata(&anchor).map_err(|e|e.to_string())?.dev();
    if anchor==home{owned_dir(&anchor,dev)?;}
    mac_mounts::reject_nested(&root)?;
    let mut path=anchor;
    for part in suffix.components(){
        if !matches!(part,Component::Normal(_))||part.as_os_str().to_string_lossy().starts_with(".updainium-")||path.join(MARKER).exists(){return Err("Invalid or nested managed directory.".into());}
        path.push(part.as_os_str());
        match fs::symlink_metadata(&path){Ok(_)=>owned_dir(&path,dev)?,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{if create{fs::DirBuilder::new().mode(0o700).create(&path).map_err(|e|e.to_string())?;owned_dir(&path,dev)?;}},Err(e)=>return Err(e.to_string())}
    }
    Ok(path)
}
#[cfg(target_os="macos")]
pub(super) fn validate_root(raw:&str)->Result<String,String>{
    let root=directory(raw,false)?;
    if !root.is_dir()||root.join(MARKER).exists(){return Err("Choose an existing application root outside managed apps.".into());}
    Ok(path_text(&root)?.into())
}
fn format_allowed(format:&str)->bool{if cfg!(target_os="macos"){matches!(format,"zip"|"dmg")}else{matches!(format,"zip"|"tar.gz")}}
fn owned_dir(path:&Path,dev:u64)->Result<(),String>{
    let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !m.is_dir()||m.file_type().is_symlink()||m.uid()!=uid()?||m.dev()!=dev||m.mode()&0o022!=0{return Err("Unsafe, shared, linked or mounted package directory.".into());}
    Ok(())
}
fn check(deadline:Instant)->Result<(),String>{if Instant::now()>=deadline{Err("Archive operation time budget exceeded.".into())}else{Ok(())}}
fn read_bounded(path:&Path,limit:u64)->Result<Vec<u8>,String>{
    let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if !m.is_file()||m.file_type().is_symlink()||m.uid()!=uid()?||m.nlink()!=1||m.mode()&0o022!=0||m.len()>limit{return Err("Unsafe or oversized managed record.".into());}
    let mut file=crate::open_regular_file(path)?;
    let before=file.metadata().map_err(|e|e.to_string())?;
    let same=|a:&fs::Metadata,b:&fs::Metadata|a.dev()==b.dev()&&a.ino()==b.ino()&&a.uid()==b.uid()&&a.mode()==b.mode()&&a.nlink()==b.nlink()&&a.len()==b.len()&&a.mtime()==b.mtime()&&a.mtime_nsec()==b.mtime_nsec()&&a.ctime()==b.ctime()&&a.ctime_nsec()==b.ctime_nsec();
    if !same(&m,&before){return Err("Managed record changed before reading.".into());}
    let mut raw=vec![];(&mut file).take(limit+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;
    let after=file.metadata().map_err(|e|e.to_string())?;
    if raw.len() as u64!=before.len()||!same(&before,&after){return Err("Managed record changed during reading.".into());}Ok(raw)
}
fn write_atomic(path:&Path,raw:&[u8])->Result<(),String>{
    if raw.len() as u64>MAX_RECORD{return Err("Managed record exceeds limit.".into());}
    let parent=path.parent().ok_or("Missing record parent.")?;
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
    let temp=parent.join(format!(".updainium-record-{}-{nonce}",std::process::id()));
    let mut f=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{
        f.write_all(raw).and_then(|_|f.sync_all()).map_err(|e|e.to_string())?;drop(f);
        fs::rename(&temp,path).map_err(|e|e.to_string())?;
        fs::File::open(parent).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;Ok(())
    })();if result.is_err(){let _=fs::remove_file(temp);}result
}
fn validate_package(p:&Package)->bool{valid_digest(&p.digest)&&valid_digest(&p.tree_digest)&&valid_version(&p.version)&&format_allowed(&p.format)&&relative(&p.launch).is_ok()&&p.bytes<=MAX_BYTES}
fn validate_manifest(m:&Manifest,root:&Path,url:&str)->Result<(),String>{
    if m.schema!=1||m.source_url!=url||m.directory!=path_text(root)?||m.packages.len()+m.retired.len()>MAX_PACKAGES{return Err("Archive manifest ownership or schema mismatch.".into());}
    let mut seen=HashSet::new();
    if m.packages.iter().chain(&m.retired).any(|p|!validate_package(p)||!seen.insert(&p.digest))||m.current.as_ref().is_some_and(|d|!m.packages.iter().any(|p|&p.digest==d)){return Err("Invalid archive package records.".into());}
    if let Some(p)=&m.pending{
        if !validate_package(&p.package)||!(1..=5).contains(&p.retention)||!(1..=128).contains(&p.budget)||
           m.packages.len()+m.retired.len()>=MAX_PACKAGES||
           m.packages.iter().chain(&m.retired).any(|existing|existing.digest==p.package.digest){
            return Err("Invalid or conflicting pending archive transaction.".into());
        }
    }
    Ok(())
}
fn read_manifest(root:&Path,url:&str)->Result<Manifest,String>{
    let raw=read_bounded(&root.join(MARKER),MAX_RECORD)?;
    let m:Manifest=serde_json::from_slice(&raw).map_err(|_|"Invalid managed archive manifest.")?;validate_manifest(&m,root,url)?;Ok(m)
}
fn write_manifest(root:&Path,m:&Manifest)->Result<(),String>{validate_manifest(m,root,&m.source_url)?;write_atomic(&root.join(MARKER),&serde_json::to_vec(m).map_err(|e|e.to_string())?)}
fn package_dir(store:&Path,digest:&str)->PathBuf{store.join(digest)}
fn stage_dir(store:&Path,digest:&str)->PathBuf{store.join(format!(".stage-{digest}"))}
fn preparation_path(store:&Path,digest:&str)->PathBuf{store.join(format!(".prepare-{digest}.json"))}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Preparation{schema:u8,digest:String}
fn preparation_exists(store:&Path,digest_value:&str)->Result<bool,String>{
    let path=preparation_path(store,digest_value);
    match fs::symlink_metadata(&path){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(e)=>Err(e.to_string()),
        Ok(_)=>{
            let raw=read_bounded(&path,4096)?;
            let record:Preparation=serde_json::from_slice(&raw).map_err(|_|"Invalid archive preparation intent.")?;
            if record.schema!=1||record.digest!=digest_value||!valid_digest(&record.digest){return Err("Archive preparation intent does not match the reviewed release.".into());}
            Ok(true)
        }
    }
}
fn clear_preparation(store:&Path,digest_value:&str)->Result<(),String>{
    if preparation_exists(store,digest_value)?{
        fs::remove_file(preparation_path(store,digest_value)).map_err(|e|e.to_string())?;
        fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    }
    Ok(())
}
#[cfg(target_os="macos")]
fn dmg_attachment_pending(stage:&Path)->Result<bool,String>{
    for name in ["mount","attach-request","attach.plist"]{if !super::relocate_unix::absent(&stage.join(name))?{return Ok(true);}}
    Ok(false)
}
/// Quarantine a proven interrupted staging directory without deleting its
/// contents. An unknown legacy stage or attached volume requires manual review.
fn begin_preparation(store:&Path,digest_value:&str)->Result<(),String>{
    if !valid_digest(digest_value){return Err("Invalid archive preparation digest.".into());}
    let known=preparation_exists(store,digest_value)?;
    let stage=stage_dir(store,digest_value);
    match fs::symlink_metadata(&stage){
        Ok(_)=>{
            if !known{return Err("Unrecognized archive stage; preserve it for manual review.".into());}
            let dev=fs::metadata(store).map_err(|e|e.to_string())?.dev();
            owned_dir(&stage,dev)?;
            #[cfg(target_os="linux")]
            super::appimage::reject_nested_mounts(&stage)?;
            #[cfg(target_os="macos")]
            {
                if dmg_attachment_pending(&stage)?{return Err("Interrupted DMG attachment needs native recovery before retrying.".into());}
                reject_nested_mounts(&stage)?;
            }
            let prefix=format!(".quarantine-{digest_value}-");
            let mut slots=0;
            for (index,entry) in fs::read_dir(store).map_err(|e|e.to_string())?.enumerate(){
                if index>=1024{return Err("Archive recovery inventory limit exceeded.".into());}
                if entry.map_err(|e|e.to_string())?.file_name().to_string_lossy().starts_with(&prefix){slots+=1;}
                if slots>=4{return Err("Four interrupted archive stages are retained; review them before retrying.".into());}
            }
            let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
            let quarantine=store.join(format!("{prefix}{}-{nonce}",std::process::id()));
            super::relocate_unix::publish(&stage,&quarantine)?;
            fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        }
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e.to_string()),
    }
    if !known{super::relocate_unix::initialize_record(&preparation_path(store,digest_value),&serde_json::to_vec(&Preparation{schema:1,digest:digest_value.into()}).map_err(|e|e.to_string())?)?;}
    Ok(())
}
fn inventory(root:&Path,deadline:Instant)->Result<Vec<TreeEntry>,String>{inventory_control(root,deadline,&||Ok(()))}
fn inventory_control(root:&Path,deadline:Instant,control:&impl Fn()->Result<(),String>)->Result<Vec<TreeEntry>,String>{
    let dev=fs::symlink_metadata(root).map_err(|e|e.to_string())?.dev();owned_dir(root,dev)?;let user=uid()?;
    let mut stack=vec![root.to_path_buf()];let mut out=Vec::new();let mut bytes=0u64;
    while let Some(dir)=stack.pop(){
        control()?;check(deadline)?;owned_dir(&dir,dev)?;
        for entry in fs::read_dir(&dir).map_err(|e|e.to_string())?{
            control()?;check(deadline)?;if out.len()>=MAX_ENTRIES{return Err("Archive tree entry limit exceeded.".into());}
            let entry=entry.map_err(|e|e.to_string())?;let path=entry.path();
            let rel=path_text(path.strip_prefix(root).map_err(|_|"Invalid package path.")?)?.to_owned();relative(&rel)?;
            let m=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
            if m.file_type().is_symlink()||m.uid()!=user||m.dev()!=dev||m.mode()&0o7022!=0{return Err("Package contains a link, unsafe mode, shared file or mount.".into());}
            if m.is_dir(){stack.push(path);out.push(TreeEntry{path:rel,directory:true,bytes:0,digest:None,executable:false});}
            else if m.is_file()&&m.nlink()==1{
                if bytes.saturating_add(m.len())>MAX_BYTES{return Err("Archive hash budget exceeded.".into());}
                let mut file=crate::open_regular_file(&path)?;
                let opened=file.metadata().map_err(|e|e.to_string())?;
                if opened.ino()!=m.ino()||opened.dev()!=m.dev()||opened.mode()!=m.mode()||opened.nlink()!=1||opened.uid()!=user{return Err("Package file changed during open.".into());}
                let mut sha=Sha256::new();let mut buffer=[0u8;65536];let mut count=0u64;
                loop{control()?;check(deadline)?;let n=file.read(&mut buffer).map_err(|e|e.to_string())?;if n==0{break;}count+=n as u64;bytes+=n as u64;if count>m.len()||bytes>MAX_BYTES{return Err("Package file changed.".into());}sha.update(&buffer[..n]);}
                let after=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
                if count!=m.len()||after.ino()!=m.ino()||after.dev()!=m.dev()||after.uid()!=user||after.nlink()!=1||after.mode()!=m.mode()||after.len()!=m.len()||after.mtime()!=m.mtime()||after.mtime_nsec()!=m.mtime_nsec(){return Err("Package file changed.".into());}
                out.push(TreeEntry{path:rel,directory:false,bytes:count,digest:Some(format!("{:x}",sha.finalize())),executable:m.mode()&0o100!=0});
            }else{return Err("Package contains a special file or hard link.".into());}
        }
    }
    out.sort_by(|a,b|a.path.cmp(&b.path));Ok(out)
}
fn read_tree(dir:&Path,p:&Package)->Result<Tree,String>{
    let dev=fs::symlink_metadata(dir).map_err(|e|e.to_string())?.dev();owned_dir(dir,dev)?;
    let raw=read_bounded(&dir.join(TREE),MAX_RECORD)?;
    if digest(&raw)!=p.tree_digest{return Err("Package ownership record changed.".into());}
    let tree:Tree=serde_json::from_slice(&raw).map_err(|_|"Invalid archive tree record.")?;
    if tree.schema!=1||tree.launch!=p.launch||tree.entries.len()>MAX_ENTRIES{return Err("Invalid archive tree identity.".into());}
    let mut seen=HashSet::new();
    for e in &tree.entries{if relative(&e.path).is_err()||!seen.insert(&e.path)||e.directory&&(e.bytes!=0||e.digest.is_some()||e.executable)||!e.directory&&!e.digest.as_deref().is_some_and(valid_digest){return Err("Invalid archive tree entry.".into());}}
    let bytes=tree.entries.iter().try_fold(0u64,|sum,e|sum.checked_add(e.bytes)).ok_or("Package byte count overflow.")?;
    if bytes!=p.bytes||!tree.entries.iter().any(|e|e.path==tree.launch&&(if cfg!(target_os="macos"){e.directory}else{!e.directory&&e.executable})){return Err("Launch path or package byte count invalid.".into());}
    Ok(tree)
}
fn verify(dir:&Path,p:&Package,deadline:Instant,exact:bool)->Result<Tree,String>{
    let tree=read_tree(dir,p)?;
    let actual=inventory(&dir.join("payload"),deadline)?;
    let map:BTreeMap<_,_>=actual.iter().map(|e|(&e.path,e)).collect();
    if (exact&&actual.len()!=tree.entries.len())||tree.entries.iter().any(|e|map.get(&e.path).copied()!=Some(e)){return Err("Package files are missing, modified or contain additional data.".into());}
    Ok(tree)
}
#[cfg(target_os="linux")]
fn launch_evidence(root:&Path,launch:&str,_deadline:Instant)->Result<(),String>{
    let path=root.join(relative(launch)?);let m=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
    if !m.is_file()||m.file_type().is_symlink()||m.mode()&0o100==0{return Err("Select an executable marked executable by the archive.".into());}
    let mut file=crate::open_regular_file(&path)?;let mut header=[0u8;20];let n=file.read(&mut header).map_err(|e|e.to_string())?;
    if n>=2&&&header[..2]==b"#!"{return Ok(());}
    if n<20||&header[..4]!=b"\x7fELF"||header[5]!=1{return Err("Launch path is not a supported native ELF or executable script.".into());}
    let machine=u16::from_le_bytes([header[18],header[19]]);
    let supported=match std::env::consts::ARCH{"x86_64"=>header[4]==2&&machine==62,"aarch64"=>header[4]==2&&machine==183,"x86"=>header[4]==1&&machine==3,"arm"=>header[4]==1&&machine==40,_=>false};
    if !supported{return Err("Archive executable architecture does not match this host.".into());}Ok(())
}
#[cfg(target_os="macos")]
fn macho_host(path:&Path)->Result<(),String>{
    let mut file=crate::open_regular_file(path)?;
    let mut h=[0u8;8];file.read_exact(&mut h).map_err(|_|"Invalid Mach-O header.")?;
    let cpu=match std::env::consts::ARCH{"aarch64"=>0x0100000cu32,"x86_64"=>0x01000007u32,_=>return Err("Unsupported macOS architecture.".into())};
    let magic=u32::from_be_bytes(h[..4].try_into().unwrap());
    let little=matches!(magic,0xcffaedfe|0xcefaedfe|0xbebafeca|0xbfbafeca);
    let decode=|v:[u8;4]|if little{u32::from_le_bytes(v)}else{u32::from_be_bytes(v)};
    let value=decode(h[4..8].try_into().unwrap());
    if matches!(magic,0xfeedfacf|0xcffaedfe)&&value==cpu{return Ok(());}
    if matches!(magic,0xcafebabe|0xbebafeca|0xcafebabf|0xbfbafeca)&&value>0&&value<=64{
        let width=if matches!(magic,0xcafebabf|0xbfbafeca){32}else{20};
        let mut found=false;
        for _ in 0..value{let mut slice=[0u8;32];file.read_exact(&mut slice[..width]).map_err(|_|"Invalid universal Mach-O table.")?;found|=decode(slice[..4].try_into().unwrap())==cpu;}
        if found{return Ok(());}
    }
    Err("Bundle has no supported native Mach-O architecture.".into())
}
#[cfg(target_os="macos")]
fn launch_evidence(root:&Path,launch:&str,deadline:Instant)->Result<(),String>{
    let bundle=root.join(relative(launch)?);
    if bundle.extension().and_then(|v|v.to_str())!=Some("app")||!fs::symlink_metadata(&bundle).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()){return Err("Select an exact package-owned .app bundle.".into());}
    let info=bundle.join("Contents/Info.plist");
    let text=crate::package_managers::query::run(Path::new("/usr/bin/plutil"),&["-convert".into(),"json".into(),"-o".into(),"-".into(),path_text(&info)?.into()],deadline,false,None)?;
    let data:Value=serde_json::from_str(&text).map_err(|_|"Invalid application bundle metadata.")?;
    let exe=data["CFBundleExecutable"].as_str().ok_or("Bundle executable unavailable.")?;
    let executable=bundle.join("Contents/MacOS").join(relative(exe)?);
    if exe.contains('/')||!fs::symlink_metadata(&executable).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.mode()&0o100!=0){return Err("Bundle executable is not supported.".into());}
    macho_host(&executable)?;
    crate::package_managers::query::run(Path::new("/usr/bin/codesign"),&["--verify".into(),"--deep".into(),"--strict".into(),path_text(&bundle)?.into()],deadline,false,None).map_err(|_|"Bundle signature verification failed.")?;
    crate::package_managers::query::run(Path::new("/usr/sbin/spctl"),&["--assess".into(),"--type".into(),"execute".into(),path_text(&bundle)?.into()],deadline,false,None).map_err(|_|"Gatekeeper did not approve this bundle. Use ordinary native installation.")?;
    Ok(())
}
#[cfg(target_os="macos")]
pub(super) fn running(root:&Path)->Result<bool,String>{
    let tool=["/usr/sbin/lsof","/usr/bin/lsof"].iter().map(|s|Path::new(*s)).find(|p|p.is_file()).ok_or("Native open-file inspection unavailable.")?;
    let out=crate::package_managers::query::run(tool,&["-t".into(),"+D".into(),path_text(root)?.into()],Instant::now()+Duration::from_secs(8),true,None)?;
    if out.lines().filter(|l|!l.trim().is_empty()).any(|l|l.trim().parse::<u32>().is_err()){return Err("Open-file inventory is incomplete.".into());}
    Ok(!out.trim().is_empty())
}
#[cfg(target_os="linux")]
pub(super) fn running(root:&Path)->Result<bool,String>{
    let deadline=Instant::now()+Duration::from_secs(5);let mut unknown=false;let user=uid()?;
    for (count,item) in fs::read_dir("/proc").map_err(|_|"Process inventory unavailable.")?.enumerate(){
        if count>32768||Instant::now()>=deadline{return Err("Process inventory incomplete.".into());}
        let Ok(item)=item else{unknown=true;continue;};let name=item.file_name();let Some(name)=name.to_str()else{continue;};
        if name.parse::<u32>().is_err(){continue;}
        let path=item.path();let Ok(m)=fs::metadata(&path)else{continue;};if m.uid()!=user{continue;}
        for field in ["exe","cwd"]{match fs::read_link(path.join(field)){Ok(p) if p.starts_with(root)=>return Ok(true),Ok(_)=>{},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),Err(_)=>unknown=true}}
        use std::os::unix::ffi::OsStrExt;
        let mut args=vec![];
        match fs::File::open(path.join("cmdline")).and_then(|f|f.take(128*1024+1).read_to_end(&mut args)){
            Ok(_) if args.len()<=128*1024=>{if args.split(|b|*b==0).any(|arg|arg.starts_with(root.as_os_str().as_bytes())&&arg.get(root.as_os_str().as_bytes().len())==Some(&b'/')){return Ok(true);}},
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),_=>unknown=true,
        }
    }
    if unknown{Err("Cannot verify all current-user process paths.".into())}else{Ok(false)}
}
#[cfg(target_os="macos")]
mod dmg{
    use super::*;
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    fn native(args:&[String],deadline:Instant)->Result<String,String>{
        crate::package_managers::query::run(Path::new("/usr/bin/hdiutil"),args,deadline,false,None)
    }
    fn hash_file(path:&Path,deadline:Instant)->Result<String,String>{
        let mut input=crate::open_regular_file(path)?;let mut total=0u64;let mut sha=Sha256::new();let mut b=[0u8;65536];
        loop{check(deadline)?;let n=input.read(&mut b).map_err(|e|e.to_string())?;if n==0{break;}total+=n as u64;if total>MAX_BYTES{return Err("DMG exceeds package budget.".into());}sha.update(&b[..n]);}
        Ok(format!("{:x}",sha.finalize()))
    }
    fn readonly_mount(path:&Path,host_dev:u64)->Result<u64,String>{
        let m=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
        if !m.is_dir()||m.file_type().is_symlink()||m.dev()==host_dev{return Err("DMG did not mount at the requested directory.".into());}
        let c=CString::new(path.as_os_str().as_bytes()).map_err(|_|"Invalid mount path.")?;
        let mut stat=std::mem::MaybeUninit::<libc::statfs>::uninit();
        if unsafe{libc::statfs(c.as_ptr(),stat.as_mut_ptr())}!=0{return Err("Cannot verify mounted volume.".into());}
        if unsafe{stat.assume_init()}.f_flags&(libc::MNT_RDONLY as u32)==0{return Err("DMG was not mounted read-only.".into());}
        Ok(m.dev())
    }
    fn copy_bundle(mount:&Path,payload:&Path,launch:&str,dev:u64,deadline:Instant)->Result<(),String>{
        let rel=relative(launch)?;if rel.extension().and_then(|s|s.to_str())!=Some("app"){return Err("Select one .app bundle relative to the image root.".into());}
        let mut path=mount.to_path_buf();
        for c in rel.components(){path.push(c.as_os_str());let m=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;if !m.is_dir()||m.file_type().is_symlink()||m.dev()!=dev{return Err("Unsafe bundle path on disk image.".into());}}
        let dest=payload.join(&rel);fs::create_dir_all(&dest).map_err(|e|e.to_string())?;
        let mut stack=vec![(path,dest,0usize)];let mut bytes=0u64;let mut count=0usize;
        while let Some((from,to,depth))=stack.pop(){
            check(deadline)?;if depth>128{return Err("DMG bundle path depth exceeded.".into());}
            for item in fs::read_dir(&from).map_err(|e|e.to_string())?{
                check(deadline)?;count+=1;if count>MAX_ENTRIES{return Err("DMG bundle entry limit exceeded.".into());}
                let item=item.map_err(|e|e.to_string())?;let p=item.path();let name=item.file_name();let name=name.to_str().ok_or("Invalid bundle path.")?;relative(name)?;
                let target=to.join(name);let m=fs::symlink_metadata(&p).map_err(|e|e.to_string())?;
                if m.file_type().is_symlink()||m.dev()!=dev||m.mode()&0o7000!=0{return Err("DMG links, mounts and special permissions are unsupported.".into());}
                if m.is_dir(){fs::DirBuilder::new().mode(0o700).create(&target).map_err(|e|e.to_string())?;stack.push((p,target,depth+1));}
                else if m.is_file()&&m.nlink()==1{
                    if bytes.saturating_add(m.len())>MAX_BYTES{return Err("DMG bundle byte limit exceeded.".into());}
                    let mut input=crate::open_regular_file(&p)?;let mut output=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&target).map_err(|e|e.to_string())?;
                    let mut buf=[0u8;65536];let mut count=0u64;
                    loop{check(deadline)?;let n=input.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}count+=n as u64;bytes+=n as u64;if count>m.len()||bytes>MAX_BYTES{return Err("DMG source changed.".into());}output.write_all(&buf[..n]).map_err(|e|e.to_string())?;}
                    if count!=m.len(){return Err("DMG source changed.".into());}
                    output.set_permissions(fs::Permissions::from_mode(if m.mode()&0o111!=0{0o700}else{0o600})).and_then(|_|output.sync_all()).map_err(|e|e.to_string())?;
                }else{return Err("DMG bundle contains special or hard-linked files.".into());}
            }
        }
        Ok(())
    }
    pub(super) fn extract(archive:&Path,stage:&Path,payload:&Path,expected:&str,launch:&str,deadline:Instant)->Result<(),String>{
        if hash_file(archive,deadline)?!=expected{return Err("DMG checksum mismatch.".into());}
        crate::signature::require_not_invalid(archive)?;
        if hash_file(archive,deadline)?!=expected{return Err("DMG changed during signature verification.".into());}
        let mount=stage.join("mount");fs::DirBuilder::new().mode(0o700).create(&mount).map_err(|e|e.to_string())?;
        let host_dev=fs::metadata(stage).map_err(|e|e.to_string())?.dev();let mount_text=path_text(&mount)?.to_owned();
        let marker=stage.join("attach-request");write_atomic(&marker,mount_text.as_bytes())?;
        let mut devices=Vec::<String>::new();
        let result=(||->Result<(),String>{
            let raw=native(&["attach".into(),"-readonly".into(),"-nobrowse".into(),"-noautoopen".into(),"-mountpoint".into(),mount_text.clone(),"-plist".into(),path_text(archive)?.into()],deadline)?;
            // The mount is checked independently of localized output. A single mount at the
            // requested path is required; the native tool supplies and owns the disk-image device.
            if raw.len()>256*1024{return Err("Disk image attach response exceeded limit.".into());}
            let info=stage.join("attach.plist");write_atomic(&info,raw.as_bytes())?;
            let json=crate::package_managers::query::run(Path::new("/usr/bin/plutil"),&["-convert".into(),"json".into(),"-o".into(),"-".into(),path_text(&info)?.into()],deadline,false,None)?;
            let value:Value=serde_json::from_str(&json).map_err(|_|"Invalid disk image attachment metadata.")?;
            let entities=value["system-entities"].as_array().ok_or("Disk image attachment metadata unavailable.")?;
            for entity in entities{
                if let Some(device)=entity["dev-entry"].as_str(){
                    if let Some(rest)=device.strip_prefix("/dev/disk"){
                        let number:String=rest.chars().take_while(|c|c.is_ascii_digit()).collect();
                        if !number.is_empty()&&rest[number.len()..].split('s').all(|part|part.bytes().all(|b|b.is_ascii_digit())){
                            let root=format!("/dev/disk{number}");if !devices.contains(&root){devices.push(root);}
                        }
                    }
                }
            }
            let mounts:Vec<_>=entities.iter().filter_map(|e|e["mount-point"].as_str()).collect();
            if devices.len()!=1||mounts.as_slice()!=[mount_text.as_str()]{return Err("Only a single disk image volume at the requested mount point is supported.".into());}
            let dev=readonly_mount(&mount,host_dev)?;
            copy_bundle(&mount,payload,launch,dev,deadline)?;
            if hash_file(archive,deadline)?!=expected{return Err("DMG changed during extraction.".into());}
            fs::remove_file(info).map_err(|e|e.to_string())?;Ok(())
        })();
        // Detach even after failed extraction; never force-detach or delete a mounted stage.
        let mount_state=||match fs::symlink_metadata(&mount){Ok(m)=>Ok(m.dev()!=host_dev),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),Err(e)=>Err(e.to_string())};
        let detach_deadline=Instant::now()+Duration::from_secs(20);
        let mut detach_error=false;
        if result.is_err()&&devices.is_empty()&&!mount_state()?{return Err("Disk image attachment could not be established; staging retained for manual verification.".into());}
        if !devices.is_empty(){
            for device in devices{if native(&["detach".into(),device],detach_deadline).is_err(){detach_error=true;}}
        }else if mount_state()?{
            if native(&["detach".into(),mount_text],detach_deadline).is_err(){detach_error=true;}
        }
        if detach_error||mount_state()?{return Err("Disk image could not be detached completely; the stage is protected for manual recovery.".into());}
        match fs::remove_dir(&mount){Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),Err(e)=>return Err(e.to_string())}
        fs::remove_file(marker).map_err(|e|e.to_string())?;
        result
    }
}
fn prepare(store:&Path,archive:&Path,digest_value:&str,version:&str,format:&str,launch:&str,deadline:Instant)->Result<Package,String>{
    prepare_control(store,archive,digest_value,version,format,launch,deadline,&||Ok(()))
}
fn prepare_control(store:&Path,archive:&Path,digest_value:&str,version:&str,format:&str,launch:&str,deadline:Instant,control:&impl Fn()->Result<(),String>)->Result<Package,String>{
    control()?;
    let stage=stage_dir(store,digest_value);
    fs::DirBuilder::new().mode(0o700).create(&stage).map_err(|_|"Archive staging already exists or could not be created; review the interrupted stage.")?;
    let payload=stage.join("payload");
    let result=(||->Result<Package,String>{
        fs::create_dir(&payload).map_err(|e|e.to_string())?;
        #[cfg(target_os="macos")]
        if format=="dmg"{dmg::extract(archive,&stage,&payload,digest_value,launch,deadline)?;}else{
            crate::archive::extract_unix_verified(archive,&payload,digest_value,format,&||control().and_then(|_|check(deadline)).map_err(|e|std::io::Error::new(std::io::ErrorKind::Interrupted,e))).map_err(|e|e.to_string())?;
        }
        #[cfg(target_os="linux")]
        crate::archive::extract_unix_verified(archive,&payload,digest_value,format,&||control().and_then(|_|check(deadline)).map_err(|e|std::io::Error::new(std::io::ErrorKind::Interrupted,e))).map_err(|e|e.to_string())?;
        let entries=inventory_control(&payload,deadline,control)?;
        launch_evidence(&payload,launch,deadline)?;
        let bytes=entries.iter().map(|e|e.bytes).sum::<u64>();
        for e in &entries{control()?;check(deadline)?;fs::File::open(payload.join(relative(&e.path)?)).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;}
        fs::File::open(&payload).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        let tree=Tree{schema:1,launch:launch.into(),entries};
        let raw=serde_json::to_vec(&tree).map_err(|e|e.to_string())?;
        write_atomic(&stage.join(TREE),&raw)?;
        Ok(Package{digest:digest_value.into(),version:version.into(),format:format.into(),launch:launch.into(),tree_digest:digest(&raw),bytes})
    })();
    if result.is_err(){
        #[cfg(target_os="macos")]
        if format=="dmg"&&!matches!(dmg_attachment_pending(&stage),Ok(false)){return result;}
        let _=fs::remove_dir_all(&stage);
    }result
}
fn compare_import_trees(expected:&[TreeEntry],observed:&[TreeEntry])->Result<(Vec<String>,Vec<String>),String>{
    let known=expected.iter().map(|e|(e.path.as_str(),e)).collect::<BTreeMap<_,_>>();
    let actual=observed.iter().map(|e|(e.path.as_str(),e)).collect::<BTreeMap<_,_>>();
    if known.len()!=expected.len()||actual.len()!=observed.len()||expected.is_empty(){return Err("Invalid or ambiguous import tree.".into());}
    for e in expected{
        if actual.get(e.path.as_str()).copied()!=Some(e){return Err(format!("Existing package path differs: {}. Leave the installation tracking-only.",e.path));}
    }
    Ok((expected.iter().filter(|e|!e.directory).map(|e|e.path.clone()).collect(),observed.iter().filter(|e|!known.contains_key(e.path.as_str())).map(|e|e.path.clone()).collect()))
}
pub(crate) fn review_import(original:&Path,archive:&Path,cache:&Path,checksum:&str,version:&str,format:&str,launch:&str,deadline:Instant,control:&impl Fn()->Result<(),String>)->Result<crate::adoption::ImportEvidence,String>{
    if !valid_digest(checksum)||!valid_version(version)||!format_allowed(format)||relative(launch).is_err(){return Err("Invalid import package identity.".into());}
    control()?;
    let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
    let scratch=cache.join(format!(".updainium-import-{}-{nonce}",std::process::id()));
    fs::DirBuilder::new().mode(0o700).create(&scratch).map_err(|e|e.to_string())?;
    let result=(||->Result<crate::adoption::ImportEvidence,String>{
        let package=prepare_control(&scratch,archive,checksum,version,format,launch,deadline,control)?;
        let expected=read_tree(&stage_dir(&scratch,checksum),&package)?.entries;
        #[cfg(target_os="linux")]
        super::appimage::reject_nested_mounts(original)?;
        #[cfg(target_os="macos")]
        reject_nested_mounts(original)?;
        let observed=inventory_control(original,deadline,control)?;
        #[cfg(target_os="linux")]
        super::appimage::reject_nested_mounts(original)?;
        #[cfg(target_os="macos")]
        reject_nested_mounts(original)?;
        let (owned,extra)=compare_import_trees(&expected,&observed)?;
        launch_evidence(original,launch,deadline)?;
        control()?;
        let fingerprint=digest(&serde_json::to_vec(&(package.tree_digest,&observed)).map_err(|e|e.to_string())?);
        Ok(crate::adoption::ImportEvidence{owned_count:owned.len(),extra_count:extra.len(),owned_sample:owned.into_iter().take(100).collect(),extra_sample:extra.into_iter().take(100).collect(),fingerprint})
    })();
    // Never recursively remove a stage that may contain an attached disk image.
    #[cfg(target_os="macos")]
    {
        let stage=stage_dir(&scratch,checksum);
        if ["mount","attach-request","attach.plist"].iter().any(|name|fs::symlink_metadata(stage.join(name)).is_ok())||reject_nested_mounts(&scratch).is_err(){return Err(format!("Import staging retained for native mount recovery: {}",scratch.display()));}
    }
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(&scratch)?;
    fs::remove_dir_all(&scratch).map_err(|e|format!("Could not clear private import staging: {e}"))?;
    result
}
fn restore_missing(store:&Path,p:&Package,archive:&Path,deadline:Instant)->Result<(),String>{
    let dir=package_dir(store,&p.digest);
    let tree=read_tree(&dir,p)?;
    let payload=dir.join("payload");
    let actual=inventory(&payload,deadline)?;
    let found:BTreeMap<_,_>=actual.iter().map(|e|(&e.path,e)).collect();
    if tree.entries.iter().any(|e|found.get(&e.path).is_some_and(|v|*v!=e)){return Err("Modified package files must be reviewed before repair; none were overwritten.".into());}
    let stage=stage_dir(store,&p.digest);
    let known=preparation_exists(store,&p.digest)?;
    if tree.entries.iter().all(|e|found.contains_key(&e.path)){
        if known{
            // A previous repair may have completed before its verified stage was retired.
            if !super::relocate_unix::absent(&stage)?{
                // A crash during stage retirement can leave a partial tree even
                // though the installed payload is complete. Preserve that tree,
                // using the same owned-intent and mount checks as interrupted preparation.
                if verify(&stage,p,deadline,true).is_ok(){retire_repair_stage(store,p,deadline)?;}
                else{check(deadline)?;begin_preparation(store,&p.digest)?;clear_preparation(store,&p.digest)?;}
            }else{clear_preparation(store,&p.digest)?;}
        }
        return Ok(());
    }
    let staged=!super::relocate_unix::absent(&stage)?;
    if !staged||verify(&stage,p,deadline,true).is_err(){
        // Unknown legacy stages still fail closed; only an owned interrupted preparation may be quarantined.
        begin_preparation(store,&p.digest)?;
        let prepared=prepare(store,archive,&p.digest,&p.version,&p.format,&p.launch,deadline)?;
        if prepared.tree_digest!=p.tree_digest||prepared.bytes!=p.bytes{return Err("Release does not match the installed tree manifest.".into());}
    }
    for e in &tree.entries{
        check(deadline)?;
        if found.contains_key(&e.path){continue;}
        let rel=relative(&e.path)?;let target=payload.join(&rel);
        let parent=target.parent().ok_or("Missing repair parent.")?;
        let dev=fs::metadata(&payload).map_err(|e|e.to_string())?.dev();
        owned_dir(parent,dev)?;
        if e.directory{
            fs::DirBuilder::new().mode(0o700).create(&target).map_err(|_|"Repair directory appeared or could not be created; review again.")?;
            fs::File::open(&target).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
            fs::File::open(parent).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        }else{
            let mut input=crate::open_regular_file(&stage.join("payload").join(&rel))?;
            let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
            let temp=parent.join(format!(".updainium-repair-{}-{nonce}",std::process::id()));
            let mut out=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temp).map_err(|e|e.to_string())?;
            let mut published=false;
            let result=(||->Result<(),String>{
                let mut sha=Sha256::new();let mut bytes=0u64;let mut buf=[0u8;65536];
                loop{check(deadline)?;let n=input.read(&mut buf).map_err(|e|e.to_string())?;if n==0{break;}bytes+=n as u64;if bytes>e.bytes{return Err("Staged repair source changed.".into());}sha.update(&buf[..n]);out.write_all(&buf[..n]).map_err(|e|e.to_string())?;}
                if bytes!=e.bytes||e.digest.as_deref()!=Some(format!("{:x}",sha.finalize()).as_str()){return Err("Staged repair checksum mismatch.".into());}
                out.set_permissions(fs::Permissions::from_mode(if e.executable{0o700}else{0o600})).and_then(|_|out.sync_all()).map_err(|e|e.to_string())?;drop(out);
                super::relocate_unix::publish(&temp,&target)?;
                published=true;
                fs::File::open(parent).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;Ok(())
            })();
            if result.is_err()&&!published{let _=fs::remove_file(&temp);}result?;
        }
    }
    verify(&dir,p,deadline,false)?;
    retire_repair_stage(store,p,deadline)
}
fn retire_repair_stage(store:&Path,p:&Package,deadline:Instant)->Result<(),String>{
    let stage=stage_dir(store,&p.digest);
    verify(&stage,p,deadline,true)?;
    let items=fs::read_dir(&stage).map_err(|e|e.to_string())?.take(3).collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
    if items.len()!=2||!items.iter().all(|e|matches!(e.file_name().to_str(),Some("payload"|"tree.json"))){return Err("Unknown repair stage data retained for review.".into());}
    #[cfg(target_os="linux")]
    super::appimage::reject_nested_mounts(&stage)?;
    #[cfg(target_os="macos")]
    reject_nested_mounts(&stage)?;
    fs::remove_dir_all(&stage).map_err(|e|e.to_string())?;
    fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    clear_preparation(store,&p.digest)
}
fn promote(m:&mut Manifest,p:Package,retention:u8,budget:u16){
    m.packages.retain(|v|v.digest!=p.digest);m.retired.retain(|v|v.digest!=p.digest);m.current=Some(p.digest.clone());m.packages.insert(0,p);m.pending=None;
    trim(m,retention,budget);
}
fn trim(m:&mut Manifest,retention:u8,budget:u16){
    let mut count=0usize;let mut bytes=0u64;let mut keep=vec![];
    for p in std::mem::take(&mut m.packages){
        if m.current.as_ref()==Some(&p.digest){keep.push(p);continue;}
        if count==0||count<retention as usize&&bytes.saturating_add(p.bytes)<=(budget as u64)*1024*1024*1024{count+=1;bytes+=p.bytes;keep.push(p);}else{m.retired.push(p);}
    }
    m.packages=keep;
}
fn recover(root:&Path,store:&Path,m:&mut Manifest,deadline:Instant)->Result<(),String>{
    let Some(p)=m.pending.clone()else{return Ok(());};
    validate_manifest(m,root,&m.source_url)?;
    check(deadline)?;
    // Recovery may happen on status after a restart. The previously selected
    // app must be closed just as it was for a normal update.
    if let Some(current)=m.current.as_deref(){
        if running(&package_dir(store,current))?{return Err("Close the current managed application before completing archive recovery.".into());}
    }
    let stage=stage_dir(store,&p.package.digest);let target=package_dir(store,&p.package.digest);
    let staged=!super::relocate_unix::absent(&stage)?;let promoted=!super::relocate_unix::absent(&target)?;
    if staged==promoted{return Err("Archive transaction has missing or ambiguous trees; original selection retained.".into());}
    if staged{
        verify(&stage,&p.package,deadline,true)?;
        super::relocate_unix::publish(&stage,&target)?;
    }
    // A previous process may have published the directory but crashed before
    // syncing its parent. Confirm durability on both paths before selecting it.
    fs::File::open(store).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    verify(&target,&p.package,deadline,true)?;
    launch_evidence(&target.join("payload"),&p.package.launch,deadline)?;
    let prepared_digest=p.package.digest.clone();
    promote(m,p.package,p.retention,p.budget);write_manifest(root,m)?;
    clear_preparation(store,&prepared_digest)
}
fn retired_evidence(store:&Path,p:&Package,deadline:Instant)->Result<(u64,String),String>{
    let dir=package_dir(store,&p.digest);
    if fs::symlink_metadata(&dir).is_ok()&&running(&dir)?{return Err("Retired package is running.".into());}
    super::relocate_unix::retired_tree_evidence(store,&p.digest,&p.tree_digest,deadline,||read_tree(&dir,p).map(|t|t.entries))
}
fn remove_retired_tree(store:&Path,p:&Package,revision:Option<&str>,deadline:Instant)->Result<(),String>{
    let dir=package_dir(store,&p.digest);
    if fs::symlink_metadata(&dir).is_ok()&&running(&dir)?{return Err("Retired package is running.".into());}
    super::relocate_unix::retired_tree_remove(store,&p.digest,&p.tree_digest,revision,deadline,||read_tree(&dir,p).map(|t|t.entries))
}
fn cleanup(root:&Path,store:&Path,m:&mut Manifest,deadline:Instant)->Result<(),String>{
    let mut blocked=0usize;
    for p in m.retired.clone().into_iter().take(2){
        if Instant::now()>=deadline{break;}
        let candidate_deadline=deadline.min(Instant::now()+Duration::from_secs(10));
        let dir=package_dir(store,&p.digest);
        let journal=store.join(format!(".cleanup-{}.json",p.digest));
        let absent=matches!(fs::symlink_metadata(&dir),Err(e) if e.kind()==std::io::ErrorKind::NotFound)&&
            matches!(fs::symlink_metadata(&journal),Err(e) if e.kind()==std::io::ErrorKind::NotFound);
        if !absent{
            if remove_retired_tree(store,&p,None,candidate_deadline).is_err(){blocked+=1;continue;}
        }
        m.retired.retain(|v|v.digest!=p.digest);
    }
    super::rotate_retired(&mut m.retired,blocked);
    write_manifest(root,m)
}
fn locked_uninstalled(raw:&str,url:&str)->Result<(PathBuf,PathBuf,fs::File,Manifest),String>{
    let root=directory(raw,false)?;let store=root.join(STORE);
    let dev=fs::metadata(&root).map_err(|e|e.to_string())?.dev();
    read_manifest(&root,url)?;
    let lock=super::relocate_unix::operation_lock(&root,STORE,dev)?.ok_or("Managed archive store is missing.")?;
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
            rows.push(super::RetiredCandidate{id:p.digest.clone(),path:package_dir(&store,&p.digest),bytes,revision});
        }
    }Ok(rows)
}
pub(super) fn remove_retired(raw:&str,url:&str,id:&str,revision:&str)->Result<(),String>{
    let (root,store,_lock,mut m)=locked_uninstalled(raw,url)?;
    let p=m.retired.iter().find(|p|p.digest==id).cloned().ok_or("Retired package is not eligible.")?;
    remove_retired_tree(&store,&p,Some(revision),Instant::now()+Duration::from_secs(180))?;
    m.retired.retain(|p|p.digest!=id);write_manifest(&root,&m)
}
fn empty()->PortableState{PortableState{version:None,executable:None,rollback:false,snapshots:vec![],is_self:None,running:None,process_ids:vec![],cleanup_pending:None}}
fn state(store:&Path,m:&Manifest)->PortableState{
    let mut s=empty();
    let current=m.current.as_ref().and_then(|d|m.packages.iter().find(|p|&p.digest==d));
    s.version=current.map(|p|p.version.clone());
    s.executable=current.and_then(|p|relative(&p.launch).ok().map(|rel|package_dir(store,&p.digest).join("payload").join(rel))).filter(|p|fs::symlink_metadata(p).is_ok_and(|m|!m.file_type().is_symlink()&&(if cfg!(target_os="macos"){m.is_dir()}else{m.is_file()}))).map(|p|p.to_string_lossy().into_owned());
    s.snapshots=m.packages.iter().filter(|p|m.current.as_ref()!=Some(&p.digest)).map(|p|RollbackSnapshot{id:p.digest.clone(),version:p.version.clone()}).collect();s.rollback=!s.snapshots.is_empty();s.cleanup_pending=Some(m.retired.len());s
}
pub(super) fn run(input:Value)->Result<PortableState,String>{
    let field=|key:&str|input.get(key).and_then(Value::as_str).ok_or("Missing archive operation field.");
    let op=field("operation")?;let url=field("sourceUrl")?;
    let root=directory(field("directory")?,op=="install")?;
    if !root.exists(){return if op=="status"{Ok(empty())}else{Err("Managed archive directory unavailable.".into())};}
    let store=root.join(STORE);
    let marker_absent=super::relocate_unix::absent(&root.join(MARKER))?;
    if input["freshImport"].as_bool()==Some(true)&&!marker_absent{return Err("Import destination is already managed.".into());}
    if marker_absent{
        if fs::read_dir(&root).map_err(|e|e.to_string())?.next().is_some(){return Err("Non-empty directory is not owned by managed archives.".into());}
        if op=="status"{return Ok(empty());}
        if op!="install"{return Err("No managed archive installed.".into());}
        let m=Manifest{schema:1,source_url:url.into(),directory:path_text(&root)?.into(),current:None,packages:vec![],retired:vec![],pending:None};
        validate_manifest(&m,&root,url)?;
        super::relocate_unix::initialize_record(&root.join(MARKER),&serde_json::to_vec(&m).map_err(|e|e.to_string())?)?;
    }
    let mut m=read_manifest(&root,url)?;
    if !super::relocate_unix::ensure_package_store(&store,op,!m.packages.is_empty()||!m.retired.is_empty()||m.pending.is_some())?{return Ok(empty());}
    owned_dir(&store,fs::metadata(&root).map_err(|e|e.to_string())?.dev())?;
    let dev=fs::metadata(&root).map_err(|e|e.to_string())?.dev();
    let _lock=super::relocate_unix::operation_lock(&root,STORE,dev)?.ok_or("Managed archive store is missing.")?;
    m=read_manifest(&root,url)?;let deadline=Instant::now()+Duration::from_secs(180);
    if op=="relocate"{
        if m.pending.is_some()||m.current.is_none(){return Err("Finish recovery and install a managed version before relocation.".into());}
        let dest=directory(field("destination")?,false)?;
        let mut target=m.clone();target.directory=path_text(&dest)?.into();
        let raw=serde_json::to_vec(&target).map_err(|e|e.to_string())?;
        let packages=m.packages.iter().chain(&m.retired).collect::<Vec<_>>();
        let names=packages.iter().map(|p|p.digest.clone()).collect::<HashSet<_>>();
        let expected_manifest=serde_json::to_vec(&m).map_err(|e|e.to_string())?;
        let verified_all=||->Result<(),String>{
            if serde_json::to_vec(&read_manifest(&root,url)?).map_err(|e|e.to_string())?!=expected_manifest{
                return Err("The original managed manifest changed.".into());
            }
            for p in &packages{
                check(deadline)?;let dir=package_dir(&store,&p.digest);
                if running(&dir)?{return Err("Close all retained packages before relocation.".into());}
                let items=fs::read_dir(&dir).map_err(|e|e.to_string())?.take(3).collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
                if items.len()!=2||!items.iter().all(|e|matches!(e.file_name().to_str(),Some("payload"|"tree.json"))){return Err("Unknown package data prevents relocation.".into());}
                verify(&dir,p,deadline,true)?;
                launch_evidence(&dir.join("payload"),&p.launch,deadline)?;
            }Ok(())
        };
        let verify_target=|target:&Path|->Result<(),String>{
            for p in &packages{
                check(deadline)?;
                let dir=package_dir(&target.join(STORE),&p.digest);
                verify(&dir,p,deadline,true)?;
                launch_evidence(&dir.join("payload"),&p.launch,deadline)?;
            }Ok(())
        };
        let moved=super::relocate_unix::relocate(&root,field("destination")?,url,MARKER,STORE,&raw,&names,deadline,verified_all,verify_target)?;
        let manifest=read_manifest(&moved,url)?;
        return Ok(state(&moved.join(STORE),&manifest));
    }
    if op=="open-folder"{
        if m.pending.is_some()||m.current.is_none(){return Err("Finish recovery and install a managed version before opening its folder.".into());}
        return Ok(state(&store,&m));
    }
    recover(&root,&store,&mut m,deadline)?;
    if op=="status"{
        let mut observed=state(&store,&m);
        if op=="status"&&input["checkRunning"].as_bool()==Some(true){
            if let Some(digest)=m.current.as_deref(){observed.running=Some(running(&package_dir(&store,digest))?);}
        }
        return Ok(observed);
    }
    let current=m.current.as_ref().and_then(|d|m.packages.iter().find(|p|&p.digest==d)).cloned();
    if op=="launch"{
        let p=current.ok_or("No managed archive installed.")?;let dir=package_dir(&store,&p.digest);
        verify(&dir,&p,deadline,input["startupVerified"].as_bool()==Some(true))?;launch_evidence(&dir.join("payload"),&p.launch,deadline)?;
        let mut s=state(&store,&m);#[cfg(target_os="linux")]{s.running=Some(running(&dir)?);}return Ok(s);
    }
    if !matches!(op,"install"|"rollback"|"uninstall"){return Err("Unsupported managed archive operation.".into());}
    if let Some(p)=&current{if running(&package_dir(&store,&p.digest))?{return Err("Close the managed application before changing its version.".into());}}
    if let Some(from)=input["automaticFrom"].as_str(){let p=current.as_ref().filter(|p|p.version==from).ok_or("Automatic update requires the same installed version.")?;verify(&package_dir(&store,&p.digest),p,deadline,true)?;}
    let retention=validate_retention(input.get("retention").and_then(Value::as_u64).map(|v|u8::try_from(v).unwrap_or(0)))?;
    let budget=validate_retention_budget(input.get("retentionBudgetGiB").and_then(Value::as_u64).map(|v|u16::try_from(v).unwrap_or(0)))?;
    cleanup(&root,&store,&mut m,deadline)?;
    if op=="install"{
        let archive=Path::new(field("archive")?);let name=path_text(archive)?.to_ascii_lowercase();
        let format=if name.ends_with(".zip"){"zip"}else if name.ends_with(".tar.gz"){"tar.gz"}else if name.ends_with(".dmg"){"dmg"}else{return Err("Unsupported archive format.".into());};
        let digest_value=field("sha256")?.to_ascii_lowercase();let version=field("version")?;let launch=field("executable")?;
        if !valid_digest(&digest_value)||!valid_version(version)||!format_allowed(format)||relative(launch).is_err(){return Err("Invalid managed archive release or executable.".into());}
        let existing=m.packages.iter().chain(&m.retired).find(|p|p.digest==digest_value).cloned();
        if input.get("repair").and_then(Value::as_bool)==Some(true)&&!current.as_ref().is_some_and(|p|p.digest==digest_value&&p.version==version){return Err("Repair requires the exact installed archive release.".into());}
        if let Some(mut p)=existing{
            if p.launch!=launch||p.format!=format{return Err("Existing archive launch identity changed.".into());}
            let dir=package_dir(&store,&p.digest);
            if input.get("repair").and_then(Value::as_bool)==Some(true){restore_missing(&store,&p,archive,deadline)?;}
            verify(&dir,&p,deadline,false)?;launch_evidence(&dir.join("payload"),&p.launch,deadline)?;
            p.version=version.into();promote(&mut m,p,retention,budget);write_manifest(&root,&m)?;
        }else{
            if m.packages.len()+m.retired.len()>=MAX_PACKAGES{return Err("Retired packages need review before another update.".into());}
            if !super::relocate_unix::absent(&package_dir(&store,&digest_value))?{return Err("Unrecognized package directory; no overwrite allowed.".into());}
            begin_preparation(&store,&digest_value)?;
            let p=prepare(&store,archive,&digest_value,version,format,launch,deadline)?;
            m.pending=Some(Pending{package:p,retention,budget});write_manifest(&root,&m)?;
            recover(&root,&store,&mut m,deadline)?;
        }
    }else if op=="rollback"{
        let requested=input.get("snapshotId").and_then(Value::as_str).unwrap_or("previous");
        let p=m.packages.iter().find(|p|m.current.as_ref()!=Some(&p.digest)&&(requested=="previous"||requested==p.digest)).cloned().ok_or("Requested archive rollback unavailable.")?;
        let dir=package_dir(&store,&p.digest);verify(&dir,&p,deadline,false)?;launch_evidence(&dir.join("payload"),&p.launch,deadline)?;
        promote(&mut m,p,retention,budget);write_manifest(&root,&m)?;
    }else{if m.current.is_none(){return Err("No managed archive installed.".into());}m.current=None;trim(&mut m,retention,budget);write_manifest(&root,&m)?;}
    cleanup(&root,&store,&mut m,deadline)?;
    Ok(state(&store,&m))
}
pub(crate) struct StoragePackage{pub path:PathBuf,pub active:bool,pub entries:Vec<TreeEntry>}
pub(crate) struct StorageInfo{pub root:PathBuf,pub store:PathBuf,pub packages:Vec<StoragePackage>}
pub(super) fn reclaim_evidence(root:&Path,url:&str,original:&str,deadline:Instant)->Result<(String,Vec<super::relocate_unix::ArchiveOwnership>),String>{
    let mut m=read_manifest(root,url)?;
    if m.pending.is_some()||m.current.is_none(){return Err("Destination no longer has a confirmed active archive.".into());}
    let store=root.join(STORE);
    owned_dir(&store,fs::metadata(root).map_err(|e|e.to_string())?.dev())?;
    let mut packages=Vec::new();
    for p in m.packages.iter().chain(&m.retired){
        check(deadline)?;
        let tree=read_tree(&package_dir(&store,&p.digest),p)?;
        packages.push(super::relocate_unix::ArchiveOwnership{digest:p.digest.clone(),tree_digest:p.tree_digest.clone(),entries:tree.entries});
    }
    m.directory=original.into();
    let raw=serde_json::to_vec(&m).map_err(|e|e.to_string())?;
    Ok((digest(&raw),packages))
}
pub(crate) fn storage_info(raw:&str,url:&str,deadline:Instant)->Result<StorageInfo,String>{
    let root=directory(raw,false)?;let m=read_manifest(&root,url)?;
    if m.pending.is_some(){return Err("Archive transaction requires recovery.".into());}
    let store=root.join(STORE);owned_dir(&store,fs::metadata(&root).map_err(|e|e.to_string())?.dev())?;
    let mut packages=vec![];
    for p in m.packages.iter().chain(&m.retired){check(deadline)?;let path=package_dir(&store,&p.digest);let active=m.current.as_ref()==Some(&p.digest);let entries=if active{read_tree(&path,p)?.entries}else{vec![]};packages.push(StoragePackage{path,active,entries});}
    Ok(StorageInfo{root,store,packages})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn import_tree_requires_exact_package_paths_and_identifies_extras(){
        let entry=TreeEntry{path:"app".into(),directory:false,bytes:2,digest:Some("a".repeat(64)),executable:true};
        let extra=TreeEntry{path:"settings".into(),directory:false,bytes:1,digest:Some("b".repeat(64)),executable:false};
        assert_eq!(compare_import_trees(&[entry.clone()],&[entry.clone(),extra]).unwrap(),(vec!["app".to_owned()],vec!["settings".to_owned()]));
        assert!(compare_import_trees(&[entry.clone()],&[]).is_err());
        assert!(compare_import_trees(&[entry.clone()],&[TreeEntry{executable:false,..entry.clone()}]).is_err());
        assert!(compare_import_trees(&[entry.clone()],&[entry.clone(),entry]).is_err());
    }
    fn p(c:&str,bytes:u64)->Package{Package{digest:c.repeat(64),version:c.into(),format:"zip".into(),launch:if cfg!(target_os="macos"){"App.app".into()}else{"app".into()},tree_digest:"a".repeat(64),bytes}}
    #[test]fn pending_manifest_cannot_reuse_existing_digest_or_exceed_capacity(){
        let root=Path::new("/home/user/app");let url="https://github.com/a/b";
        let a=p("a",1);let b=p("b",1);
        let mut m=Manifest{schema:1,source_url:url.into(),directory:path_text(root).unwrap().into(),current:Some(a.digest.clone()),packages:vec![a.clone()],retired:vec![],pending:Some(Pending{package:b.clone(),retention:1,budget:1})};
        assert!(validate_manifest(&m,root,url).is_ok());
        m.pending.as_mut().unwrap().package=a.clone();
        assert!(validate_manifest(&m,root,url).is_err());
        assert!(recover(root,root,&mut m,Instant::now()+Duration::from_secs(5)).is_err());
        assert_eq!(m.current.as_ref(),Some(&a.digest));assert!(m.pending.is_some());
        m.pending.as_mut().unwrap().package=b.clone();m.retired.push(b.clone());
        assert!(validate_manifest(&m,root,url).is_err());
        m.retired=(1..MAX_PACKAGES).map(|i|Package{digest:format!("{i:064x}"),..a.clone()}).collect();
        assert!(validate_manifest(&m,root,url).is_err());
        m.retired.pop();assert!(validate_manifest(&m,root,url).is_ok());
    }
    #[test]fn retention_keeps_newest_rollback_even_over_budget(){let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:"/home/user/app".into(),current:None,packages:vec![],retired:vec![],pending:None};promote(&mut m,p("a",2<<30),2,1);promote(&mut m,p("b",2<<30),2,1);promote(&mut m,p("c",2<<30),2,1);assert_eq!(m.packages.len(),2);assert_eq!(m.retired[0].digest,"a".repeat(64));}
    #[cfg(target_os="linux")]
    #[test]
    fn archive_install_recover_and_repair_preserve_user_data(){
        struct Temp(PathBuf);
        impl Drop for Temp{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let nonce=SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
        let temp=Temp(std::env::temp_dir().join(format!("updainium-archive-{}-{nonce}",std::process::id())));
        fs::DirBuilder::new().mode(0o700).create(&temp.0).unwrap();
        let root=temp.0.canonicalize().unwrap();let store=root.join("store");fs::DirBuilder::new().mode(0o700).create(&store).unwrap();
        let archive=root.join("fixture.tar.gz");
        let mut tar=vec![];
        for (name,data,mode) in [("app",b"#!/bin/sh\nexit 0\n".as_slice(),0o755u32),("data",b"original".as_slice(),0o644)]{
            let mut h=[0u8;512];h[..name.len()].copy_from_slice(name.as_bytes());h[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());h[124..136].copy_from_slice(format!("{:011o}\0",data.len()).as_bytes());h[148..156].fill(b' ');h[156]=b'0';h[257..263].copy_from_slice(b"ustar\0");h[263..265].copy_from_slice(b"00");
            let sum=h.iter().map(|b|*b as u32).sum::<u32>();h[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());tar.extend(h);tar.extend(data);tar.resize((tar.len()+511)/512*512,0);
        }
        tar.extend([0u8;1024]);let mut zip=flate2::write::GzEncoder::new(Vec::new(),flate2::Compression::default());zip.write_all(&tar).unwrap();let raw=zip.finish().unwrap();fs::write(&archive,&raw).unwrap();
        let deadline=Instant::now()+Duration::from_secs(30);
        let original=root.join("existing");
        fs::DirBuilder::new().mode(0o700).create(&original).unwrap();
        fs::write(original.join("app"),b"#!/bin/sh\nexit 0\n").unwrap();fs::set_permissions(original.join("app"),fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(original.join("data"),b"original").unwrap();fs::write(original.join("settings"),b"user").unwrap();
        let reviewed=review_import(&original,&archive,&root,&digest(&raw),"v1","tar.gz","app",deadline,&||Ok(())).unwrap();
        assert_eq!(reviewed.owned_count,2);assert_eq!(reviewed.extra_sample,vec!["settings".to_owned()]);
        assert!(review_import(&original,&archive,&root,&digest(&raw),"v1","tar.gz","app",deadline,&||Err("cancelled".into())).is_err());
        fs::write(original.join("data"),b"modified").unwrap();
        assert!(review_import(&original,&archive,&root,&digest(&raw),"v1","tar.gz","app",deadline,&||Ok(())).is_err());
        assert_eq!(fs::read(original.join("settings")).unwrap(),b"user");
        let package=prepare(&store,&archive,&digest(&raw),"v1","tar.gz","app",deadline).unwrap();
        let mut m=Manifest{schema:1,source_url:"https://github.com/a/b".into(),directory:path_text(&root).unwrap().into(),current:None,packages:vec![],retired:vec![],pending:Some(Pending{package:package.clone(),retention:1,budget:1})};
        write_manifest(&root,&m).unwrap();recover(&root,&store,&mut m,deadline).unwrap();
        assert_eq!(m.current.as_deref(),Some(package.digest.as_str()));assert!(m.pending.is_none());
        let payload=package_dir(&store,&package.digest).join("payload");fs::write(payload.join("user"),b"keep").unwrap();fs::remove_file(payload.join("data")).unwrap();
        begin_preparation(&store,&package.digest).unwrap();let interrupted=stage_dir(&store,&package.digest);fs::create_dir(&interrupted).unwrap();fs::write(interrupted.join("partial"),b"keep interrupted").unwrap();
        restore_missing(&store,&package,&archive,deadline).unwrap();assert_eq!(fs::read(payload.join("data")).unwrap(),b"original");assert_eq!(fs::read(payload.join("user")).unwrap(),b"keep");
        assert!(!preparation_exists(&store,&package.digest).unwrap());
        let quarantined=fs::read_dir(&store).unwrap().flatten().find(|e|e.file_name().to_string_lossy().starts_with(".quarantine-")).unwrap();assert_eq!(fs::read(quarantined.path().join("partial")).unwrap(),b"keep interrupted");
        // Simulate a crash during verified stage retirement, after all missing files were restored.
        begin_preparation(&store,&package.digest).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&interrupted).unwrap();
        fs::write(interrupted.join("remaining"),b"preserve after crash").unwrap();
        restore_missing(&store,&package,&archive,deadline).unwrap();
        assert!(!preparation_exists(&store,&package.digest).unwrap());assert!(!interrupted.exists());
        assert_eq!(fs::read(payload.join("user")).unwrap(),b"keep");
        assert!(fs::read_dir(&store).unwrap().filter_map(Result::ok).any(|e|fs::read(e.path().join("remaining")).ok().as_deref()==Some(b"preserve after crash")));
        fs::write(payload.join("data"),b"modified").unwrap();fs::remove_file(payload.join("app")).unwrap();
        assert!(restore_missing(&store,&package,&archive,deadline).is_err());assert!(!payload.join("app").exists());assert_eq!(fs::read(payload.join("data")).unwrap(),b"modified");
    }
    #[test]fn preparation_quarantines_only_a_known_interrupted_stage(){
        let root=std::env::temp_dir().join(format!("updainium-preparation-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let root=fs::canonicalize(root).unwrap();
        let d="a".repeat(64);let stage=stage_dir(&root,&d);
        fs::DirBuilder::new().mode(0o700).create(&stage).unwrap();
        fs::write(stage.join("partial"),b"preserve").unwrap();
        assert!(begin_preparation(&root,&d).is_err());
        assert_eq!(fs::read(stage.join("partial")).unwrap(),b"preserve");
        fs::remove_dir_all(&stage).unwrap();
        begin_preparation(&root,&d).unwrap();
        fs::DirBuilder::new().mode(0o700).create(&stage).unwrap();
        fs::write(stage.join("partial"),b"preserve").unwrap();
        begin_preparation(&root,&d).unwrap();
        assert!(!stage.exists());
        let quarantined=fs::read_dir(&root).unwrap().flatten().find(|e|e.file_name().to_string_lossy().starts_with(".quarantine-")).unwrap();
        assert_eq!(fs::read(quarantined.path().join("partial")).unwrap(),b"preserve");
        clear_preparation(&root,&d).unwrap();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn archive_publication_never_replaces_even_an_empty_directory(){
        let root=std::env::temp_dir().join(format!("updainium-archive-publish-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();
        let stage=root.join("stage");let target=root.join("target");fs::create_dir(&stage).unwrap();fs::create_dir(&target).unwrap();
        fs::write(stage.join("package"),b"preserve").unwrap();
        let result=super::super::relocate_unix::publish(&stage,&target);
        assert!(result.is_err());assert!(target.is_dir());assert_eq!(fs::read(stage.join("package")).unwrap(),b"preserve");
        fs::remove_dir_all(root).unwrap();
    }
    #[test]fn launch_path_rejects_escape_and_internal_state(){for s in ["../app","/app","a//b","a/../b","a\\b",".updainium-archive.json"]{assert!(relative(s).is_err());}assert!(relative("wrapper/app").is_ok());}
}
