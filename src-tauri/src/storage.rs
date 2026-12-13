//! Bounded, explicitly requested inspection of tracked managed storage.
use serde::{Deserialize,Serialize};
use serde_json::Value;
use sha2::{Sha256,Digest};
use std::{collections::{HashSet,BTreeMap},fs,io::Read,path::{Path,PathBuf,Component},sync::{OnceLock,atomic::{AtomicBool,Ordering}},time::{Instant,Duration,UNIX_EPOCH}};
use tauri::{Manager,Emitter};
const MAX_ENTRIES:usize=100_000;
const MAX_CLEANUP_SELECTION:usize=256;
const MAX_MANIFEST:u64=8*1024*1024;
const MAX_HASH_BYTES:u64=8*1024*1024*1024;
const TIMEOUT:Duration=Duration::from_secs(30);
const MARKER:&str=".updainium-portable.json";
#[derive(Serialize,Clone,Default)]
#[serde(rename_all="camelCase")]
struct Size {bytes:u64,files:usize,complete:bool}
#[derive(Serialize,Clone)]
#[serde(rename_all="camelCase")]
pub struct AppStorage{source_id:String,name:String,volume:Option<String>,managed:Option<Size>,rollback:Option<Size>,native_measured:Option<Size>,native_estimated_bytes:Option<u64>,integrity:Option<Integrity>,error:Option<String>}
#[derive(Serialize,Clone,Default)]
#[serde(rename_all="camelCase")]
struct Integrity{checked:usize,missing:usize,modified:usize,complete:bool}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct StorageInventory{apps:Vec<AppStorage>,cancelled:bool,complete:bool}
struct Budget<'a>{deadline:Instant,cancel:&'a AtomicBool,entries:usize,hashed:u64}
impl Budget<'_>{
    fn check(&self)->Result<(),String>{if self.cancel.load(Ordering::Acquire){Err("Storage scan cancelled.".into())}else if Instant::now()>=self.deadline{Err("Storage scan time budget exceeded.".into())}else{Ok(())}}
    fn entry(&mut self)->Result<(),String>{self.check()?;self.entries+=1;if self.entries>MAX_ENTRIES{return Err("Storage entry budget exceeded.".into());}Ok(())}
}
static ACTIVE:OnceLock<crate::request_registry::SingleRequestRegistry>=OnceLock::new();
fn active()->&'static crate::request_registry::SingleRequestRegistry{ACTIVE.get_or_init(Default::default)}
fn settings(dir:&Path)->Result<Vec<Value>,String>{
    let raw=crate::external_store::read_settings(dir)?.ok_or("No catalog is available.")?;
    let value:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    if value["version"]!=1{return Err("Unsupported catalog schema.".into());}
    let rows=value.get("sources").and_then(Value::as_array).filter(|a|a.len()<=1000).ok_or("Invalid catalog.")?;
    let mut ids=HashSet::new();
    if rows.iter().any(|row|!row.is_object()||!row["id"].as_str().is_some_and(|id|crate::external::valid_id(id)&&ids.insert(id))||
        (!row["downloadPath"].is_null()&&!row["downloadPath"].as_str().is_some_and(|path|!path.is_empty()&&path.len()<=4096&&!path.chars().any(char::is_control)))){
        return Err("Invalid or ambiguous storage catalog.".into());
    }
    Ok(rows.clone())
}
fn safe_meta(path:&Path)->Result<fs::Metadata,String>{
    let meta=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    if meta.file_type().is_symlink()||(!meta.is_dir()&&!meta.is_file()){return Err("Unsafe link or special file.".into());}
    #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err("Reparse point is not supported.".into());}}
    Ok(meta)
}
fn safe_dir(path:&Path)->Result<(),String>{
    if !path.is_absolute()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Invalid absolute directory.".into());}
    for p in path.ancestors(){if !safe_meta(p)?.is_dir(){return Err("Invalid directory ancestor.".into());}}
    Ok(())
}
#[cfg(windows)]
pub(crate) fn fixed_drive(path:&Path)->Result<String,String>{
    use std::{path::Prefix,os::windows::ffi::OsStrExt};
    let Some(Component::Prefix(prefix))=path.components().next() else{return Err("Local drive required.".into());};
    let Prefix::Disk(letter)=prefix.kind()else{return Err("Local drive required.".into());};
    let volume=format!("{}:\\",letter.to_ascii_uppercase() as char);
    let wide:Vec<u16>=std::ffi::OsStr::new(&volume).encode_wide().chain(Some(0)).collect();
    // DRIVE_FIXED = 3; removable and network volumes are not scanned.
    if unsafe{windows_sys::Win32::Storage::FileSystem::GetDriveTypeW(wide.as_ptr())}!=3{return Err("Only fixed local drives are supported.".into());}
    Ok(volume)
}
fn relative(raw:&str)->Result<PathBuf,String>{
    if raw.is_empty()||raw.len()>4096{return Err("Invalid manifest path.".into());}
    let mut path=PathBuf::new();
    for p in raw.split(['/', '\\']){
        if p.is_empty()||p=="."||p==".."||p.eq_ignore_ascii_case(MARKER)||p.ends_with(['.',' '])||p.chars().any(|c|c.is_control()||"<>:\"|?*".contains(c)){return Err("Unsafe manifest path.".into());}
        let stem=p.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        if matches!(stem.as_str(),"CON"|"PRN"|"AUX"|"NUL"|"CONIN$"|"CONOUT$")||((stem.starts_with("COM")||stem.starts_with("LPT"))&&stem[3..].chars().count()==1&&stem[3..].chars().all(|c|c.is_ascii_digit()||"¹²³".contains(c))){return Err("Reserved manifest path.".into());}
        path.push(p);
    }Ok(path)
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Manifest{schema:u32,source_url:String,directory_key:String,version:Option<String>,executable:Option<String>,files:Vec<Owned>}
#[derive(Deserialize)]
struct Owned{path:String,sha256:String}
fn manifest(root:&Path,url:&str,key:&str)->Result<Manifest,String>{
    safe_dir(root)?;
    let path=root.join(MARKER);let meta=safe_meta(&path)?;
    if !meta.is_file()||meta.len()>MAX_MANIFEST{return Err("Managed manifest is unavailable or oversized.".into());}
    let mut raw=Vec::new();crate::open_regular_file(&path)?.take(MAX_MANIFEST+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;
    if raw.len() as u64!=meta.len()||raw.len() as u64>MAX_MANIFEST||!unchanged_file(&path,&meta){return Err("Managed manifest changed during inspection or exceeds limit.".into());}
    let m:Manifest=serde_json::from_slice(&raw).map_err(|_|"Invalid managed manifest.")?;
    let same=if url.starts_with("https://github.com/"){m.source_url.eq_ignore_ascii_case(url)}else{m.source_url==url};
    if m.schema!=1||!same||!m.directory_key.eq_ignore_ascii_case(key)||m.version.is_some()!=m.executable.is_some()||m.files.len()>MAX_ENTRIES{return Err("Manifest ownership or schema is not confirmed.".into());}
    let mut seen=HashSet::new();
    for file in &m.files{relative(&file.path)?;if file.sha256.len()!=64||!file.sha256.bytes().all(|b|b.is_ascii_hexdigit())||!seen.insert(file.path.replace('\\',"/").to_lowercase()){return Err("Invalid managed file manifest.".into());}}
    if let Some(exe)=&m.executable{relative(exe)?;if !seen.contains(&exe.replace('\\',"/").to_lowercase()){return Err("Executable is not package-owned.".into());}}
    Ok(m)
}
/// A verified inactive managed installation, without scanning or deleting its user data.
pub(crate) fn uninstalled_paths(raw:&str,url:&str,source_id:&str)->Result<Vec<PathBuf>,String>{
    #[cfg(windows)]{
        let root=PathBuf::from(raw.replace('/',"\\").trim_end_matches('\\'));
        fixed_drive(&root)?;safe_dir(&root)?;
        let key=format!("{:X}",Sha256::digest(root.to_string_lossy().to_uppercase().as_bytes()));
        let parent=root.parent().ok_or("Missing managed parent.")?;
        if exists_or_uncertain(&parent.join(format!(".updainium-txn-{key}"))){return Err("Pending portable transaction requires recovery.".into());}
        let m=manifest(&root,url,&key)?;
        if m.version.is_some()||m.executable.is_some()||!m.files.is_empty(){return Err("Managed installation is not confirmed uninstalled.".into());}
        let mut protected=vec![root.clone()];
        let prefixes=[format!(".updainium-snapshot-{key}-"),format!(".updainium-preserved-{key}-")];
        let exact=[format!(".updainium-previous-{key}"),format!(".updainium-previous-{source_id}")];
        for (index,item) in fs::read_dir(parent).map_err(|e|e.to_string())?.enumerate(){
            if index>=4096{return Err("Recovery path inventory exceeds limit.".into());}
            let item=item.map_err(|e|e.to_string())?;
            let name=item.file_name().to_string_lossy().into_owned();
            if exact.iter().any(|v|v.eq_ignore_ascii_case(&name))||prefixes.iter().any(|v|name.to_ascii_lowercase().starts_with(&v.to_ascii_lowercase())){
                let path=item.path();manifest(&path,url,&key)?;protected.push(path);
            }
        }
        Ok(protected)
    }
    #[cfg(target_os="linux")]{
        let _=source_id;
        if Path::new(raw).join(crate::portable::unix_archive::MARKER).exists(){
            let info=crate::portable::unix_archive::storage_info(raw,url,Instant::now()+TIMEOUT)?;
            if info.packages.iter().any(|p|p.active){return Err("Managed installation is not confirmed uninstalled.".into());}
            let mut paths=vec![info.root];paths.extend(info.packages.into_iter().map(|p|p.path));return Ok(paths);
        }
        let info=crate::portable::appimage::storage_info(raw,url)?;
        if info.packages.iter().any(|p|p.active){return Err("Managed installation is not confirmed uninstalled.".into());}
        let mut paths=vec![info.root];
        paths.extend(info.packages.into_iter().map(|p|p.path));
        Ok(paths)
    }
    #[cfg(target_os="macos")]{
        let _=source_id;
        let info=crate::portable::unix_archive::storage_info(raw,url,Instant::now()+TIMEOUT)?;
        if info.packages.iter().any(|p|p.active){return Err("Managed installation is not confirmed uninstalled.".into());}
        let mut paths=vec![info.root];paths.extend(info.packages.into_iter().map(|p|p.path));Ok(paths)
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(raw,url,source_id);Err("Verified managed uninstall is unavailable.".into())}
}
fn measure(root:&Path,budget:&mut Budget<'_>)->Size{measure_excluding(root,budget,None)}
fn measure_excluding(root:&Path,budget:&mut Budget<'_>,excluded:Option<&Path>)->Size{
    let mut size=Size{complete:true,..Default::default()};
    let mut pending=vec![(root.to_path_buf(),0usize)];
    #[cfg(unix)] let root_dev={use std::os::unix::fs::MetadataExt;safe_meta(root).ok().map(|m|m.dev())};
    while let Some((dir,depth))=pending.pop(){
        if budget.check().is_err()||depth>32||pending.len()>MAX_ENTRIES{size.complete=false;break;}
        if safe_dir(&dir).is_err(){size.complete=false;continue;}
        let entries=match fs::read_dir(&dir){Ok(v)=>v,Err(_)=>{size.complete=false;continue;}};
        for entry in entries{
            if budget.entry().is_err(){size.complete=false;return size;}
            let Ok(entry)=entry else{size.complete=false;continue;};let path=entry.path();
            if excluded==Some(path.as_path()){continue;}
            #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if safe_meta(&path).ok().map(|m|m.dev())!=root_dev{size.complete=false;continue;}}
            match safe_meta(&path){
                Ok(meta) if meta.is_dir()=>pending.push((path,depth+1)),
                Ok(meta) if meta.is_file()=>{size.bytes=size.bytes.saturating_add(meta.len());size.files+=1;},
                _=>size.complete=false,
            }
        }
    }
    size
}
fn unchanged_file(path:&Path,before:&fs::Metadata)->bool{
    before.is_file()&&revision(before).is_some_and(|stamp|safe_meta(path).ok().filter(|m|m.is_file()).and_then(|m|revision(&m)).as_deref()==Some(stamp.as_str()))
}
fn same_volume(root:&Path,meta:&fs::Metadata)->bool{
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        safe_meta(root).is_ok_and(|base|base.dev()==meta.dev())
    }
    #[cfg(not(unix))]{let _=(root,meta);true}
}
fn verify(root:&Path,m:&Manifest,budget:&mut Budget<'_>)->Integrity{
    let mut result=Integrity{complete:true,..Default::default()};
    for owned in &m.files{
        if budget.entry().is_err(){result.complete=false;break;}
        let Ok(rel)=relative(&owned.path)else{result.complete=false;continue;};let path=root.join(rel);
        if !path.parent().is_some_and(|p|safe_dir(p).is_ok()){result.complete=false;continue;}
        let meta=match fs::symlink_metadata(&path){Ok(v)=>v,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{result.missing+=1;result.checked+=1;continue;},Err(_)=>{result.complete=false;continue;}};
        if !meta.is_file()||safe_meta(&path).is_err()||!same_volume(root,&meta){result.complete=false;continue;}
        if budget.hashed.saturating_add(meta.len())>MAX_HASH_BYTES{result.complete=false;break;}
        let Ok(mut file)=crate::open_regular_file(&path)else{result.complete=false;continue;};
        let Some(stamp)=revision(&meta)else{result.complete=false;continue;};
        if file.metadata().ok().and_then(|m|revision(&m)).as_deref()!=Some(stamp.as_str()){result.complete=false;continue;}
        let mut sha=Sha256::new();let mut buf=[0u8;65536];let mut bytes=0u64;let mut ok=true;
        loop{
            if budget.check().is_err(){ok=false;break;}
            match file.read(&mut buf){
                Ok(0)=>break,
                Ok(n)=>{bytes+=n as u64;budget.hashed=budget.hashed.saturating_add(n as u64);if budget.hashed>MAX_HASH_BYTES||bytes>meta.len(){ok=false;break;}sha.update(&buf[..n]);},
                Err(_)=>{ok=false;break;}
            }
        }
        if !ok||bytes!=meta.len()||file.metadata().ok().and_then(|m|revision(&m)).as_deref()!=Some(stamp.as_str())||!unchanged_file(&path,&meta){result.complete=false;continue;}
        result.checked+=1;if !format!("{:x}",sha.finalize()).eq_ignore_ascii_case(&owned.sha256){result.modified+=1;}
    }
    result
}
#[cfg(windows)]
fn managed(row:&Value,budget:&mut Budget<'_>,verify_files:bool,seen:&mut Vec<PathBuf>,output:&mut AppStorage)->Result<(),String>{
    let raw=row.get("portableDirectory").and_then(Value::as_str).ok_or("No managed installation.")?;
    let url=row.get("url").and_then(Value::as_str).ok_or("No repository identity.")?;
    crate::external::repository_url(url)?;
    let root=PathBuf::from(raw.replace('/',"\\").trim_end_matches('\\'));
    output.volume=Some(fixed_drive(&root)?);
    if root.parent().is_none()||root.file_name().is_none()||root.ancestors().skip(1).any(|p|exists_or_uncertain(&p.join(MARKER))){return Err("Invalid or nested managed directory.".into());}
    safe_dir(&root)?;
    let canonical=windows_path_key(&root)?;
    if seen.iter().any(|p|canonical.starts_with(p)||p.starts_with(&canonical)){return Err("Overlapping managed directory excluded from totals.".into());}
    let key=format!("{:X}",Sha256::digest(root.to_string_lossy().to_uppercase().as_bytes()));
    let lock=crate::portable::directory_lock(raw)?;let _guard=lock.try_lock().map_err(|_|"Portable operation is active.")?;
    let parent=root.parent().ok_or("Missing parent.")?;
    if exists_or_uncertain(&parent.join(format!(".updainium-txn-{key}"))){return Err("Portable transaction requires recovery.".into());}
    let m=manifest(&root,url,&key)?;
    seen.push(canonical);
    output.managed=Some(measure(&root,budget));
    if verify_files&&m.version.is_some(){output.integrity=Some(verify(&root,&m,budget));}
    let mut rollback=Size{complete:true,..Default::default()};
    let prefix=format!(".updainium-snapshot-{key}-");
    let preserved=format!(".updainium-preserved-{key}-");
    let previous=format!(".updainium-previous-{key}");
    let legacy=format!(".updainium-previous-{}",output.source_id);
    for item in fs::read_dir(parent).map_err(|e|e.to_string())?{
        if budget.entry().is_err(){rollback.complete=false;break;}
        let Ok(item)=item else{rollback.complete=false;continue;};let name=item.file_name().to_string_lossy().into_owned();
        let lower=name.to_ascii_lowercase();
        if !name.eq_ignore_ascii_case(&previous)&&!name.eq_ignore_ascii_case(&legacy)&&!lower.starts_with(&prefix.to_ascii_lowercase())&&!lower.starts_with(&preserved.to_ascii_lowercase()){continue;}
        let path=item.path();
        if manifest(&path,url,&key).is_err()||reserve_location(&path,seen).is_err(){rollback.complete=false;continue;}
        let size=measure(&path,budget);rollback.bytes=rollback.bytes.saturating_add(size.bytes);rollback.files+=size.files;rollback.complete &= size.complete;
    }
    output.rollback=Some(rollback);Ok(())
}
#[cfg(target_os="linux")]
fn managed(row:&Value,budget:&mut Budget<'_>,verify_files:bool,seen:&mut Vec<PathBuf>,output:&mut AppStorage)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    let raw=row.get("portableDirectory").and_then(Value::as_str).ok_or("No managed installation.")?;
    let url=row.get("url").and_then(Value::as_str).ok_or("No repository identity.")?;
    let lock=crate::portable::directory_lock(raw)?;let _guard=lock.try_lock().map_err(|_|"Portable operation is active.")?;
    if Path::new(raw).join(crate::portable::unix_archive::MARKER).exists(){return archive_storage(raw,url,budget,verify_files,seen,output);}
    let info=crate::portable::appimage::storage_info(raw,url)?;
    let canonical=fs::canonicalize(&info.root).map_err(|e|e.to_string())?;
    if seen.iter().any(|p|canonical.starts_with(p)||p.starts_with(&canonical)){return Err("Overlapping managed directory excluded from totals.".into());}
    seen.push(canonical);
    let dev=fs::metadata(&info.root).map_err(|e|e.to_string())?.dev();
    output.volume=Some(format!("device {dev}"));
    let mut active=measure_excluding(&info.root,budget,Some(&info.store));
    let mut rollback=Size{complete:true,..Default::default()};
    let mut integrity=Integrity{complete:true,..Default::default()};
    for p in info.packages{
        let size=if budget.entry().is_ok(){safe_meta(&p.path).ok().filter(|m|m.is_file()&&m.dev()==dev)}else{None};
        let target=if p.active{&mut active}else{&mut rollback};
        if let Some(meta)=size{target.bytes=target.bytes.saturating_add(meta.len());target.files+=1;
            if verify_files&&p.active{
                if budget.hashed.saturating_add(meta.len())>MAX_HASH_BYTES||budget.check().is_err(){integrity.complete=false;}
                else{
                    let mut sha=Sha256::new();let mut total=0u64;let mut buffer=[0u8;65536];
                    let result=(||->Result<(),String>{let mut file=crate::open_regular_file(&p.path)?;
                        if !crate::regular_file_unchanged(&p.path,&file,&meta){return Err("Package changed during inspection.".into());}
                        loop{budget.check()?;let n=file.read(&mut buffer).map_err(|e|e.to_string())?;if n==0{break;}total+=n as u64;budget.hashed+=n as u64;if total>meta.len()||budget.hashed>MAX_HASH_BYTES{return Err("Package changed during inspection.".into());}sha.update(&buffer[..n]);}
                        if !p.path.parent().is_some_and(|parent|safe_dir(parent).is_ok())||!crate::regular_file_unchanged(&p.path,&file,&meta){return Err("Package changed during inspection.".into());}Ok(())})();
                    if result.is_ok()&&total==meta.len(){integrity.checked+=1;if format!("{:x}",sha.finalize())!=p.digest{integrity.modified+=1;}}else{integrity.complete=false;}
                }
            }
        }else{target.complete=false;if verify_files&&p.active{match fs::symlink_metadata(&p.path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{integrity.checked+=1;integrity.missing+=1;},_=>integrity.complete=false}}}
    }
    output.managed=Some(active);output.rollback=Some(rollback);if verify_files{output.integrity=Some(integrity);}Ok(())
}
#[cfg(any(target_os="linux",target_os="macos"))]
fn archive_storage(raw:&str,url:&str,budget:&mut Budget<'_>,verify_files:bool,seen:&mut Vec<PathBuf>,output:&mut AppStorage)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    let info=crate::portable::unix_archive::storage_info(raw,url,budget.deadline)?;
    let canonical=fs::canonicalize(&info.root).map_err(|e|e.to_string())?;
    if seen.iter().any(|p|canonical.starts_with(p)||p.starts_with(&canonical)){return Err("Overlapping managed directory excluded from totals.".into());}
    seen.push(canonical);
    let dev=fs::metadata(&info.root).map_err(|e|e.to_string())?.dev();output.volume=Some(format!("device {dev}"));
    let mut active=measure_excluding(&info.root,budget,Some(&info.store));let mut rollback=Size{complete:true,..Default::default()};
    let mut integrity=Integrity{complete:true,..Default::default()};
    for p in info.packages{
        budget.check()?;
        let size=measure(&p.path,budget);let target=if p.active{&mut active}else{&mut rollback};
        target.bytes=target.bytes.saturating_add(size.bytes);target.files+=size.files;target.complete &=size.complete;
        if p.active&&verify_files{
            let manifest=Manifest{schema:1,source_url:url.into(),directory_key:String::new(),version:None,executable:None,files:p.entries.iter().filter_map(|e|e.digest.as_ref().map(|d|Owned{path:e.path.clone(),sha256:d.clone()})).collect()};
            integrity=verify(&p.path.join("payload"),&manifest,budget);
            for e in p.entries.iter().filter(|e|e.executable){
                if budget.check().is_err(){integrity.complete=false;break;}
                if let Ok(rel)=relative(&e.path){match safe_meta(&p.path.join("payload").join(rel)){
                    Ok(m) if m.is_file()&&m.mode()&0o100==0=>{integrity.modified+=1;},Ok(_)=>(),Err(_)=>integrity.complete=false,
                }}
            }
        }
    }
    output.managed=Some(active);output.rollback=Some(rollback);if verify_files{output.integrity=Some(integrity);}Ok(())
}
#[cfg(target_os="macos")]
fn managed(row:&Value,budget:&mut Budget<'_>,verify_files:bool,seen:&mut Vec<PathBuf>,output:&mut AppStorage)->Result<(),String>{
    let raw=row.get("portableDirectory").and_then(Value::as_str).ok_or("No managed installation.")?;
    let url=row.get("url").and_then(Value::as_str).ok_or("No repository identity.")?;
    let lock=crate::portable::directory_lock(raw)?;let _guard=lock.try_lock().map_err(|_|"Portable operation is active.")?;
    archive_storage(raw,url,budget,verify_files,seen,output)
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
fn managed(_: &Value,_:&mut Budget<'_>,_:bool,_:&mut Vec<PathBuf>,_:&mut AppStorage)->Result<(),String>{Err("Managed portable storage is unavailable on this platform.".into())}
fn direct_identifier(row:&Value)->Option<&str>{
    if row["packageIdentity"].is_object()||row["portableDirectory"].is_string(){return None}
    row["appIdentifier"].as_str().filter(|id|crate::validate_identifier(id).is_ok())
}
#[cfg(windows)]
fn windows_path_key(path:&Path)->Result<PathBuf,String>{
    let canonical=fs::canonicalize(path).map_err(|e|e.to_string())?;
    let raw=canonical.to_str().ok_or("Non-Unicode path.")?;
    let local=raw.strip_prefix(r"\\?\").ok_or("Nonlocal installation path.")?;
    let key=PathBuf::from(local.to_lowercase());fixed_drive(&key)?;Ok(key)
}
fn reserve_location(path:&Path,seen:&mut Vec<PathBuf>)->Result<PathBuf,String>{
    safe_dir(path)?;
    #[cfg(windows)] let canonical=windows_path_key(path)?;
    #[cfg(not(windows))] let canonical=fs::canonicalize(path).map_err(|e|e.to_string())?;
    if canonical.parent().is_none()||seen.iter().any(|p|canonical.starts_with(p)||p.starts_with(&canonical)){return Err("Overlapping native installation excluded from volume totals.".into());}
    seen.push(canonical.clone());Ok(canonical)
}
fn native_size(row:&Value,evidence:&[crate::installed_inventory::SizeEvidence],budget:&mut Budget<'_>,seen:&mut Vec<PathBuf>,used:&mut HashSet<String>,output:&mut AppStorage)->Result<(),String>{
    let Some(id)=direct_identifier(row)else{return Ok(())};
    budget.check()?;
    // Native identifiers are compared conservatively across scopes/views.
    let mut matched=evidence.iter().filter(|e|e.id.eq_ignore_ascii_case(id));
    let Some(entry)=matched.next()else{return Ok(())};
    if matched.next().is_some()||used.contains(&id.to_ascii_lowercase()){return Err("Duplicate or ambiguous native installation excluded from totals.".into());}
    used.insert(id.to_ascii_lowercase());
    #[cfg(windows)]{
        output.native_estimated_bytes=entry.bytes;
        if let (Some(_),Some(location))=(entry.bytes,entry.location.as_deref()){
            let p=Path::new(location);
            if let Ok(volume)=fixed_drive(p){
                match reserve_location(p,seen){Ok(_)=>output.volume=Some(volume),Err(e)=>{output.error=Some(e);}}
            }
        }
    }
    #[cfg(target_os="macos")]{
        use std::os::unix::fs::MetadataExt;
        if let Some(location)=entry.location.as_deref(){
            let p=Path::new(location);
            if p.extension().and_then(|v|v.to_str())!=Some("app"){return Err("Native app bundle path is unavailable.".into());}
            let canonical=reserve_location(p,seen)?;
            output.volume=Some(format!("device {}",fs::metadata(&canonical).map_err(|e|e.to_string())?.dev()));
            output.native_measured=Some(measure(&canonical,budget));
        }
    }
    #[cfg(not(any(windows,target_os="macos")))]{let _=(entry,seen,output);}
    Ok(())
}
#[tauri::command]
pub async fn storage_inventory(app:tauri::AppHandle,request_id:String,verify_files:bool)->Result<StorageInventory,String>{
    let lease=active().start(request_id.clone())?;
    let dir=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=crate::request_registry::CancelOnDrop(flag.clone());
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let mut rows=settings(&dir)?;
        // Managed roots take priority over potentially overlapping native metadata.
        rows.sort_by_key(|r|!r["portableDirectory"].is_string());
        let mut budget=Budget{deadline:Instant::now()+TIMEOUT,cancel:&lease.flag,entries:0,hashed:0};
        let mut native:Option<Result<Vec<crate::installed_inventory::SizeEvidence>,String>>=None;
        let mut apps=Vec::new();let mut seen=Vec::new();let mut used=HashSet::new();
        let count=rows.len();
        for row in rows{
            if budget.check().is_err(){break;}
            let Some(id)=row.get("id").and_then(Value::as_str)else{continue;};
            let mut item=AppStorage{source_id:id.into(),name:row.get("repo").and_then(Value::as_str).unwrap_or(id).into(),volume:None,managed:None,rollback:None,native_measured:None,native_estimated_bytes:None,integrity:None,error:None};
            if row.get("portableDirectory").and_then(Value::as_str).is_some(){if let Err(e)=managed(&row,&mut budget,verify_files,&mut seen,&mut item){item.error=Some(e);}}
            else if cfg!(any(windows,target_os="macos"))&&direct_identifier(&row).is_some(){
                let evidence=native.get_or_insert_with(||crate::installed_inventory::size_inventory(&lease.flag,budget.deadline));
                match evidence{Ok(rows)=>if let Err(e)=native_size(&row,rows,&mut budget,&mut seen,&mut used,&mut item){item.error=Some(e);},Err(e)=>item.error=Some(e.clone())}
            }
            apps.push(item);
            let _=app.emit("storage-progress",serde_json::json!({"requestId":request_id,"completed":apps.len(),"total":count}));
        }
        let cancelled=lease.flag.load(Ordering::Acquire);
        let complete=!cancelled&&budget.check().is_ok()&&apps.len()==count&&apps.iter().all(|a|a.error.is_none()&&a.managed.as_ref().is_none_or(|s|s.complete)&&a.rollback.as_ref().is_none_or(|s|s.complete)&&a.native_measured.as_ref().is_none_or(|s|s.complete)&&a.integrity.as_ref().is_none_or(|s|s.complete));
        let cancelled=lease.flag.load(Ordering::Acquire);
        Ok(StorageInventory{apps,cancelled,complete:complete&&!cancelled})
    });
    match tokio::time::timeout(TIMEOUT+Duration::from_secs(2),worker).await{
        Ok(result)=>result.map_err(|_|"Storage worker failed.".to_owned())?,
        Err(_)=>{flag.store(true,Ordering::Release);Err("Storage scan timed out; the previous worker must finish before retrying.".into())}
    }
}
#[tauri::command]
pub fn cancel_storage_inventory(request_id:String)->Result<bool,String>{
    active().cancel(&request_id)
}
#[derive(Serialize,Deserialize,Clone)]
#[serde(rename_all="camelCase")]
pub struct CacheCandidate{file_name:String,bytes:u64,revision:String,#[serde(default)]interrupted_prefetch:bool,#[serde(default,skip_serializing_if="Option::is_none")]recovery_kind:Option<RecoveryKind>}
#[derive(Serialize,Deserialize,Clone,Copy,PartialEq,Eq,Debug)]
#[serde(rename_all="camelCase")]
enum RecoveryKind{ForegroundPartial,OrphanPayload,OrphanMetadata}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct CachePreview{entries:Vec<CacheCandidate>,protected_bytes:u64,complete:bool,usage:CacheUsage}
#[derive(Serialize,Default)]
#[serde(rename_all="camelCase")]
struct CacheUsage{completed_bytes:u64,referenced_bytes:u64,resumable_bytes:u64,interrupted_bytes:u64,reclaimable_bytes:u64,metadata_bytes:u64,unknown_bytes:u64,known_files:usize,unknown_files:usize}
fn protected_names(rows:&[Value])->HashSet<String>{
    rows.iter().filter_map(|row|row["downloadPath"].as_str()).filter_map(|p|Path::new(p).file_name()?.to_str().map(|name|name.to_lowercase())).collect()
}
pub(crate) fn automatic_cleanup_allowed(config:&Path,name:&str)->bool{
    settings(config).is_ok_and(|rows|!protected_names(&rows).contains(&name.to_lowercase()))
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct CleanupResult{removed:usize,freed_bytes:u64,failed:usize}
pub(crate) fn owned_cache_name(name:&str)->bool{
    name.strip_prefix("asset-").and_then(|v|v.split_once('-')).is_some_and(|(key,tail)|key.len()==64&&key.bytes().all(|b|b.is_ascii_hexdigit())&&!tail.is_empty()&&tail.len()<=160&&!tail.starts_with('.')&&!tail.ends_with('.')&&tail.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b'_'))&&!crate::is_installer_sidecar(Path::new(name)))
}
// Foreground partials carry resumable validators. A hidden background
// temporary never does and may be explicitly reclaimed after an interrupted
// process. Never interpret an arbitrary hidden file as one of our transfers.
fn prefetch_partial_name(name:&str)->Option<&str>{
    name.strip_prefix('.')?.strip_suffix(".download").filter(|base|owned_cache_name(base))
}
fn stale_prefetch(meta:&fs::Metadata,now:std::time::SystemTime)->bool{
    meta.modified().ok().and_then(|at|now.duration_since(at).ok()).is_some_and(|age|age>=Duration::from_secs(24*60*60))
}
fn revision(meta:&fs::Metadata)->Option<String>{
    let time=meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    let mut evidence=format!("{}:{}",meta.len(),time.as_nanos());
    if let Some(created)=meta.created().ok().and_then(|v|v.duration_since(UNIX_EPOCH).ok()){evidence.push_str(&format!(":{}",created.as_nanos()));}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        evidence.push_str(&format!(":{}:{}:{}:{}",meta.dev(),meta.ino(),meta.ctime(),meta.ctime_nsec()));
    }
    Some(format!("{:x}",Sha256::digest(evidence.as_bytes())))
}
fn exists_or_uncertain(path:&Path)->bool{
    match fs::symlink_metadata(path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>false,_=>true}
}
// Require positive completed, source-bound metadata rather than recognizing a
// filename alone. Both explicit and automatic cleanup use this same contract.
pub(crate) fn completed_sidecar_revision(cache:&Path,name:&str,size:u64)->Option<String>{completed_sidecar_revision_for_source(cache,name,size,None)}
pub(crate) fn completed_sidecar_revision_for_source(cache:&Path,name:&str,size:u64,expected_source:Option<&str>)->Option<String>{
    if !owned_cache_name(name)||exists_or_uncertain(&cache.join(format!("{name}.download")))||exists_or_uncertain(&cache.join(format!(".{name}.download"))){return None;}
    let path=cache.join(format!("{name}.meta"));
    let meta=safe_meta(&path).ok().filter(|m|m.is_file()&&m.len()<=64*1024)?;
    let mut raw=Vec::new();
    crate::open_regular_file(&path).ok()?.take(64*1024+1).read_to_end(&mut raw).ok()?;
    if raw.len() as u64!=meta.len(){return None;}
    let binding:crate::DownloadMeta=serde_json::from_slice(&raw).ok()?;
    if binding.received!=size||!binding.source_id.as_deref().is_some_and(crate::external::valid_id)||expected_source.is_some_and(|id|binding.source_id.as_deref()!=Some(id))||binding.sha256.as_deref().is_some_and(|hash|hash.len()!=64||!hash.bytes().all(|b|b.is_ascii_hexdigit())){return None;}
    let stamp=revision(&meta)?;
    if safe_meta(&path).ok().and_then(|m|revision(&m)).as_deref()!=Some(stamp.as_str()){return None;}
    Some(format!("{:x}",Sha256::digest([stamp.as_bytes(),raw.as_slice()].concat())))
}
fn completed_revision(cache:&Path,name:&str,meta:&fs::Metadata)->Option<String>{
    let file=revision(meta)?;
    let sidecar=completed_sidecar_revision(cache,name,meta.len())?;
    Some(format!("{:x}",Sha256::digest([file.as_bytes(),sidecar.as_bytes()].concat())))
}
fn recovery_base(name:&str)->Option<&str>{
    name.strip_suffix(".download.meta").or_else(||name.strip_suffix(".download")).or_else(||name.strip_suffix(".meta")).filter(|base|owned_cache_name(base))
}
fn recovery_revision(cache:&Path,name:&str,meta:&fs::Metadata,protected:&HashSet<String>,now:std::time::SystemTime)->Option<(RecoveryKind,String)>{
    if !stale_prefetch(meta,now)||!meta.is_file(){return None;}
    let base=recovery_base(name).or_else(||owned_cache_name(name).then_some(name))?;
    if protected.contains(&base.to_lowercase())||protected.contains(&name.to_lowercase()){return None;}
    let partial=cache.join(format!("{base}.download"));
    let hidden=cache.join(format!(".{base}.download"));
    let completed=cache.join(base);
    let kind=if name.ends_with(".download"){
        if exists_or_uncertain(&hidden){return None;}RecoveryKind::ForegroundPartial
    }else if name.ends_with(".meta"){
        if exists_or_uncertain(&partial)||exists_or_uncertain(&hidden)||exists_or_uncertain(&completed){return None;}
        RecoveryKind::OrphanMetadata
    }else{
        if exists_or_uncertain(&partial)||exists_or_uncertain(&hidden)||completed_revision(cache,name,meta).is_some(){return None;}
        RecoveryKind::OrphanPayload
    };
    // Bind the related file and sidecar stamps; neither an unsafe link nor
    // a changed sibling may authorize discarding the reviewed candidate.
    let mut stamps=vec![revision(meta)?];
    for sibling in [partial,hidden,completed,cache.join(format!("{base}.meta")),cache.join(format!("{base}.download.meta"))]{
        match fs::symlink_metadata(&sibling){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>stamps.push("missing".into()),
            Ok(_)=>{let m=safe_meta(&sibling).ok()?;if !m.is_file(){return None;}stamps.push(revision(&m)?);},
            Err(_)=>return None,
        }
    }
    Some((kind,format!("{:x}",Sha256::digest(stamps.join(":").as_bytes()))))
}
fn cache_preview(cache:&Path,rows:&[Value])->Result<CachePreview,String>{
    let mut result=CachePreview{entries:vec![],protected_bytes:0,complete:true,usage:CacheUsage::default()};
    match fs::symlink_metadata(cache){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(result),Err(e)=>return Err(e.to_string()),Ok(_)=>{}}
    safe_dir(cache)?;
    let deadline=Instant::now()+TIMEOUT;
    let protected=protected_names(rows);
    for (index,entry) in fs::read_dir(cache).map_err(|e|e.to_string())?.enumerate(){
        if index>=MAX_ENTRIES||Instant::now()>=deadline{result.complete=false;break;}
        let Ok(entry)=entry else{result.complete=false;continue;};
        let Some(name)=entry.file_name().to_str().map(str::to_owned)else{result.complete=false;continue;};
        let interrupted=prefetch_partial_name(&name);
        let foreground_partial=name.strip_suffix(".download").filter(|base|owned_cache_name(base));
        let completed=owned_cache_name(&name);
        let sidecar=name.strip_suffix(".download.meta").is_some_and(owned_cache_name)||name.strip_suffix(".meta").is_some_and(owned_cache_name);
        let Ok(meta)=safe_meta(&entry.path())else{result.complete=false;continue;};
        if !meta.is_file(){continue;}
        let size=meta.len();
        if sidecar{
            result.usage.metadata_bytes=result.usage.metadata_bytes.saturating_add(size);
            if let Some((kind,rev))=recovery_revision(cache,&name,&meta,&protected,std::time::SystemTime::now()){
                result.usage.reclaimable_bytes=result.usage.reclaimable_bytes.saturating_add(size);
                result.entries.push(CacheCandidate{file_name:name,bytes:size,revision:rev,interrupted_prefetch:false,recovery_kind:Some(kind)});
            }continue;
        }
        if !completed&&interrupted.is_none()&&foreground_partial.is_none(){
            result.usage.unknown_files+=1;result.usage.unknown_bytes=result.usage.unknown_bytes.saturating_add(size);continue;
        }
        result.usage.known_files+=1;
        if completed{
            result.usage.completed_bytes=result.usage.completed_bytes.saturating_add(size);
            if protected.contains(&name.to_lowercase()){result.usage.referenced_bytes=result.usage.referenced_bytes.saturating_add(size);}
        }else if foreground_partial.is_some(){result.usage.resumable_bytes=result.usage.resumable_bytes.saturating_add(size);}
        else{result.usage.interrupted_bytes=result.usage.interrupted_bytes.saturating_add(size);}
        if interrupted.is_none(){if let Some((kind,rev))=recovery_revision(cache,&name,&meta,&protected,std::time::SystemTime::now()){
            result.usage.reclaimable_bytes=result.usage.reclaimable_bytes.saturating_add(size);
            result.entries.push(CacheCandidate{file_name:name,bytes:size,revision:rev,interrupted_prefetch:false,recovery_kind:Some(kind)});continue;
        }}
        let blocked=protected.contains(&name.to_lowercase())||if let Some(base)=interrupted{
            protected.contains(&base.to_lowercase())||!stale_prefetch(&meta,std::time::SystemTime::now())
        }else{foreground_partial.is_some()};
        if blocked{result.protected_bytes=result.protected_bytes.saturating_add(meta.len());continue;}
        let rev=if interrupted.is_some(){revision(&meta)}else{completed_revision(cache,&name,&meta)};
        let Some(rev)=rev else{result.protected_bytes=result.protected_bytes.saturating_add(meta.len());continue;};
        let interrupted_prefetch=interrupted.is_some();
        result.usage.reclaimable_bytes=result.usage.reclaimable_bytes.saturating_add(size);
        result.entries.push(CacheCandidate{file_name:name,bytes:size,revision:rev,interrupted_prefetch,recovery_kind:None});
    }
    result.entries.sort_by(|a,b|b.bytes.cmp(&a.bytes).then(a.file_name.cmp(&b.file_name)));
    Ok(result)
}
#[tauri::command]
pub async fn cache_cleanup_preview(app:tauri::AppHandle)->Result<CachePreview,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<crate::DownloadsState>();let _guard=state.transfer.try_lock().map_err(|_|"A download or cache operation is active.")?;
        let cache=app.path().app_cache_dir().map_err(|_|"Cache unavailable.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
        cache_preview(&cache,&settings(&dir)?)
    }).await.map_err(|_|"Cache worker failed.".to_owned())?
}
#[tauri::command]
pub async fn cache_cleanup_selected(app:tauri::AppHandle,entries:Vec<CacheCandidate>)->Result<CleanupResult,String>{
    if entries.is_empty()||entries.len()>MAX_CLEANUP_SELECTION{return Err("Select 1–256 cache entries per cleanup.".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let state=app.state::<crate::DownloadsState>();let _guard=state.transfer.try_lock().map_err(|_|"A download or cache operation is active.")?;
        let cache=app.path().app_cache_dir().map_err(|_|"Cache unavailable.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
        let preview=cache_preview(&cache,&settings(&dir)?)?;
        if !preview.complete{return Err("Cache inventory incomplete; nothing deleted.".into());}
        let current:BTreeMap<_,_>=preview.entries.into_iter().map(|e|(e.file_name.clone(),e)).collect();
        let mut seen=HashSet::new();
        for e in &entries{
            if !seen.insert(e.file_name.to_ascii_lowercase())||!current.get(&e.file_name).is_some_and(|v|v.bytes==e.bytes&&v.revision==e.revision&&v.interrupted_prefetch==e.interrupted_prefetch&&v.recovery_kind==e.recovery_kind){return Err("Cache changed or selection is protected; nothing deleted.".into());}
        }
        let mut result=CleanupResult{removed:0,freed_bytes:0,failed:0};
        let deadline=Instant::now()+TIMEOUT;
        let count=entries.len();
        for (index,e) in entries.into_iter().enumerate(){
            if Instant::now()>=deadline{result.failed+=count-index;break;}
            // The GUI owns the cross-process catalog lease. Serialize the
            // final protection check and deletion with its settings writes.
            let Ok(_transaction)=crate::SETTINGS_TRANSACTION.try_lock()else{result.failed+=count-index;break;};
            let path=cache.join(&e.file_name);
            let current_rows=match settings(&dir){Ok(rows)=>rows,Err(_)=>{result.failed+=count-index;break;}};
            if Instant::now()>=deadline{result.failed+=count-index;break;}
            let protected=current_rows.iter().filter_map(|row|row["downloadPath"].as_str()).filter_map(|p|Path::new(p).file_name()?.to_str()).any(|name|name.eq_ignore_ascii_case(&e.file_name)||prefetch_partial_name(&e.file_name).is_some_and(|base|name.eq_ignore_ascii_case(base)));
            let sidecar_revision=if e.interrupted_prefetch||e.recovery_kind.is_some(){None}else{completed_sidecar_revision(&cache,&e.file_name,e.bytes)};
            let valid=safe_meta(&path).is_ok_and(|m|m.is_file()&&m.len()==e.bytes&&if let Some(kind)=e.recovery_kind{
                recovery_revision(&cache,&e.file_name,&m,&protected_names(&current_rows),std::time::SystemTime::now()).is_some_and(|(current,rev)|current==kind&&rev==e.revision)
            }else if e.interrupted_prefetch{
                revision(&m).as_deref()==Some(e.revision.as_str())&&prefetch_partial_name(&e.file_name).is_some()&&stale_prefetch(&m,std::time::SystemTime::now())
            }else{sidecar_revision.is_some()&&completed_revision(&cache,&e.file_name,&m).as_deref()==Some(e.revision.as_str())});
            if !protected&&valid&&safe_dir(&cache).is_ok()&&Instant::now()<deadline&&fs::remove_file(path).is_ok(){
                result.removed+=1;result.freed_bytes=result.freed_bytes.saturating_add(e.bytes);
                if !e.interrupted_prefetch&&e.recovery_kind.is_none(){
                    let sidecar=cache.join(format!("{}.meta",e.file_name));
                    if sidecar_revision.is_some()&&completed_sidecar_revision(&cache,&e.file_name,e.bytes)==sidecar_revision{let _=fs::remove_file(sidecar);}
                }
            }else{result.failed+=1;}
        }
        Ok(result)
    }).await.map_err(|_|"Cache worker failed.".to_owned())?
}
#[cfg(test)]
fn test_cache_parent()->PathBuf{
    // macOS exposes the real temporary directory through /var -> /private/var.
    // Fixtures must use canonical ancestors; production continues rejecting links.
    #[cfg(target_os="macos")]
    {return fs::canonicalize(std::env::temp_dir()).expect("canonical temporary directory");}
    #[cfg(not(target_os="macos"))]
    {std::env::temp_dir()}
}
#[cfg(test)]mod tests{use super::*;
#[test]fn paths_and_cache_names_are_narrow(){for p in ["../a","C:/a","a/../b","CON.txt","a\\NUL","a/.updainium-portable.json","a/b."]{assert!(relative(p).is_err(),"{p}");}assert!(relative("bin/app.exe").is_ok());assert!(owned_cache_name(&format!("asset-{}-app.exe","a".repeat(64))));assert!(!owned_cache_name("app.exe"));assert!(!owned_cache_name(&format!("asset-{}-app.meta","a".repeat(64))));for tail in ["app.exe:stream","app.exe.","app exe","..app.exe","é.exe"]{assert!(!owned_cache_name(&format!("asset-{}-{tail}","a".repeat(64))));}}
#[test]fn interrupted_prefetch_is_distinct_from_resumable_foreground_data(){
    let base=format!("asset-{}-app.zip","a".repeat(64));
    let hidden=format!(".{base}.download");
    assert_eq!(prefetch_partial_name(&hidden),Some(base.as_str()));
    assert_eq!(prefetch_partial_name(&format!("{base}.download")),None);
    for name in [".unknown.download",".asset-bad-app.zip.download",".asset-aaaa-x.meta.download"]{assert_eq!(prefetch_partial_name(name),None);}
    let dir=std::env::temp_dir().join(format!("updainium-storage-prefetch-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join(&hidden),b"partial").unwrap();
    let meta=fs::metadata(dir.join(&hidden)).unwrap();
    let modified=meta.modified().unwrap();
    assert!(!stale_prefetch(&meta,modified+Duration::from_secs(23*60*60)));
    assert!(stale_prefetch(&meta,modified+Duration::from_secs(24*60*60)));
    fs::remove_dir_all(dir).unwrap();
}
#[test]fn cache_preview_protects_unbound_partial_and_changed_metadata(){
    let dir=test_cache_parent().join(format!("updainium-cache-review-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let name=format!("asset-{}-app.zip","a".repeat(64));
    let path=dir.join(&name);let sidecar=dir.join(format!("{name}.meta"));
    fs::write(&path,b"payload").unwrap();
    assert!(cache_preview(&dir,&[]).unwrap().entries.is_empty());
    let metadata=|id:&str,received:u64|serde_json::json!({"etag":null,"lastModified":null,"received":received,"sourceId":id}).to_string();
    fs::write(&sidecar,metadata("app",6)).unwrap();
    assert!(cache_preview(&dir,&[]).unwrap().entries.is_empty());
    fs::write(&sidecar,metadata("app",7)).unwrap();
    let first=cache_preview(&dir,&[]).unwrap().entries.pop().unwrap();
    fs::write(&sidecar,metadata("other",7)).unwrap();
    let second=cache_preview(&dir,&[]).unwrap().entries.pop().unwrap();
    assert_ne!(first.revision,second.revision);
    let partial=dir.join(format!("{name}.download"));fs::write(&partial,b"resume").unwrap();
    assert!(cache_preview(&dir,&[]).unwrap().entries.is_empty());
    fs::remove_file(partial).unwrap();
    let protected=serde_json::json!({"downloadPath":path.to_str().unwrap()});
    assert!(cache_preview(&dir,&[protected]).unwrap().entries.is_empty());
    fs::remove_dir_all(dir).unwrap();
}
#[test]fn inspection_detects_replaced_or_changed_file_evidence(){
    let dir=test_cache_parent().join(format!("updainium-storage-revision-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let path=dir.join("package");fs::write(&path,b"old").unwrap();
    let before=fs::metadata(&path).unwrap();
    assert!(unchanged_file(&path,&before));
    fs::write(&path,b"different size").unwrap();
    assert!(!unchanged_file(&path,&before));
    fs::remove_file(&path).unwrap();
    assert!(!unchanged_file(&path,&before));
    fs::remove_dir_all(dir).unwrap();
}
#[test]fn cancellation_is_checked_before_traversal(){let flag=AtomicBool::new(true);let mut b=Budget{deadline:Instant::now()+TIMEOUT,cancel:&flag,entries:0,hashed:0};assert!(b.entry().is_err());assert!(!measure(Path::new("not-used"),&mut b).complete);}
}

#[cfg(test)]
#[test]
fn cache_usage_separates_referenced_partial_and_unknown_bytes(){
    let dir=test_cache_parent().join(format!("updainium-cache-usage-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let a=format!("asset-{}-a.zip","a".repeat(64));let b=format!("asset-{}-b.zip","b".repeat(64));
    let p=format!("asset-{}-c.zip.download","c".repeat(64));
    let h=format!(".asset-{}-d.zip.download","d".repeat(64));
    for (name,data) in [(&a,"aaaa"),(&b,"bbbbbb"),(&p,"123"),(&h,"12")]{fs::write(dir.join(name),data).unwrap();}
    fs::write(dir.join("unknown"),b"12345").unwrap();
    let metadata=|id:&str,received:u64|serde_json::json!({"etag":null,"lastModified":null,"received":received,"sourceId":id}).to_string();
    fs::write(dir.join(format!("{a}.meta")),metadata("one",4)).unwrap();
    fs::write(dir.join(format!("{b}.meta")),metadata("two",6)).unwrap();
    let rows=[serde_json::json!({"downloadPath":dir.join(&a).to_str().unwrap()})];
    let result=cache_preview(&dir,&rows).unwrap();
    assert!(result.complete);assert_eq!(result.entries.len(),1);assert_eq!(result.entries[0].file_name,b);
    assert_eq!(result.usage.completed_bytes,10);assert_eq!(result.usage.referenced_bytes,4);
    assert_eq!(result.usage.resumable_bytes,3);assert_eq!(result.usage.interrupted_bytes,2);
    assert_eq!(result.usage.reclaimable_bytes,6);assert_eq!(result.usage.unknown_bytes,5);
    assert_eq!(result.protected_bytes,9);assert!(result.usage.metadata_bytes>0);
    assert!(completed_sidecar_revision_for_source(&dir,&b,6,Some("one")).is_none());
    assert!(completed_sidecar_revision_for_source(&dir,&b,6,Some("two")).is_some());
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(test)]
#[test]
fn old_partial_and_orphan_reclaim_requires_exact_unreferenced_evidence(){
    let dir=test_cache_parent().join(format!("updainium-orphan-review-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    fs::create_dir(&dir).unwrap();
    let base=format!("asset-{}-app.zip","a".repeat(64));let name=format!("{base}.download");
    let path=dir.join(&name);fs::write(&path,b"partial").unwrap();
    let meta=fs::metadata(&path).unwrap();let future=meta.modified().unwrap()+Duration::from_secs(25*60*60);
    assert!(recovery_revision(&dir,&name,&meta,&HashSet::new(),meta.modified().unwrap()).is_none());
    let first=recovery_revision(&dir,&name,&meta,&HashSet::new(),future).unwrap();
    assert_eq!(first.0,RecoveryKind::ForegroundPartial);
    let mut protected=HashSet::new();protected.insert(base.clone());
    assert!(recovery_revision(&dir,&name,&meta,&protected,future).is_none());
    fs::write(dir.join(format!("{base}.download.meta")),b"changed").unwrap();
    assert_ne!(first.1,recovery_revision(&dir,&name,&meta,&HashSet::new(),future).unwrap().1);
    fs::remove_file(path).unwrap();fs::write(dir.join(&base),b"orphan").unwrap();
    let m=fs::metadata(dir.join(&base)).unwrap();
    assert_eq!(recovery_revision(&dir,&base,&m,&HashSet::new(),future).unwrap().0,RecoveryKind::OrphanPayload);
    fs::remove_dir_all(dir).unwrap();
}
