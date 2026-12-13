//! Explicitly trusted, manual-only, read-only extension protocol.
//! A native extension runs as the current OS user. This is not a security sandbox.
use super::{query::{ManagerQuery,Package,QueryResult},process};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{fs,io::{Read,Write},path::{Path,PathBuf},process::Command,sync::{Mutex,atomic::{AtomicBool,AtomicU64,Ordering}},time::{Duration,Instant}};
use tauri::Manager;
use tauri_plugin_dialog::{DialogExt,MessageDialogButtons};

const MAX_MANIFEST:u64=16*1024;
const MAX_BINARY:u64=128*1024*1024;
const MAX_ADAPTERS:usize=16;
const MAX_ROWS:usize=10_000;
const UPDATE_LIMIT:usize=25;
static LEASE:Mutex<()>=Mutex::new(());
static NEXT:AtomicU64=AtomicU64::new(0);
fn query_registry()->&'static crate::request_registry::SingleRequestRegistry{
    static REGISTRY:std::sync::OnceLock<crate::request_registry::SingleRequestRegistry>=std::sync::OnceLock::new();
    REGISTRY.get_or_init(Default::default)
}

#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Manifest{
    contract_version:u32,id:String,name:String,platform:String,executable:PathBuf,
    inventory:bool,search:bool,update_check:bool,
}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Registration{manifest:Manifest,fingerprint:String,#[serde(default)]enabled:bool}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Review{manifest_path:PathBuf,registration:Registration}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Entry{id:String,registration:Option<Registration>,invalid:bool}
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq,Hash)]
#[serde(deny_unknown_fields)]
struct Identity{manager:String,source:String,scope:String,id:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct Item{identity:Identity,version:String}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Items{contract_version:u32,items:Vec<Item>}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct VersionReply{contract_version:u32,version:String}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct UpdateReply{contract_version:u32,identity:Identity,installed_version:String,state:String,candidate_version:Option<String>}

pub fn valid_id(id:&str)->bool{
    id.strip_prefix("ext-").is_some_and(|s|!s.is_empty()&&s.len()<=48&&s.as_bytes()[0].is_ascii_lowercase()&&s.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'))
}
fn valid_fingerprint(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
pub(super) fn valid_exact_fields(source:&str,scope:&str,id:&str)->bool{[source,scope,id].iter().all(|v|valid_label(v))}
fn valid_label(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@:-".contains(&b))&&
        crate::external_store::public_version(value,true,false)
}
fn valid_item(row:&Item,id:&str)->bool{
    row.identity.manager==id&&[&row.identity.source,&row.identity.scope,&row.identity.id].iter().all(|v|valid_label(v))&&
        crate::external_store::public_version(&row.version,true,false)
}
fn validate(m:&Manifest)->Result<(),String>{
    if m.contract_version!=super::CONTRACT_VERSION||!valid_id(&m.id)||m.platform!=std::env::consts::OS||
        m.name.trim()!=m.name||m.name.is_empty()||m.name.len()>100||m.name.chars().any(char::is_control)||
        !(m.inventory||m.search)||m.update_check&&!m.inventory||!m.executable.is_absolute(){
        return Err("Invalid or incompatible external adapter manifest.".into());
    }
    Ok(())
}
fn bounded(path:&Path,limit:u64)->Result<Vec<u8>,String>{
    let file=crate::open_regular_file(path).map_err(|_|"Cannot open external adapter file.")?;
    if file.metadata().map_err(|_|"Cannot inspect adapter file.")?.len()>limit{return Err("External adapter file is too large.".into());}
    let mut bytes=Vec::new();file.take(limit+1).read_to_end(&mut bytes).map_err(|_|"Cannot read external adapter file.")?;
    if bytes.len() as u64>limit{return Err("External adapter file is too large.".into());}
    Ok(bytes)
}
fn native_binary(bytes:&[u8])->bool{
    if cfg!(windows){bytes.starts_with(b"MZ")}
    else if cfg!(target_os="macos"){matches!(bytes.get(..4),Some([0xfe,0xed,0xfa,0xce]|[0xce,0xfa,0xed,0xfe]|[0xfe,0xed,0xfa,0xcf]|[0xcf,0xfa,0xed,0xfe]|[0xca,0xfe,0xba,0xbe]|[0xbe,0xba,0xfe,0xca]|[0xca,0xfe,0xba,0xbf]|[0xbf,0xba,0xfe,0xca]))}
    else{bytes.starts_with(b"\x7fELF")}
}
fn review_budget(deadline:Instant,cancel:&AtomicBool)->Result<(),String>{
    if cancel.load(Ordering::Acquire)||Instant::now()>=deadline{return Err("External adapter query cancelled or timed out.".into());}
    Ok(())
}
#[cfg(unix)]
fn trusted_unix_owner_mode(owner:u32,mode:u32,user:u32)->bool{
    (owner==user||owner==0)&&mode&0o022==0
}
#[cfg(unix)]
fn trusted_unix_ancestors(path:&Path)->Result<(),String>{
    use std::os::unix::fs::MetadataExt;
    let user=unsafe{libc::geteuid()};
    let parent=path.parent().ok_or("Adapter directory unavailable.")?;
    for ancestor in parent.ancestors(){
        let meta=fs::symlink_metadata(ancestor).map_err(|_|"Cannot inspect adapter directory.")?;
        if !meta.is_dir()||meta.file_type().is_symlink()||!trusted_unix_owner_mode(meta.uid(),meta.mode(),user){
            return Err("Adapter executable must be in a directory chain owned by you or root without group/other write permission.".into());
        }
    }
    Ok(())
}
#[cfg(unix)]
fn same_unix_binary(a:&fs::Metadata,b:&fs::Metadata)->bool{
    use std::os::unix::fs::MetadataExt;
    b.is_file()&&a.dev()==b.dev()&&a.ino()==b.ino()&&a.len()==b.len()&&a.mode()==b.mode()&&a.uid()==b.uid()&&a.nlink()==b.nlink()&&
        a.mtime()==b.mtime()&&a.mtime_nsec()==b.mtime_nsec()&&a.ctime()==b.ctime()&&a.ctime_nsec()==b.ctime_nsec()
}
fn reviewed_binary(m:&Manifest)->Result<(String,fs::File),String>{
    reviewed_binary_until(m,Instant::now()+Duration::from_secs(30),&AtomicBool::new(false))
}
fn reviewed_binary_until(m:&Manifest,deadline:Instant,cancel:&AtomicBool)->Result<(String,fs::File),String>{
    review_budget(deadline,cancel)?;
    validate(m)?;
    if fs::canonicalize(&m.executable).map_err(|_|"Cannot resolve approved adapter path.")?!=m.executable{return Err("Adapter executable path changed.".into());}
    #[cfg(unix)]trusted_unix_ancestors(&m.executable)?;
    #[cfg(windows)]if m.executable.extension().and_then(|v|v.to_str()).is_none_or(|v|!v.eq_ignore_ascii_case("exe")){return Err("Only native .exe adapters are supported on Windows.".into());}
    let mut file=crate::open_regular_file(&m.executable).map_err(|_|"Cannot open approved adapter binary.")?;
    let metadata=file.metadata().map_err(|_|"Cannot inspect adapter binary.")?;
    if metadata.len()>MAX_BINARY{return Err("Adapter binary exceeds the size limit.".into());}
    #[cfg(unix)]{
        use std::os::unix::fs::{MetadataExt,PermissionsExt};
        let mode=metadata.permissions().mode();
        if mode&0o111==0||mode&0o6022!=0||metadata.nlink()!=1||!trusted_unix_owner_mode(metadata.uid(),mode,unsafe{libc::geteuid()}){return Err("Adapter must be a user- or root-owned single-link executable without set-ID or group/other write permissions.".into());}
    }
    let mut header=[0u8;4];file.read_exact(&mut header).map_err(|_|"Invalid adapter binary header.")?;
    if !native_binary(&header){return Err("Only explicitly approved native binaries are supported, not scripts.".into());}
    let mut hash=Sha256::new();hash.update(serde_json::to_vec(m).map_err(|_|"Cannot encode adapter manifest.")?);hash.update([0]);hash.update(header);
    let mut total=4u64;let mut buf=[0u8;64*1024];
    loop{review_budget(deadline,cancel)?;let n=file.read(&mut buf).map_err(|_|"Cannot read approved adapter binary.")?;if n==0{break;}total+=n as u64;if total>MAX_BINARY{return Err("Adapter binary exceeds the size limit.".into());}hash.update(&buf[..n]);}
    if total!=metadata.len(){return Err("Adapter binary changed during review.".into());}
    #[cfg(unix)]{
        let after=file.metadata().map_err(|_|"Cannot inspect reviewed adapter binary.")?;
        let current=fs::symlink_metadata(&m.executable).map_err(|_|"Adapter executable path changed.")?;
        if !same_unix_binary(&metadata,&after)||!same_unix_binary(&after,&current){return Err("Adapter binary changed during review.".into());}
        trusted_unix_ancestors(&m.executable)?;
    }
    review_budget(deadline,cancel)?;
    Ok((format!("{:x}",hash.finalize()),file))
}
fn preview(path:&Path)->Result<Registration,String>{
    let mut manifest:Manifest=serde_json::from_slice(&bounded(path,MAX_MANIFEST)?).map_err(|_|"Invalid external adapter manifest JSON.")?;
    validate(&manifest)?;
    // Reject links at the supplied path; the approved path is the canonical file.
    crate::check_regular_file(&manifest.executable)?;
    manifest.executable=fs::canonicalize(&manifest.executable).map_err(|_|"Cannot locate adapter executable.")?;
    let (fingerprint,_)=reviewed_binary(&manifest)?;
    Ok(Registration{manifest,fingerprint,enabled:false})
}
fn registry(dir:&Path)->PathBuf{dir.join("package-adapter-trust")}
fn registry_exists(dir:&Path)->Result<bool,String>{
    match fs::symlink_metadata(registry(dir)){
        Ok(meta) if meta.file_type().is_dir()&&!meta.file_type().is_symlink()=>{
            #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err("Linked adapter trust directory is not supported.".into());}}
            #[cfg(unix)]{use std::os::unix::fs::MetadataExt;if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0{return Err("Adapter trust directory must be owned by the current user and not writable by other users.".into());}}
            Ok(true)
        },
        Ok(_)=>Err("Invalid local adapter trust directory.".into()),
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(_)=>Err("Cannot inspect local adapter trust directory.".into())
    }
}
fn record_path(dir:&Path,id:&str)->Result<PathBuf,String>{
    if !valid_id(id){return Err("Invalid external adapter ID.".into());}
    Ok(registry(dir).join(format!("{id}.json")))
}
fn registered_ids(dir:&Path)->Result<Vec<String>,String>{
    if !registry_exists(dir)?{return Ok(vec![]);}
    let mut ids=Vec::new();
    for (index,entry) in fs::read_dir(registry(dir)).map_err(|_|"Cannot list external adapter trust.")?.enumerate(){
        if index>=256{return Err("Too many files in the adapter trust directory.".into());}
        let entry=entry.map_err(|_|"Cannot list external adapter trust.")?;
        let name=entry.file_name();
        let Some(id)=name.to_str().and_then(|n|n.strip_suffix(".json")).filter(|id|valid_id(id))else{continue;};
        ids.push(id.to_owned());if ids.len()>MAX_ADAPTERS{return Err("Too many approved external adapters.".into());}
    }
    ids.sort();Ok(ids)
}
fn load(dir:&Path,id:&str)->Result<Registration,String>{
    if !registry_exists(dir)?{return Err("External adapter has not been approved on this device.".into());}
    let row:Registration=serde_json::from_slice(&bounded(&record_path(dir,id)?,MAX_MANIFEST)?).map_err(|_|"Invalid external adapter trust record.")?;
    validate(&row.manifest)?;
    if row.manifest.id!=id||!valid_fingerprint(&row.fingerprint){return Err("Invalid external adapter trust record.".into());}
    Ok(row)
}
fn sync_registry(dir:&Path)->Result<(),String>{
    #[cfg(unix)]{fs::File::open(registry(dir)).and_then(|f|f.sync_all()).map_err(|_|"Adapter trust directory durability could not be confirmed.")?;}
    #[cfg(not(unix))]{let _=dir;}
    Ok(())
}
fn write_record(dir:&Path,row:&Registration,replace:bool)->Result<(),String>{
    let path=record_path(dir,&row.manifest.id)?;
    let temp=registry(dir).join(format!(".approval-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let data=serde_json::to_vec(row).map_err(|_|"Cannot encode adapter trust.")?;
    if data.len() as u64>MAX_MANIFEST{return Err("Adapter trust record is too large.".into());}
    let mut options=fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temp).map_err(|_|"Cannot stage adapter approval.")?;
    let result=(||->Result<(),String>{
        file.write_all(&data).and_then(|_|file.sync_all()).map_err(|_|"Cannot flush adapter approval.")?;drop(file);
        if replace{crate::check_regular_file(&path)?;crate::external_store::replace_file(&temp,&path).map_err(|_|"Cannot replace adapter approval.")?;}
        else{fs::hard_link(&temp,&path).map_err(|_|"Adapter ID is already registered or approval could not be saved.")?;fs::remove_file(&temp).map_err(|_|"Cannot finish adapter approval.")?;}
        sync_registry(dir)
    })();
    if result.is_err(){let _=fs::remove_file(temp);}result
}
fn register(dir:&Path,row:&Registration)->Result<(),String>{
    if registered_ids(dir)?.len()>=MAX_ADAPTERS{return Err("External adapter approval limit reached.".into());}
    if !registry_exists(dir)?{
        fs::create_dir_all(dir).map_err(|_|"Cannot locate application configuration.")?;
        let builder=fs::DirBuilder::new();
        #[cfg(unix)] let builder={use std::os::unix::fs::DirBuilderExt;let mut builder=builder;builder.mode(0o700);builder};
        builder.create(registry(dir)).map_err(|_|"Cannot create external adapter trust directory.")?;
    }
    let (fingerprint,_)=reviewed_binary(&row.manifest)?;
    if fingerprint!=row.fingerprint||row.enabled{return Err("Adapter changed after approval. Review again.".into());}
    write_record(dir,row,false)
}
fn entries(dir:&Path)->Result<Vec<Entry>,String>{
    Ok(registered_ids(dir)?.into_iter().map(|id|{let registration=load(dir,&id).ok();Entry{id,invalid:registration.is_none(),registration}}).collect())
}
pub fn public_discovery(dir:&Path)->Result<Vec<serde_json::Value>,String>{
    Ok(entries(dir)?.into_iter().map(|row|{
        let id=row.id;
        let (enabled,found,queries)=if let Some(r)=row.registration{
            let mut capabilities=vec!["version"];if r.manifest.inventory{capabilities.push("installed");}if r.manifest.search{capabilities.push("search");}if r.manifest.update_check{capabilities.push("updates");}
            (r.enabled,r.manifest.executable.is_file(),capabilities)
        }else{(false,false,vec![])};
        serde_json::json!({"id":id,"platform":std::env::consts::OS,"platformSupported":true,"executableFound":found,"enabled":enabled,"capabilities":queries,"operations":{},"external":true})
    }).collect())
}
fn approved(dir:&Path,id:&str,deadline:Instant,cancel:&AtomicBool)->Result<(Registration,fs::File),String>{
    review_budget(deadline,cancel)?;
    let row=load(dir,id)?;
    if !row.enabled{return Err("Enable the approved external adapter on this device first.".into());}
    let (fingerprint,file)=reviewed_binary_until(&row.manifest,deadline,cancel)?;
    if fingerprint!=row.fingerprint{return Err("Approved adapter binary changed. Disable, remove and review it again.".into());}
    Ok((row,file))
}
fn same_approval(dir:&Path,row:&Registration,deadline:Instant,cancel:&AtomicBool)->Result<(),String>{
    review_budget(deadline,cancel)?;
    let current=load(dir,&row.manifest.id)?;
    if !current.enabled||current.manifest!=row.manifest||current.fingerprint!=row.fingerprint{return Err("Adapter approval changed during query.".into());}
    let (fingerprint,_)=reviewed_binary_until(&row.manifest,deadline,cancel)?;
    if fingerprint!=row.fingerprint{return Err("Adapter binary changed during query.".into());}
    Ok(())
}
fn execute(dir:&Path,row:&Registration,action:&str,fields:&[&str],deadline:Instant,cancel:&AtomicBool)->Result<String,String>{
    if cancel.load(Ordering::Acquire)||Instant::now()>=deadline{return Err("External adapter query cancelled or timed out.".into());}
    let (fingerprint,_binary)=reviewed_binary_until(&row.manifest,deadline,cancel)?;
    if fingerprint!=row.fingerprint{return Err("Adapter binary changed before query.".into());}
    let mut command=Command::new(&row.manifest.executable);
    command.args(["--updainium-contract","1",action]).args(fields).env_clear();
    // Never pass inherited API tokens, auth headers, or custom app secrets.
    for key in ["SystemRoot","WINDIR","TEMP","TMP","TMPDIR","HOME","USERPROFILE","LOCALAPPDATA","APPDATA","XDG_CONFIG_HOME","XDG_DATA_HOME","PATH"]{
        if let Some(value)=std::env::var_os(key){command.env(key,value);}
    }
    command.env("LC_ALL","C").env("LANG","C").current_dir(row.manifest.executable.parent().ok_or("Adapter directory unavailable.")?);
    #[cfg(windows)]{use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let (status,stdout,stderr)=process::capture_prepared(command,deadline,Some(cancel))?;
    if !status.success()||stderr.len()?!=0{return Err("External adapter query failed; inspect the adapter outside Updainium.".into());}
    same_approval(dir,row,deadline,cancel)?;
    stdout.read()
}
fn parse_items(text:&str,id:&str,limit:usize)->Result<Vec<Item>,String>{
    let reply:Items=serde_json::from_str(text).map_err(|_|"Invalid external adapter items response.")?;
    if reply.contract_version!=super::CONTRACT_VERSION||reply.items.len()>limit{return Err("External adapter protocol or result limit mismatch.".into());}
    let mut seen=std::collections::HashSet::new();
    for row in &reply.items{if !valid_item(row,id)||!seen.insert(row.identity.clone()){return Err("External adapter returned an invalid or ambiguous identity.".into());}}
    Ok(reply.items)
}
fn package(row:Item)->Package{
    Package{id:row.identity.id,version:Some(row.version),source:Some(row.identity.source),scope:Some(row.identity.scope),variant:None,channel:None,repository:None,revision:None}
}
fn candidate(text:&str,installed:&Item)->Result<(Option<String>,bool),String>{
    let reply:UpdateReply=serde_json::from_str(text).map_err(|_|"Invalid external update response.")?;
    if reply.contract_version!=super::CONTRACT_VERSION||reply.identity!=installed.identity||reply.installed_version!=installed.version{return Err("External adapter did not confirm the installed identity and version.".into());}
    match (reply.state.as_str(),reply.candidate_version){
        ("available",Some(v)) if v!=installed.version&&crate::external_store::public_version(&v,true,false)=>Ok((Some(v),false)),
        ("current",None)=>Ok((None,false)),
        ("unknown",None)=>Ok((None,true)),
        _=>Err("Invalid external update evidence.".into())
    }
}

/// Exact, manual-only update observation, using the same approval lease and protocol.
pub(super) fn check_exact(dir:&Path,manager:&str,source:&str,scope:&str,id:&str)->Result<(super::NativePackageObservation,super::NativePackageObservation,bool),String>{
    if !valid_id(manager)||!valid_exact_fields(source,scope,id){return Err("Invalid external package identity.".into());}
    let _lease=LEASE.try_lock().map_err(|_|"An external adapter operation is active.")?;
    let cancel=AtomicBool::new(false);
    let deadline=Instant::now()+Duration::from_secs(30);
    let (row,_binary)=approved(dir,manager,deadline,&cancel)?;
    if !row.manifest.update_check{return Err("External adapter does not support update queries.".into());}
    let items=parse_items(&execute(dir,&row,"inventory",&[],deadline,&cancel)?,manager,MAX_ROWS)?;
    let identity=Identity{manager:manager.into(),source:source.into(),scope:scope.into(),id:id.into()};
    let result=if let Some(installed)=items.into_iter().find(|item|item.identity==identity){
        let proof=execute(dir,&row,"check-update",&[source,scope,id],deadline,&cancel)?;
        let (version,unknown)=candidate(&proof,&installed)?;
        (super::NativePackageObservation{version:Some(installed.version),revision:None},super::NativePackageObservation{version,revision:None},unknown)
    }else{
        (super::NativePackageObservation::default(),super::NativePackageObservation::default(),false)
    };
    same_approval(dir,&row,deadline,&cancel)?;
    Ok(result)
}
/// CLI entry point uses the same manual-only protocol; GUI calls carry a cancellation token.
pub fn query_manual(dir:&Path,id:&str,request:ManagerQuery)->Result<QueryResult,String>{
    query_manual_with_cancel(dir,id,request,&AtomicBool::new(false))
}
fn finish_update_enumeration<T>(deadline:Instant,cancel:&AtomicBool,result:T,validate:impl FnOnce()->Result<(),String>)->Result<T,String>{
    review_budget(deadline,cancel)?;
    validate()?;
    review_budget(deadline,cancel)?;
    Ok(result)
}
fn query_manual_with_cancel(dir:&Path,id:&str,request:ManagerQuery,cancel:&AtomicBool)->Result<QueryResult,String>{
    // Never invoked by scheduled library checks or mutation planners.
    let _lease=LEASE.try_lock().map_err(|_|"An external adapter operation is active.")?;
    if cancel.load(Ordering::Acquire){return Err("External adapter query cancelled.".into());}
    let deadline=Instant::now()+Duration::from_secs(30);
    let (row,_binary)=approved(dir,id,deadline,cancel)?;
    let mut result=QueryResult{manager:id.into(),version:None,packages:vec![],truncated:false};
    match request{
        ManagerQuery::Version=>{
            let value:VersionReply=serde_json::from_str(&execute(dir,&row,"version",&[],deadline,cancel)?).map_err(|_|"Invalid external adapter version response.")?;
            if value.contract_version!=super::CONTRACT_VERSION||!crate::external_store::public_version(&value.version,true,false){return Err("Invalid external adapter version.".into());}
            result.version=Some(value.version);
        },
        ManagerQuery::Installed if row.manifest.inventory=>result.packages=parse_items(&execute(dir,&row,"inventory",&[],deadline,cancel)?,id,MAX_ROWS)?.into_iter().map(package).collect(),
        ManagerQuery::Search{query} if row.manifest.search=>{
            if !super::query::valid_search(&query){return Err("Enter a bounded literal search term.".into());}
            result.packages=parse_items(&execute(dir,&row,"search",&[&query],deadline,cancel)?,id,500)?.into_iter().map(package).collect();
        },
        ManagerQuery::Updates if row.manifest.update_check=>{
            // Preserve time for final approval revalidation. A partial result
            // is never returned if approval cannot be established at handoff.
            let work_deadline=deadline-Duration::from_secs(5);
            let items=parse_items(&execute(dir,&row,"inventory",&[],work_deadline,cancel)?,id,MAX_ROWS)?;
            result.truncated=items.len()>UPDATE_LIMIT;
            for installed in items.into_iter().take(UPDATE_LIMIT){
                if cancel.load(Ordering::Acquire){return Err("External adapter query cancelled.".into());}
                if Instant::now()>=work_deadline{result.truncated=true;break;}
                let proof=execute(dir,&row,"check-update",&[&installed.identity.source,&installed.identity.scope,&installed.identity.id],work_deadline,cancel);
                let proof=match proof{Ok(v)=>v,Err(_) if Instant::now()>=work_deadline&&!cancel.load(Ordering::Acquire)=>{result.truncated=true;break;},Err(e)=>return Err(e)};
                let (version,partial)=candidate(&proof,&installed)?;result.truncated|=partial;
                if let Some(version)=version{result.packages.push(package(Item{version,..installed}));}
            }
        },
        _=>return Err("Unsupported external adapter query. No mutation or arbitrary command is permitted.".into())
    }
    finish_update_enumeration(deadline,cancel,result,||same_approval(dir,&row,deadline,cancel))
}
#[tauri::command]
pub async fn package_adapter_preview(app:tauri::AppHandle)->Result<Option<Review>,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let selected=app.dialog().file().add_filter("External adapter manifest",&["json"]).blocking_pick_file();
        let Some(selected)=selected else{return Ok(None);};
        let manifest_path=selected.into_path().map_err(|_|"Invalid manifest path.")?;
        let registration=preview(&manifest_path)?;
        Ok(Some(Review{manifest_path,registration}))
    }).await.map_err(|_|"External adapter review failed.".to_owned())?
}
#[tauri::command]
pub async fn package_adapter_register(app:tauri::AppHandle,manifest_path:String,fingerprint:String)->Result<bool,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _lease=LEASE.try_lock().map_err(|_|"An external adapter operation is active.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
        let row=preview(Path::new(&manifest_path))?;
        if row.fingerprint!=fingerprint{return Err("Adapter changed after review. Inspect it again.".into());}
        let message=format!("Approve this local native executable?\n\n{} ({})\n{}\nSHA-256: {}\n\nIt runs with your OS user permissions, outside a security sandbox. Only approve code you trust. Updainium will request read-only operations and never start it automatically.",row.manifest.name,row.manifest.id,row.manifest.executable.display(),row.fingerprint);
        if !app.dialog().message(message).title("Approve external package adapter").buttons(MessageDialogButtons::OkCancel).blocking_show(){return Ok(false);}
        let current=preview(Path::new(&manifest_path))?;
        if current.fingerprint!=row.fingerprint||current.manifest!=row.manifest{return Err("Adapter changed during approval.".into());}
        register(&dir,&current)?;Ok(true)
    }).await.map_err(|_|"External adapter approval failed.".to_owned())?
}
#[tauri::command]
pub async fn package_adapter_list(app:tauri::AppHandle)->Result<Vec<Entry>,String>{
    tauri::async_runtime::spawn_blocking(move||entries(&app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?)).await.map_err(|_|"External adapter listing failed.".to_owned())?
}
#[tauri::command]
pub async fn package_adapter_enable(app:tauri::AppHandle,id:String,enabled:bool)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _lease=LEASE.try_lock().map_err(|_|"An external adapter operation is active.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
        let mut row=load(&dir,&id)?;
        if enabled{let (fingerprint,_)=reviewed_binary(&row.manifest)?;if fingerprint!=row.fingerprint{return Err("Adapter binary changed; review again.".into());}}
        row.enabled=enabled;write_record(&dir,&row,true)
    }).await.map_err(|_|"External adapter preference failed.".to_owned())?
}
#[tauri::command]
pub async fn package_adapter_remove(app:tauri::AppHandle,id:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _lease=LEASE.try_lock().map_err(|_|"An external adapter operation is active.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
        if !registry_exists(&dir)?{return Err("External adapter trust directory is unavailable.".into());}
        if load(&dir,&id).is_ok_and(|r|r.enabled){return Err("Disable the adapter before removing approval.".into());}
        fs::remove_file(record_path(&dir,&id)?).map_err(|_|"Cannot remove external adapter approval.")?;sync_registry(&dir)
    }).await.map_err(|_|"External adapter removal failed.".to_owned())?
}
#[tauri::command]
pub async fn package_adapter_query(app:tauri::AppHandle,id:String,request:ManagerQuery,request_id:String)->Result<QueryResult,String>{
    let active=query_registry().start(request_id)?;
    let _cancel=crate::request_registry::CancelOnDrop(active.flag.clone());
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        query_manual_with_cancel(&app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?,&id,request,&active.flag)
    }).await.map_err(|_|"External adapter query failed.".to_owned())?
}
#[tauri::command]
pub fn package_adapter_cancel(request_id:String)->Result<bool,String>{
    query_registry().cancel(&request_id)
}
#[cfg(test)]
mod tests{
    use super::*;
    fn item()->Item{Item{identity:Identity{manager:"ext-example".into(),source:"local".into(),scope:"user".into(),id:"example".into()},version:"1".into()}}
    #[test]fn cancellation_is_bound_to_exact_query_identity(){
        let registry=crate::request_registry::SingleRequestRegistry::default();
        assert!(registry.cancel("early-request").unwrap());
        assert!(registry.start("early-request".into()).is_err());
        let old=registry.start("old-request".into()).unwrap();
        assert!(registry.start("new-request".into()).is_err());
        registry.cancel("wrong-request").unwrap();
        assert!(!old.flag.load(Ordering::Acquire));
        registry.cancel("old-request").unwrap();
        assert!(old.flag.load(Ordering::Acquire));
        drop(old);
        let new=registry.start("new-request".into()).unwrap();
        registry.cancel("old-request").unwrap();
        assert!(!new.flag.load(Ordering::Acquire));
        drop(crate::request_registry::CancelOnDrop(new.flag.clone()));
        assert!(new.flag.load(Ordering::Acquire));
        assert!(registry.start("next-request".into()).is_err());
        drop(new);
        assert!(registry.start("next-request".into()).is_ok());
    }
    #[test]fn extension_protocol_rejects_foreign_duplicates_secrets_and_unsafe_versions(){
        let row=item();
        let data=serde_json::json!({"contractVersion":1,"items":[row.clone()]});
        assert_eq!(parse_items(&data.to_string(),"ext-example",1).unwrap().len(),1);
        assert!(parse_items(&data.to_string(),"ext-other",1).is_err());
        assert!(parse_items(&data.to_string(),"ext-example",0).is_err());
        assert!(parse_items(&serde_json::json!({"contractVersion":1,"items":[row.clone(),row.clone()]}).to_string(),"ext-example",2).is_err());
        let mut bad=row.clone();bad.version="github_pat_secret".into();assert!(!valid_item(&bad,"ext-example"));
        bad=row;bad.identity.id="../other".into();assert!(!valid_item(&bad,"ext-example"));
        assert!(!native_binary(b"#!/bin/sh"));
        for id in ["ext-","ext-../x","winget","ext-A","ext--x"]{assert!(!valid_id(id));}
    }
    #[test]fn updates_require_exact_local_evidence_and_never_accept_unreviewed_candidate(){
        let row=item();
        let value=serde_json::json!({"contractVersion":1,"identity":row.identity,"installedVersion":"1","state":"available","candidateVersion":"2"});
        assert_eq!(candidate(&value.to_string(),&row).unwrap(),(Some("2".into()),false));
        for (key,bad) in [("installedVersion","0"),("candidateVersion","1"),("candidateVersion","--force"),("state","completed")]{let mut changed=value.clone();changed[key]=bad.into();assert!(candidate(&changed.to_string(),&row).is_err());}
        let mut changed=value;changed["state"]="unknown".into();changed["candidateVersion"]=serde_json::Value::Null;
        assert_eq!(candidate(&changed.to_string(),&row).unwrap(),(None,true));
    }
    #[test]fn accumulated_partial_evidence_requires_remaining_approval_budget(){
        let cancel=AtomicBool::new(false);
        let work_deadline=Instant::now();
        let final_deadline=work_deadline+Duration::from_secs(5);
        assert!(Instant::now()>=work_deadline);
        let partial=QueryResult{manager:"ext-example".into(),version:None,packages:vec![package(item())],truncated:true};
        let result=finish_update_enumeration(final_deadline,&cancel,partial,||Ok(())).unwrap();
        assert!(result.truncated);assert_eq!(result.packages.len(),1);
        assert!(finish_update_enumeration(final_deadline,&cancel,vec![1],||Err("approval changed".into())).is_err());
        assert!(finish_update_enumeration(work_deadline,&cancel,vec![1],||panic!("expired approval must not run")).is_err());
        cancel.store(true,Ordering::Release);
        assert!(finish_update_enumeration(final_deadline,&cancel,vec![1],||panic!("cancelled approval must not run")).is_err());
        cancel.store(false,Ordering::Release);
        assert!(finish_update_enumeration(final_deadline,&cancel,vec![1],||{cancel.store(true,Ordering::Release);Ok(())}).is_err());
    }
    #[test]fn cli_contract_and_review_budget(){
        let _:fn(&Path,&str,ManagerQuery)->Result<QueryResult,String>=query_manual;
        let cancel=AtomicBool::new(false);
        assert!(review_budget(Instant::now(),&cancel).is_err());
        assert!(review_budget(Instant::now()+Duration::from_secs(1),&cancel).is_ok());
        cancel.store(true,Ordering::Release);
        assert!(review_budget(Instant::now()+Duration::from_secs(1),&cancel).is_err());
    }
    #[cfg(unix)]
    #[test]fn untrusted_owner_or_writable_ancestor_cannot_authorize_binary(){
        assert!(trusted_unix_owner_mode(1000,0o755,1000));
        assert!(trusted_unix_owner_mode(0,0o755,1000));
        assert!(!trusted_unix_owner_mode(1001,0o755,1000));
        assert!(!trusted_unix_owner_mode(1000,0o775,1000));
        assert!(!trusted_unix_owner_mode(0,0o1777,1000));
    }
    #[test]fn disabled_missing_or_corrupt_registration_never_authorizes_process(){
        let dir=std::env::temp_dir().join(format!("updainium-adapter-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();assert!(approved(&dir,"ext-example",Instant::now()+Duration::from_secs(1),&AtomicBool::new(false)).is_err());assert!(record_path(&dir,"../x").is_err());
        fs::create_dir(registry(&dir)).unwrap();fs::write(record_path(&dir,"ext-example").unwrap(),b"{broken").unwrap();
        let rows=entries(&dir).unwrap();assert_eq!(rows.len(),1);assert!(rows[0].invalid);assert!(approved(&dir,"ext-example",Instant::now()+Duration::from_secs(1),&AtomicBool::new(false)).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
