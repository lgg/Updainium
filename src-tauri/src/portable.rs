use serde::{Deserialize, Serialize};
#[cfg(target_os="linux")]
pub(crate) mod appimage;
#[cfg(any(target_os="linux",target_os="macos"))]
mod relocate_unix;
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) mod unix_archive;

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableState {
    pub(crate) version: Option<String>,
    pub(crate) executable: Option<String>,
    rollback: bool,
    #[serde(default)]
    snapshots: Vec<RollbackSnapshot>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    is_self: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) running: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    process_ids: Vec<u32>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    cleanup_pending: Option<usize>,
}

#[derive(Serialize, Deserialize)]
struct RollbackSnapshot { id: String, version: String }

fn validate_retention_budget(value:Option<u16>)->Result<u16,String>{let v=value.unwrap_or(16);if !(1..=128).contains(&v){return Err("Retained package budget must be between 1 and 128 GiB.".into());}Ok(v)}
fn validate_retention(retention: Option<u8>) -> Result<u8, String> {
    let count = retention.unwrap_or(1);
    if !(1..=5).contains(&count) { return Err("Rollback retention must be between 1 and 5.".into()); }
    Ok(count)
}

use std::{collections::HashMap, sync::{Arc, Mutex, OnceLock, Weak}};

type DirectoryLock = Mutex<()>;

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct SelfPortableInfo {
    pub(crate) directory: String,
    pub(crate) source_url: String,
    version: String,
    executable: String,
    supports_self_update: bool,
}

#[cfg(any(windows, test))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PackageMarker {
    schema: u32,
    source_url: String,
}

#[cfg(any(windows, test))]
fn parse_package_marker(raw: &str) -> Result<String, String> {
    let marker: PackageMarker = serde_json::from_str(raw).map_err(|_| "Invalid portable package marker.")?;
    if marker.schema != 1 { return Err("Unsupported portable package marker.".into()); }
    let url = crate::external::repository_url(&marker.source_url)?;
    if url.host_str() != Some("github.com") || url.port().is_some() ||
        url.path_segments().map(|p| p.count()) != Some(2) {
        return Err("Invalid portable package repository.".into());
    }
    Ok(url.to_string())
}

#[cfg(windows)]
fn normalized_path(path: &std::path::Path) -> String {
    path.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()
}

#[cfg(windows)]
fn current_executable() -> Result<std::path::PathBuf, String> {
    std::env::current_exe().and_then(std::fs::canonicalize).map_err(|e| e.to_string())
}

#[cfg(windows)]
fn current_directory_relation(directory: &str) -> Result<(bool, bool), String> {
    let exe = current_executable()?;
    let parent = exe.parent().ok_or("Missing executable directory.")?;
    let target_path = std::path::Path::new(directory);
    if !target_path.is_absolute() || target_path.components().any(|c| matches!(c, std::path::Component::ParentDir | std::path::Component::CurDir)) {
        return Err("Choose an absolute app-specific directory without traversal.".into());
    }
    let mut existing = target_path;
    let mut suffix = Vec::new();
    let mut target = loop {
        match std::fs::canonicalize(existing) {
            Ok(path) => break path,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                suffix.push(existing.file_name().ok_or("Cannot resolve installation directory.")?.to_owned());
                existing = existing.parent().ok_or("Cannot resolve installation directory.")?;
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    for part in suffix.into_iter().rev() { target.push(part); }
    let target = normalized_path(&target);
    let own = normalized_path(parent);
    Ok((target == own, own == target || own.starts_with(&(target.clone() + "\\")) || target.starts_with(&(own + "\\"))))
}

pub(crate) fn ensure_not_current_directory(directory: &str) -> Result<(), String> {
    #[cfg(windows)]
    if current_directory_relation(directory)?.1 {
        return Err("Cannot modify a directory overlapping the running Updainium installation. Download its portable update and quit before replacing the package files.".into());
    }
    #[cfg(unix)]
    {
        use std::path::{Path,PathBuf};
        let target=Path::new(directory);
        if !target.is_absolute(){return Err("Choose an absolute managed directory.".into());}
        let mut parent=target;let mut suffix=Vec::new();
        let mut canonical=loop{match std::fs::canonicalize(parent){
            Ok(p)=>break p,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{suffix.push(parent.file_name().ok_or("Cannot resolve managed directory.")?.to_owned());parent=parent.parent().ok_or("Cannot resolve managed directory.")?;},Err(e)=>return Err(e.to_string())
        }};
        for p in suffix.into_iter().rev(){canonical.push(p);}
        let mut own=vec![std::env::current_exe().and_then(std::fs::canonicalize).map_err(|e|e.to_string())?];
        #[cfg(target_os="linux")]
        if let Some(path)=std::env::var_os("APPIMAGE"){own.push(std::fs::canonicalize(PathBuf::from(path)).map_err(|_|"Cannot confirm running AppImage path.")?);}
        for exe in own{if exe.starts_with(&canonical){return Err("Cannot modify a directory containing the running Updainium installation.".into());}}
    }
    #[cfg(not(any(windows,unix)))]
    let _ = directory;
    Ok(())
}

#[cfg(windows)]
fn read_current_portable() -> Result<Option<SelfPortableInfo>, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let directory = exe.parent().ok_or("Missing executable directory.")?;
    let marker = directory.join("updainium.portable");
    let metadata = match std::fs::symlink_metadata(&marker) {
        Ok(meta) => meta,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.to_string()),
    };
    if !metadata.is_file() || metadata.len() > 4096 { return Err("Invalid portable package marker.".into()); }
    use std::io::Read;
    let file=crate::open_regular_file(&marker)?;
    let length=file.metadata().map_err(|e|e.to_string())?.len();
    if length==0||length>4096{return Err("Invalid portable package marker.".into());}
    let mut raw=String::new();
    file.take(4097).read_to_string(&mut raw).map_err(|e|e.to_string())?;
    if raw.len() as u64!=length{return Err("Portable package marker changed.".into());}
    // Legacy marker files identify the portable data directory but not its release source.
    if raw.trim() == "1" { return Ok(None); }
    let source_url = parse_package_marker(&raw)?;
    Ok(Some(SelfPortableInfo {
        directory: directory.to_string_lossy().into_owned(),
        supports_self_update: crate::self_update::supported_repository(&source_url),
        source_url,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        executable: exe.to_string_lossy().into_owned(),
    }))
}

#[tauri::command]
pub async fn portable_self_info() -> Result<Option<SelfPortableInfo>, String> {
    #[cfg(windows)]
    { tauri::async_runtime::spawn_blocking(read_current_portable).await.map_err(|_|"Portable package identity worker failed.".to_owned())? }
    #[cfg(not(windows))]
    { Ok(None) }
}

fn current_portable_state(directory: &str, source_url: &str) -> Result<Option<PortableState>, String> {
    #[cfg(windows)]
    {
        let (same, contains) = current_directory_relation(directory)?;
        if contains {
            if !same { return Err("Choose an app-specific folder outside the running Updainium directory.".into()); }
            let info = read_current_portable()?.ok_or("This running executable is not a source-identified portable package.")?;
            if !info.source_url.eq_ignore_ascii_case(source_url) {
                return Err("The running portable package was built from a different repository.".into());
            }
            return Ok(Some(PortableState { version: Some(info.version), executable: Some(info.executable), rollback: false, snapshots: Vec::new(),
                is_self: Some(true), running: Some(true), process_ids: Vec::new(), cleanup_pending: None }));
        }
    }
    #[cfg(not(windows))]
    let _ = (directory, source_url);
    Ok(None)
}

pub(crate) fn directory_lock(directory: &str) -> Result<Arc<DirectoryLock>, String> {
    static LOCKS: OnceLock<Mutex<HashMap<String, Weak<DirectoryLock>>>> = OnceLock::new();
    #[cfg(windows)]
    let key = directory.trim().replace('/', "\\").trim_end_matches('\\').to_lowercase();
    #[cfg(target_os="macos")]
    let key=directory.trim().trim_end_matches('/').to_lowercase();
    #[cfg(not(any(windows,target_os="macos")))]
    let key = directory.trim().trim_end_matches('/').to_owned();
    let mut locks = LOCKS.get_or_init(|| Mutex::new(HashMap::new())).lock()
        .map_err(|_| "Portable lock registry is poisoned.")?;
    locks.retain(|_, entry| entry.strong_count() > 0);
    if let Some(lock) = locks.get(&key).and_then(Weak::upgrade) { return Ok(lock); }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(key, Arc::downgrade(&lock));
    Ok(lock)
}

fn run(input: serde_json::Value) -> Result<PortableState, String> {
    if !input["sourceId"].as_str().is_some_and(crate::external::valid_id){return Err("Invalid managed source ID.".into());}
    crate::external::repository_url(input["sourceUrl"].as_str().ok_or("Missing repository URL.")?)?;
    let directory = input["directory"].as_str().ok_or("Missing portable installation folder.")?;
    let lock = directory_lock(directory)?;
    let _guard = lock.try_lock().map_err(|_| "Managed directory is busy; retry after the active operation.")?;
    run_locked(input)
}

#[cfg(target_os = "windows")]
fn run_locked(input: serde_json::Value) -> Result<PortableState, String> {
    run_windows_worker(input)
}
#[cfg(windows)]
fn run_windows_worker<T:serde::de::DeserializeOwned>(input:serde_json::Value)->Result<T,String>{
    use std::{io::Write,os::windows::{process::CommandExt,io::{AsRawHandle,FromRawHandle,OwnedHandle}},process::{Command,Stdio},time::{Duration,Instant}};
    use windows_sys::Win32::System::JobObjects::{CreateJobObjectW,SetInformationJobObject,AssignProcessToJobObject,JobObjectExtendedLimitInformation,JOBOBJECT_EXTENDED_LIMIT_INFORMATION,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
    use crate::package_managers::query::Capture;
    const MAX_OUTPUT:u64=4*1024*1024;
    let system_root=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows SystemRoot is unavailable.")?;
    let powershell=system_root.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    crate::check_regular_file(&powershell)?;
    let raw=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
    if raw.is_null(){return Err(format!("Could not allocate portable worker job: {}",std::io::Error::last_os_error()));}
    let job=unsafe{OwnedHandle::from_raw_handle(raw)};
    let mut limits=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    if unsafe{SetInformationJobObject(job.as_raw_handle(),JobObjectExtendedLimitInformation,(&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),std::mem::size_of_val(&limits) as u32)}==0{
        return Err(format!("Could not configure portable worker job: {}",std::io::Error::last_os_error()));
    }
    let (stdout,out)=Capture::new()?;let (stderr,err)=Capture::new()?;
    let deadline=Instant::now()+Duration::from_secs(match input["operation"].as_str(){Some("status"|"open-folder"|"launch"|"relocate"|"startup-review")=>240,_=>600});
    let mut child=Command::new(powershell)
        .args(["-NoLogo","-NoProfile","-NonInteractive","-Command","[Console]::InputEncoding=[Text.UTF8Encoding]::new($false); & ([scriptblock]::Create([Console]::In.ReadToEnd()))"])
        .stdin(Stdio::piped()).stdout(Stdio::from(out)).stderr(Stdio::from(err))
        .env("UPDAINIUM_EXTRACTOR",std::env::current_exe().map_err(|e|e.to_string())?)
        .env("UPDAINIUM_PORTABLE_INPUT",input.to_string())
        .creation_flags(0x08000000).spawn().map_err(|e|e.to_string())?;
    // The worker waits for the script on stdin; assign it before sending any executable work.
    if unsafe{AssignProcessToJobObject(job.as_raw_handle(),child.as_raw_handle())}==0{
        let error=std::io::Error::last_os_error();
        let _=child.kill();let _=child.wait();
        return Err(format!("Could not contain portable worker and its children: {error}"));
    }
    let mut pipe=match child.stdin.take(){Some(pipe)=>pipe,None=>{drop(job);let _=child.wait();return Err("Portable worker stdin unavailable.".into());}};
    let sender=match std::thread::Builder::new().name("portable-script-input".into()).spawn(move||pipe.write_all(include_bytes!("portable.ps1"))){
        Ok(sender)=>sender,Err(e)=>{drop(job);let _=child.wait();return Err(e.to_string());}
    };
    let status=loop{
        let size=stdout.len().and_then(|a|stderr.len().map(|b|a.saturating_add(b)));
        match (size,child.try_wait()){
            (Ok(n),Ok(Some(status))) if n<=MAX_OUTPUT=>break Ok(status),
            (Ok(n),Ok(None)) if n<=MAX_OUTPUT&&Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(40)),
            (Ok(n),_) if n>MAX_OUTPUT=>break Err("Portable worker exceeded its output budget; review transaction state.".to_owned()),
            (Ok(_),Ok(None))=>break Err("Portable worker timed out; review transaction state.".to_owned()),
            _=>break Err("Could not monitor portable worker; review transaction state.".to_owned())
        }
    };
    // Closing the job terminates any remaining child processes, including extractors.
    drop(job);
    let _=child.wait();
    let sent=sender.join().map_err(|_|"Portable worker input failed.".to_owned())?;
    let status=status?;
    sent.map_err(|e|format!("Could not send portable worker: {e}"))?;
    if !status.success(){
        let message=stderr.read()?.trim().to_owned();
        return Err(if message.is_empty(){format!("Portable operation exited with {status}")}else{message});
    }
    serde_json::from_str(&stdout.read()?).map_err(|e|format!("Invalid portable operation response: {e}"))
}

#[cfg(target_os="linux")]
fn run_locked(input:serde_json::Value)->Result<PortableState,String>{
    let root=std::path::Path::new(input["directory"].as_str().ok_or("Missing directory.")?);
    let archive=input["archive"].as_str().unwrap_or("").to_ascii_lowercase();
    if root.join(unix_archive::MARKER).exists()||archive.ends_with(".zip")||archive.ends_with(".tar.gz"){unix_archive::run(input)}else{appimage::run(input)}
}

#[cfg(target_os="macos")]
fn run_locked(input:serde_json::Value)->Result<PortableState,String>{unix_archive::run(input)}
#[cfg(not(any(target_os = "windows",target_os="linux",target_os="macos")))]
fn run_locked(_: serde_json::Value) -> Result<PortableState, String> {
    Err("Portable ZIP management is currently supported on Windows only.".into())
}

#[tauri::command]
pub async fn portable_default_root(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;
    if !cfg!(any(target_os = "windows",target_os="linux",target_os="macos")) { return Err("Managed portable installation is unavailable on this platform.".into()); }
    #[cfg(windows)]
    if let Some(directory) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(std::path::Path::to_path_buf)).filter(|dir| dir.join("updainium.portable").is_file()) {
        if let Some(parent) = directory.parent() {
            let mut root = parent.join("PortableApps");
            if normalized_path(&root) == normalized_path(&directory) {
                root = parent.join("Updainium-managed-apps");
            }
            return Ok(root.to_string_lossy().into_owned());
        }
    }
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("Portable").to_string_lossy().into_owned())
}

pub(crate) fn installed_signature(directory:&str,id:&str,url:&str)->Result<crate::signature::InstalledReport,String>{
    crate::external::repository_url(url)?;
    let lock=directory_lock(directory)?;
    let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
    let state=if let Some(state)=current_portable_state(directory,url)?{state}else{
        run_locked(serde_json::json!({"operation":"status","directory":directory,"sourceId":id,"sourceUrl":url}))?
    };
    let version=state.version.ok_or("No installed managed version.")?;
    let executable=state.executable.ok_or("No exact managed executable.")?;
    let path=std::path::Path::new(&executable);
    let report=crate::signature::inspect_installed_target(path)?;
    let after=if let Some(state)=current_portable_state(directory,url)?{state}else{
        run_locked(serde_json::json!({"operation":"status","directory":directory,"sourceId":id,"sourceUrl":url}))?
    };
    if after.version.as_deref()!=Some(version.as_str())||after.executable.as_deref()!=Some(executable.as_str()){
        return Err("Managed installation changed during signature review.".into());
    }
    Ok(crate::signature::InstalledReport{version,scope:if cfg!(target_os="macos"){"bundle"}else{"executable"},report})
}
pub(crate) fn observed_state(directory:&str,id:&str,url:&str)->Result<PortableState,String>{
    if let Some(state)=current_portable_state(directory,url)?{Ok(state)}else{
        run(serde_json::json!({"operation":"status","directory":directory,"sourceId":id,"sourceUrl":url}))
    }
}
pub(crate) fn automatic_stopped(directory:&str,id:&str,url:&str,from:&str)->Result<bool,String>{
    ensure_not_current_directory(directory)?;
    let state=run(serde_json::json!({"operation":"status","directory":directory,"sourceId":id,"sourceUrl":url,"checkRunning":true}))?;
    if state.version.as_deref()!=Some(from)||state.executable.is_none(){return Err("Automatic update requires the same installed version and intact application.".into());}
    state.running.map(|running|!running).ok_or_else(||"Automatic update requires reliable process evidence.".into())
}
pub(crate) fn automatic_ready(directory:&str,id:&str,url:&str,from:&str)->Result<(),String>{
    if automatic_stopped(directory,id,url,from)?{Ok(())}else{Err("Automatic update deferred while the application is running.".into())}
}
fn require_stopped_version(state:&PortableState,from:&str)->Result<(),String>{
    if state.version.as_deref()!=Some(from)||state.executable.is_none()||state.running!=Some(false){
        return Err("Automatic update requires the same installed version and confirmed stopped application.".into());
    }
    Ok(())
}
pub(crate) fn installed_version(directory:&str,id:&str,url:&str)->Result<Option<String>,String>{
    let state=observed_state(directory,id,url)?;
    if state.version.is_some()!=state.executable.is_some()||state.version.as_deref().is_some_and(|v|v.trim().is_empty())||state.executable.as_deref().is_some_and(|v|v.trim().is_empty()){return Err("Managed installation requires reconciliation.".into());}
    Ok(state.version)
}
#[tauri::command]
pub async fn portable_state(app:tauri::AppHandle,directory: String, source_id: String, source_url: String) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        if let Some(state) = current_portable_state(&directory, &source_url)? { return Ok(state); }
        run(serde_json::json!({
            "operation": "status", "directory": directory, "sourceId": source_id, "sourceUrl": source_url
        }))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_install(
    app: tauri::AppHandle, directory: String, source_id: String, source_url: String, path: String,
    version: String, sha256: String, executable: Option<String>, retention: Option<u8>, repair:Option<bool>, retention_budget_gib:Option<u16>, automatic_from:Option<String>, automatic_attempt:Option<String>, asset_name:Option<String>, asset_url:Option<String>, expected_sha256:Option<String>, historical:Option<bool>,
) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        use tauri::Manager;
        let transfers=app.state::<crate::DownloadsState>();
        let _transfer=transfers.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let proof=crate::historical_proof(&app,&config,&source_id,&source_url,&version,asset_url.as_deref().ok_or("Missing reviewed managed asset endpoint.")?,asset_name.as_deref().ok_or("Missing reviewed managed asset name.")?,expected_sha256.clone(),historical.unwrap_or(false))?;
        install_cached(&config,&cache,directory,source_id,source_url,path,version,sha256,executable,retention,repair,retention_budget_gib,automatic_from,automatic_attempt,asset_name,asset_url,expected_sha256,proof.as_ref())
    }).await.map_err(|e| e.to_string())?
}
#[allow(clippy::too_many_arguments)]
pub(crate) fn install_cached(config:&std::path::Path,cache:&std::path::Path,directory:String,source_id:String,source_url:String,path:String,version:String,sha256:String,executable:Option<String>,retention:Option<u8>,repair:Option<bool>,retention_budget_gib:Option<u16>,automatic_from:Option<String>,automatic_attempt:Option<String>,asset_name:Option<String>,asset_url:Option<String>,expected_sha256:Option<String>,historical:Option<&crate::release_native::HistoricalProof>)->Result<PortableState,String>{
        ensure_not_current_directory(&directory)?;
        crate::package_managers::require_native_idle(config)?;
        crate::tracked_authority::managed(config,&source_id,&source_url,&directory)?;
        let cache=std::fs::canonicalize(cache).map_err(|e|e.to_string())?;
        crate::check_regular_file(std::path::Path::new(&path))?;
        let archive = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
        let filename=archive.file_name().and_then(|n|n.to_str()).unwrap_or("").to_ascii_lowercase();
        let standalone=cfg!(windows)&&filename.ends_with(".exe");
        let supported=standalone||filename.ends_with(".zip")||cfg!(target_os="linux")&&(filename.ends_with(".appimage")||filename.ends_with(".tar.gz"))||cfg!(target_os="macos")&&filename.ends_with(".dmg");
        if archive.parent()!=Some(cache.as_path()) || !archive.is_file() || !supported {
            return Err("Portable installation requires a supported downloaded package in the application cache.".into());
        }
        #[cfg(not(windows))]
        let path=archive.to_str().ok_or("Invalid cached package path.")?.to_owned();
        #[cfg(windows)]
        let path = archive.to_str().and_then(|p| p.strip_prefix(r"\\?\"))
            .filter(|p| p.as_bytes().get(1) == Some(&b':'))
            .ok_or("The downloaded archive is not on a local Windows drive.")?.to_owned();
        let lock=directory_lock(&directory)?;
        let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
        crate::external::repository_url(&source_url)?;
        if automatic_from.is_some()!=automatic_attempt.is_some(){return Err("Automatic installation requires its durable claim.".into());}
        if historical.is_some()&&automatic_from.is_some(){return Err("Historical installation requires an explicit manual operation.".into());}
        let row=crate::tracked_authority::source(config,&source_id)?;
        if row["url"].as_str()!=Some(source_url.as_str())||row["portableDirectory"].as_str()!=Some(directory.as_str())||
            row["portableExecutable"].as_str()!=executable.as_deref()||!row["appIdentifier"].is_null()||!row["packageIdentity"].is_null()||row["trackingOnly"].as_bool()==Some(true){
            return Err("Managed installation binding changed.".into());
        }
        let original=asset_name.as_deref().ok_or("Missing reviewed managed asset name.")?;
        let reviewed_url=asset_url.as_deref().ok_or("Missing reviewed managed asset endpoint.")?;
        let published=crate::normalize_expected_sha256(expected_sha256)?;
        if repair==Some(true)&&published.is_none(){return Err("Repair requires the published checksum of the exact installed release.".into());}
        let digest=crate::normalize_expected_sha256(Some(sha256.clone()))?.ok_or("Missing managed checksum.")?;
        let cached_name=archive.file_name().and_then(|v|v.to_str()).ok_or("Invalid cached asset name.")?;
        let lower=original.to_ascii_lowercase();
        let extension=row["assetExtension"].as_str().filter(|v|!v.is_empty()).unwrap_or(if cfg!(target_os="linux"){".appimage"}else{".zip"});
        if !lower.ends_with(&extension.to_ascii_lowercase())||standalone!=(extension.eq_ignore_ascii_case(".exe")){
            return Err("Managed asset format changed.".into());
        }
        crate::require_reviewed_release(&row,&version,reviewed_url,original,published.as_deref(),historical)?;
        crate::require_cached_asset_binding(&cache,cached_name,&source_id,reviewed_url,original,published.as_deref(),&digest)?;
        // Keep the verified file handle alive through the worker's independent checksum check.
        let (_, _verified_handle)=crate::verify_cached_installer(&cache,&archive,&digest)?;
        let (signature,signature_policy)=crate::signature::require_release(config,&source_id,&source_url,&version,reviewed_url,original,published.as_deref(),&archive)?;
        #[cfg(windows)]
        if standalone{
            let name=executable.as_deref().ok_or("A stable executable filename is required.")?;
            crate::installer_location::validate_standalone_exe(&archive,original)?;
            crate::installer_location::validate_standalone_exe(&archive,name)?;
        }
        if let Some(from)=automatic_from.as_deref(){
            if repair==Some(true){return Err("Automatic repair is not authorized.".into());}
            let req=crate::automatic_updates::Request{id:&source_id,url:&source_url,directory:&directory,executable:executable.as_deref(),from,version:&version,digest:&sha256,asset_url:reviewed_url,asset_name:original,archive:&archive};
            let attempt=automatic_attempt.as_deref().ok_or("Missing automatic installation claim.")?;
            let allow=crate::automatic_updates::authorize_install(config,&req,attempt)?;
            crate::automatic_updates::require_signature(allow,&signature)?;
            let current=run_locked(serde_json::json!({"operation":"status","directory":directory,"sourceId":source_id,"sourceUrl":source_url,"checkRunning":true}))?;
            require_stopped_version(&current,from)?;
            // Re-read consent immediately before the native transaction.
            let latest_allow=crate::automatic_updates::authorize_install(config,&req,attempt)?;
            crate::automatic_updates::require_signature(latest_allow,&signature)?;
        }
        let latest=crate::tracked_authority::source(config,&source_id)?;
        for field in ["url","portableDirectory","portableExecutable","assetExtension","assetArchitecture","assetPattern","assetPatternMode","privateProvider","updateAuthority","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","appIdentifier","packageIdentity","trackingOnly"]{
            if latest[field]!=row[field]{return Err("Managed installation configuration changed.".into());}
        }
        crate::require_reviewed_release(&latest,&version,reviewed_url,original,published.as_deref(),historical)?;
        if crate::file_digest(&archive)?!=digest{return Err("Managed asset changed during verification.".into());}
        crate::signature::require_same_policy(config,&source_id,&signature_policy)?;
        if let Some(from)=automatic_from.as_deref(){
            let req=crate::automatic_updates::Request{id:&source_id,url:&source_url,directory:&directory,executable:executable.as_deref(),from,version:&version,digest:&sha256,asset_url:reviewed_url,asset_name:original,archive:&archive};
            let attempt=automatic_attempt.as_deref().ok_or("Missing automatic installation claim.")?;
            let allow=crate::automatic_updates::authorize_install(config,&req,attempt)?;
            crate::automatic_updates::require_signature(allow,&signature)?;
        }
        run_locked(serde_json::json!({
            "operation": "install", "directory": directory, "sourceId": source_id, "sourceUrl": source_url,
            "archive": path, "version": version, "sha256": sha256, "executable": executable, "retention": validate_retention(retention)?, "retentionBudgetGiB":validate_retention_budget(retention_budget_gib)?, "repair":repair.unwrap_or(false),"automaticFrom":automatic_from,"standaloneExe":standalone
        }))
}


#[cfg(windows)]
pub(crate) fn checked_folder(directory: &str) -> Result<std::path::PathBuf, String> {
    use std::{os::windows::fs::MetadataExt, path::{Component, Path}};
    let path = Path::new(directory);
    if !path.is_absolute() || path.parent().is_none() ||
        path.components().any(|part| matches!(part, Component::ParentDir | Component::CurDir)) {
        return Err("Invalid portable installation folder.".into());
    }
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let metadata = std::fs::symlink_metadata(ancestor).map_err(|error| error.to_string())?;
        if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
            return Err("Portable folder contains a reparse point or non-directory.".into());
        }
    }
    Ok(path.to_path_buf())
}

#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) fn unix_review_root(raw:&str)->Result<std::path::PathBuf,String>{
    #[cfg(target_os="linux")]
    let path=appimage::validate_root(raw)?;
    #[cfg(target_os="macos")]
    let path=unix_archive::validate_root(raw)?;
    let root=std::path::PathBuf::from(path);
    if std::fs::canonicalize(&root).map_err(|e|e.to_string())?!=root{return Err("Select a canonical local directory.".into());}
    Ok(root)
}
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) fn install_verified_import(dest:&std::path::Path,id:&str,url:&str,archive:&std::path::Path,version:&str,checksum:&str,launch:Option<&str>)->Result<(),String>{
    let raw=dest.to_str().ok_or("Invalid import destination.")?;
    ensure_not_current_directory(raw)?;
    let lock=directory_lock(raw)?;let _guard=lock.try_lock().map_err(|_|"Destination portable operation is active.")?;
    if unix_review_root(raw)?!=dest||std::fs::read_dir(dest).map_err(|e|e.to_string())?.next().is_some(){return Err("Import destination is no longer empty.".into());}
    let state=run_locked(serde_json::json!({"operation":"install","directory":raw,"sourceId":id,"sourceUrl":url,"archive":archive,"version":version,"sha256":checksum,"executable":launch,"retention":1,"retentionBudgetGiB":16,"freshImport":true}))?;
    if state.version.as_deref()!=Some(version)||state.executable.is_none(){return Err("Managed copy requires reconciliation; original is unchanged.".into());}
    Ok(())
}
#[tauri::command]
pub async fn portable_validate_root(directory: String) -> Result<String, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || {
            use std::{fs, path::{Component, Prefix}, time::{SystemTime, UNIX_EPOCH}};
            ensure_not_current_directory(&directory)?;
            let path = checked_folder(&directory)?;
            if !matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_))) {
                return Err("Choose a local Windows drive directory.".into());
            }
            for ancestor in path.ancestors() {
                if ancestor.join(".updainium-portable.json").exists() {
                    return Err("Choose a directory outside an existing managed application.".into());
                }
            }
            let nonce = SystemTime::now().duration_since(UNIX_EPOCH).map_err(|e| e.to_string())?.as_nanos();
            let probe = path.join(format!(".updainium-write-probe-{}-{nonce}", std::process::id()));
            let file = fs::OpenOptions::new().write(true).create_new(true).open(&probe).map_err(|e| format!("The folder is not writable: {e}"))?;
            drop(file);
            fs::remove_file(probe).map_err(|e| e.to_string())?;
            Ok(path.to_string_lossy().into_owned())
        }).await.map_err(|e| e.to_string())?
    }
    #[cfg(target_os="linux")]
    { tauri::async_runtime::spawn_blocking(move||appimage::validate_root(&directory)).await.map_err(|_|"Root validation worker failed.".to_owned())? }
    #[cfg(target_os="macos")]
    { tauri::async_runtime::spawn_blocking(move||unix_archive::validate_root(&directory)).await.map_err(|_|"Root validation worker failed.".to_owned())? }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]
    { let _ = directory; Err("Managed portable installation is unavailable on this platform.".into()) }
}

#[tauri::command]
pub async fn portable_relocate(app:tauri::AppHandle,source_id:String,source_url:String,directory:String,destination:String)->Result<PortableState,String>{
    #[cfg(windows)]{
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            use tauri::Manager;
            use std::{path::{Path,Component},fs};
            if !crate::external::valid_id(&source_id){return Err("Invalid app identity.".into());}
            crate::external::repository_url(&source_url)?;
            ensure_not_current_directory(&directory)?;ensure_not_current_directory(&destination)?;
            let source=checked_folder(&directory)?;
            let target=Path::new(&destination);
            let parent=target.parent().ok_or("Select an app-specific destination.")?;
            if parent.parent().is_some(){checked_folder(parent.to_str().ok_or("Invalid parent path.")?)?;}else if !fs::symlink_metadata(parent).map_err(|e|e.to_string())?.is_dir(){return Err("Destination drive is unavailable.".into());}
            crate::storage::fixed_drive(&source)?;crate::storage::fixed_drive(target)?;
            if target.file_name().is_none()||target.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Invalid destination.".into());}
            for p in target.components().filter_map(|c|if let Component::Normal(v)=c{Some(v.to_string_lossy())}else{None}){
                if p.to_ascii_lowercase().starts_with(".updainium-")||p.ends_with(['.',' '])||p.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c)){return Err("Unsafe destination component.".into());}
            }
            let key=|s:&Path|s.to_string_lossy().replace('/',"\\").trim_end_matches('\\').to_lowercase();
            let canonical_dos=|path:&Path|->Result<String,String>{
                let canonical=fs::canonicalize(path).map_err(|e|e.to_string())?;
                let text=canonical.to_str().and_then(|s|s.strip_prefix(r"\\?\")).ok_or("Canonical local path unavailable.")?;
                Ok(key(Path::new(text)))
            };
            let a=key(&source);let b=key(target);
            if canonical_dos(&source)?!=a||canonical_dos(parent)?!=key(parent){return Err("Use canonical installation paths rather than aliases.".into());}
            match fs::symlink_metadata(target){
                Ok(_)=>{checked_folder(&destination)?;if canonical_dos(target)?!=b{return Err("Destination path is an alias.".into());}},
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                Err(e)=>return Err(e.to_string()),
            }
            let overlaps=|a:&str,b:&str|a==b||a.starts_with(&(b.to_owned()+"\\"))||b.starts_with(&(a.to_owned()+"\\"));
            if overlaps(&a,&b){return Err("Relocation paths overlap.".into());}
            for v in ["SystemRoot","ProgramFiles","ProgramFiles(x86)","ProgramData","USERPROFILE","APPDATA","LOCALAPPDATA"]{
                if let Some(raw)=std::env::var_os(v){let root=key(Path::new(&raw));if b==root||root.starts_with(&(b.clone()+"\\"))||matches!(v,"SystemRoot"|"ProgramFiles"|"ProgramFiles(x86)"|"ProgramData")&&b.starts_with(&(root+"\\")){return Err("Destination overlaps a system or shared directory.".into());}}
            }
            for ancestor in target.ancestors().skip(1){if fs::symlink_metadata(ancestor.join(".updainium-portable.json")).is_ok(){return Err("Destination is nested inside a managed application.".into());}}
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            let state=app.state::<crate::DownloadsState>();
            let _transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
            crate::package_managers::require_native_idle(&config)?;
            let config_key=canonical_dos(&config)?;
            if overlaps(&config_key,&a)||overlaps(&config_key,&b){return Err("Relocation paths overlap application configuration.".into());}
            let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
            let value:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
            if value["version"]!=1{return Err("Unsupported catalog schema.".into());}
            let rows=value["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?;
            let matches:Vec<_>=rows.iter().filter(|row|row["id"].as_str()==Some(source_id.as_str())).collect();
            if matches.len()!=1{return Err("Saved installation identity changed.".into());}
            crate::tracked_authority::require(matches[0])?;
            crate::tracked_authority::managed_binding(matches[0],&source_url,&directory)?;
            if rows.iter().filter(|row|row["id"].as_str()!=Some(source_id.as_str())).filter_map(|row|row["portableDirectory"].as_str()).any(|p|overlaps(&key(Path::new(p)),&b)){return Err("Destination overlaps another tracked installation.".into());}
            let src_lock=directory_lock(&directory)?;let dst_lock=directory_lock(&destination)?;
            let _src=src_lock.try_lock().map_err(|_|"Source is busy.")?;let _dst=dst_lock.try_lock().map_err(|_|"Destination is busy.")?;
            crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
            crate::package_managers::require_native_idle(&config)?;
            run_locked(serde_json::json!({"operation":"relocate","directory":directory,"destination":destination,"sourceId":source_id,"sourceUrl":source_url}))
        }).await.map_err(|_|"Relocation worker failed.".to_owned())?
    }
    #[cfg(any(target_os="linux",target_os="macos"))]{
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            use tauri::Manager;
            use std::path::Path;
            if !crate::external::valid_id(&source_id){return Err("Invalid app identity.".into());}
            crate::external::repository_url(&source_url)?;
            ensure_not_current_directory(&directory)?;ensure_not_current_directory(&destination)?;
            #[cfg(target_os="linux")]
            let (source,target)=(appimage::directory(&directory,false)?,appimage::directory(&destination,false)?);
            #[cfg(target_os="macos")]
            let (source,target)=(unix_archive::directory(&directory,false)?,unix_archive::directory(&destination,false)?);
            #[cfg(target_os="linux")]
            let overlaps=|a:&Path,b:&Path|a==b||a.starts_with(b)||b.starts_with(a);
            #[cfg(target_os="macos")]
            let overlaps=|a:&Path,b:&Path|{
                let a=a.to_string_lossy().to_lowercase();let b=b.to_string_lossy().to_lowercase();
                let (a,b)=(Path::new(&a),Path::new(&b));a==b||a.starts_with(b)||b.starts_with(a)
            };
            if overlaps(&source,&target){return Err("Relocation paths overlap.".into());}
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            let state=app.state::<crate::DownloadsState>();
            let _transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
            crate::package_managers::require_native_idle(&config)?;
            if overlaps(&config,&source)||overlaps(&config,&target){return Err("Relocation paths overlap application configuration.".into());}
            let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
            let value:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
            if value["version"]!=1{return Err("Unsupported catalog schema.".into());}
            let rows=value["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?;
            let matches:Vec<_>=rows.iter().filter(|row|row["id"].as_str()==Some(source_id.as_str())).collect();
            if matches.len()!=1{return Err("Saved installation identity changed.".into());}
            crate::tracked_authority::require(matches[0])?;
            crate::tracked_authority::managed_binding(matches[0],&source_url,&directory)?;
            if rows.iter().filter(|row|row["id"].as_str()!=Some(source_id.as_str())).filter_map(|row|row["portableDirectory"].as_str()).any(|p|overlaps(Path::new(p),&target)){return Err("Destination overlaps another tracked installation.".into());}
            let src_lock=directory_lock(&directory)?;let dst_lock=directory_lock(&destination)?;
            let _src=src_lock.try_lock().map_err(|_|"Source is busy.")?;let _dst=dst_lock.try_lock().map_err(|_|"Destination is busy.")?;
            crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
            crate::package_managers::require_native_idle(&config)?;
            run_locked(serde_json::json!({"operation":"relocate","directory":directory,"destination":destination,"sourceId":source_id,"sourceUrl":source_url}))
        }).await.map_err(|_|"Relocation worker failed.".to_owned())?
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(app,source_id,source_url,directory,destination);Err("Managed relocation is unavailable on this platform.".into())}
}

pub(crate) struct RetiredCandidate{pub id:String,pub path:std::path::PathBuf,pub bytes:u64,pub revision:String}
pub(crate) fn retired_candidates(directory:&str,url:&str)->Result<Vec<RetiredCandidate>,String>{
    #[cfg(target_os="linux")]{
        if std::path::Path::new(directory).join(unix_archive::MARKER).exists(){return unix_archive::retired_candidates(directory,url);}
        return appimage::retired_candidates(directory,url)
    }
    #[cfg(target_os="macos")]{return unix_archive::retired_candidates(directory,url)}
    #[cfg(not(any(target_os="linux",target_os="macos")))]{let _=(directory,url);Ok(vec![])}
}
pub(crate) fn remove_retired(directory:&str,url:&str,id:&str,revision:&str)->Result<(),String>{
    if id.len()!=64||revision.len()!=64||!id.bytes().chain(revision.bytes()).all(|b|b.is_ascii_hexdigit()){return Err("Invalid retired package selection.".into());}
    ensure_not_current_directory(directory)?;
    #[cfg(target_os="linux")]{
        if std::path::Path::new(directory).join(unix_archive::MARKER).exists(){return unix_archive::remove_retired(directory,url,id,revision);}
        return appimage::remove_retired(directory,url,id,revision)
    }
    #[cfg(target_os="macos")]{return unix_archive::remove_retired(directory,url,id,revision)}
    #[cfg(not(any(target_os="linux",target_os="macos")))]{let _=(url,id,revision);Err("Verified retired package cleanup is unavailable.".into())}
}
#[derive(Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct ReclaimPreview{original_path:String,bytes:u64,files:usize,revision:String,recovering:bool}
#[cfg(windows)]
fn windows_reclaim_path(raw:&str,allow_missing:bool)->Result<std::path::PathBuf,String>{
    use std::{fs,path::{Path,Component},os::windows::fs::MetadataExt};
    let text=raw.replace('/',"\\");
    let path=Path::new(text.trim_end_matches('\\'));
    crate::storage::fixed_drive(path)?;
    if !path.is_absolute()||path.file_name().is_none()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Use an app-specific absolute local path.".into());}
    for c in path.components(){if let Component::Normal(v)=c{
        let v=v.to_str().ok_or("Non-Unicode recovery path.")?;
        if v.to_ascii_lowercase().starts_with(".updainium-")||v.ends_with(['.',' '])||v.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c)){return Err("Invalid recovery path component.".into());}
    }}
    let canonical=|p:&Path|->Result<(),String>{
        for a in p.ancestors(){let m=fs::symlink_metadata(a).map_err(|e|e.to_string())?;if !m.is_dir()||m.file_attributes()&0x400!=0{return Err("Unsafe recovery path.".into());}}
        let observed=fs::canonicalize(p).map_err(|e|e.to_string())?;
        let observed=observed.to_str().and_then(|v|v.strip_prefix(r"\\?\")).ok_or("Canonical local path unavailable.")?;
        if !observed.trim_end_matches('\\').eq_ignore_ascii_case(p.to_str().ok_or("Invalid path.")?.trim_end_matches('\\')){return Err("Recovery path uses an alias.".into());}Ok(())
    };
    match fs::symlink_metadata(path){Ok(_)=>canonical(path)?,Err(e) if allow_missing&&e.kind()==std::io::ErrorKind::NotFound=>canonical(path.parent().ok_or("Missing recovery parent.")?)?,Err(e)=>return Err(e.to_string())}
    let normalized=path.to_string_lossy().to_lowercase();
    for var in ["SystemRoot","ProgramFiles","ProgramFiles(x86)","ProgramData","USERPROFILE","APPDATA","LOCALAPPDATA"]{
        if let Some(value)=std::env::var_os(var){let root=value.to_string_lossy().to_lowercase();if normalized==root||root.starts_with(&(normalized.clone()+"\\"))||matches!(var,"SystemRoot"|"ProgramFiles"|"ProgramFiles(x86)"|"ProgramData")&&normalized.starts_with(&(root+"\\")){return Err("Recovery overlaps protected system or shared paths.".into());}}
    }
    Ok(path.to_path_buf())
}
#[cfg(any(windows,target_os="linux",target_os="macos"))]
fn reclaim_operation(app:tauri::AppHandle,id:String,url:String,directory:String,original:String,revision:Option<String>)->Result<ReclaimPreview,String>{
    use tauri::Manager;
    use std::path::Path;
    if !crate::external::valid_id(&id){return Err("Invalid tracked application identity.".into());}
    crate::external::repository_url(&url)?;
    ensure_not_current_directory(&directory)?;ensure_not_current_directory(&original)?;
    #[cfg(windows)]
    let (source,dest)=(windows_reclaim_path(&original,true)?,windows_reclaim_path(&directory,false)?);
    #[cfg(target_os="linux")]
    let (source,dest)=(appimage::directory(&original,false)?,appimage::directory(&directory,false)?);
    #[cfg(target_os="macos")]
    let (source,dest)=(unix_archive::directory(&original,false)?,unix_archive::directory(&directory,false)?);
    let overlaps=|a:&Path,b:&Path|{
        #[cfg(windows)]
        let (a,b)=(a.to_string_lossy().replace('/',"\\").to_lowercase(),b.to_string_lossy().replace('/',"\\").to_lowercase());
        #[cfg(target_os="macos")]
        let (a,b)=(a.to_string_lossy().to_lowercase(),b.to_string_lossy().to_lowercase());
        #[cfg(any(windows,target_os="macos"))]
        let (a,b)=(Path::new(&a),Path::new(&b));
        a==b||a.starts_with(b)||b.starts_with(a)
    };
    if overlaps(&source,&dest){return Err("Original and current installation paths overlap.".into());}
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    let state=app.state::<crate::DownloadsState>();
    let _transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
    crate::package_managers::require_native_idle(&config)?;
    if overlaps(&config,&source)||overlaps(&config,&dest){return Err("Relocation paths overlap application configuration.".into());}
    let catalog=||->Result<(),String>{
        let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
        let data:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
        if data["version"]!=1{return Err("Unsupported catalog schema.".into());}
        let rows=data["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?;
        let mut found=false;
        for row in rows{
            if row["id"].as_str()==Some(id.as_str()){
                if found{return Err("Current catalog binding changed.".into());}
                crate::tracked_authority::managed_binding(row,&url,&directory)?;
                if revision.is_some(){crate::tracked_authority::require(row)?;}
                found=true;
            }else if let Some(path)=row["portableDirectory"].as_str(){
                if overlaps(Path::new(path),&source)||overlaps(Path::new(path),&dest){return Err("Relocation paths overlap another tracked installation.".into());}
            }
        }
        if !found{return Err("Tracked application is unavailable.".into());}Ok(())
    };
    catalog()?;
    let source_lock=directory_lock(&original)?;let dest_lock=directory_lock(&directory)?;
    let _src=source_lock.try_lock().map_err(|_|"Original directory is busy.")?;
    let _dst=dest_lock.try_lock().map_err(|_|"Current directory is busy.")?;
    catalog()?;
    crate::package_managers::require_native_idle(&config)?;
    #[cfg(windows)]{
        let catalog_path=config.join("settings.json");
        crate::check_regular_file(&catalog_path)?;
        let result=run_windows_worker(serde_json::json!({"operation":if revision.is_some(){"reclaim-commit"}else{"reclaim-preview"},"directory":source,"destination":dest,"sourceId":id,"sourceUrl":url,"revision":revision,"catalogPath":catalog_path}))?;
        catalog()?;Ok(result)
    }
    #[cfg(any(target_os="linux",target_os="macos"))]
    {relocate_unix::reclaim(&source,&dest,&id,&url,revision.as_deref(),catalog)}
}
#[tauri::command]
pub async fn portable_reclaim_preview(app:tauri::AppHandle,source_id:String,source_url:String,directory:String,original:String)->Result<ReclaimPreview,String>{
    #[cfg(any(windows,target_os="linux",target_os="macos"))]{
        tauri::async_runtime::spawn_blocking(move||reclaim_operation(app,source_id,source_url,directory,original,None)).await.map_err(|_|"Recovery review worker failed.".to_owned())?
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(app,source_id,source_url,directory,original);Err("Verified relocation reclamation is unavailable on this platform.".into())}
}
#[tauri::command]
pub async fn portable_reclaim_commit(app:tauri::AppHandle,source_id:String,source_url:String,directory:String,original:String,revision:String)->Result<(),String>{
    #[cfg(any(windows,target_os="linux",target_os="macos"))]{
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            reclaim_operation(app,source_id,source_url,directory,original,Some(revision)).map(|_|())
        }).await.map_err(|_|"Recovery cleanup worker failed; review the original path again.".to_owned())?
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(app,source_id,source_url,directory,original,revision);Err("Verified relocation reclamation is unavailable on this platform.".into())}
}
#[tauri::command]
pub async fn portable_open_folder(app:tauri::AppHandle,directory: String, source_id: String, source_url: String) -> Result<(), String> {
    #[cfg(any(windows,target_os="linux",target_os="macos"))]
    {
        tauri::async_runtime::spawn_blocking(move || {
            let _admission=crate::admit_gui_mutation(&app)?;
            use tauri::Manager;
            crate::external::repository_url(&source_url)?;
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            crate::tracked_authority::managed_folder(&config,&source_id,&source_url,&directory)?;
            let lock = directory_lock(&directory)?;
            let _guard = lock.try_lock().map_err(|_| "Managed directory is busy; retry after the active operation.")?;
            #[cfg(windows)]
            let path=checked_folder(&directory)?;
            #[cfg(target_os="linux")]
            let path=appimage::directory(&directory,false)?;
            #[cfg(target_os="macos")]
            let path=unix_archive::directory(&directory,false)?;
            let canonical=std::fs::canonicalize(&path).map_err(|e|e.to_string())?;
            let state=match current_portable_state(&directory,&source_url)?{
                Some(state)=>state,
                None=>run_locked(serde_json::json!({"operation":"open-folder","directory":directory,"sourceId":source_id,"sourceUrl":source_url}))?,
            };
            if state.version.as_deref().is_none_or(|version|version.trim().is_empty()) {return Err("No managed portable version is installed.".into());}
            #[cfg(windows)]
            let verified=checked_folder(&directory)?;
            #[cfg(target_os="linux")]
            let verified=appimage::directory(&directory,false)?;
            #[cfg(target_os="macos")]
            let verified=unix_archive::directory(&directory,false)?;
            if !verified.is_dir()||std::fs::canonicalize(&verified).map_err(|e|e.to_string())?!=canonical{
                return Err("Managed folder changed; review its location again.".into());
            }
            crate::tracked_authority::managed_folder(&config,&source_id,&source_url,&directory)?;
            tauri_plugin_opener::open_path(verified.to_str().ok_or("Invalid portable folder path.")?,None::<&str>).map_err(|e|e.to_string())
        }).await.map_err(|e|e.to_string())?
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]
    {
        let _ = (app,directory, source_id, source_url);
        Err("Managed portable installation is unavailable on this platform.".into())
    }
}

fn reviewed_version(value:&serde_json::Value)->Result<Option<&str>,String>{
    let obj=value.as_object().filter(|o|o.len()==1).ok_or("Invalid installed-version review.")?;
    match obj.get("version"){
        Some(serde_json::Value::Null)=>Ok(None),
        Some(serde_json::Value::String(version)) if !version.trim().is_empty()&&version.len()<=1024&&!version.chars().any(char::is_control)=>Ok(Some(version)),
        _=>Err("Invalid installed-version review.".into()),
    }
}
fn require_rollback_review(state:&PortableState,expected:Option<&str>,snapshot:&str,target:&str)->Result<(),String>{
    if state.version.as_deref()!=expected||snapshot.is_empty()||target.trim().is_empty()||
        state.snapshots.iter().filter(|item|item.id==snapshot).count()!=1||
        !state.snapshots.iter().any(|item|item.id==snapshot&&item.version==target){
        return Err("Installed version or rollback snapshot changed; review again.".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn portable_rollback(app:tauri::AppHandle,directory: String, source_id: String, source_url: String, snapshot_id: String, expected_current:serde_json::Value,expected_target:String, retention: Option<u8>,retention_budget_gib:Option<u16>) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        crate::external::repository_url(&source_url)?;
        ensure_not_current_directory(&directory)?;
        use tauri::Manager;
        let state=app.state::<crate::DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        crate::package_managers::require_native_idle(&config)?;
        crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
        let expected=reviewed_version(&expected_current)?;
        let lock=directory_lock(&directory)?;
        let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
        let state=run_locked(serde_json::json!({"operation":"status","directory":directory,"sourceId":source_id,"sourceUrl":source_url}))?;
        require_rollback_review(&state,expected,&snapshot_id,&expected_target)?;
        crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
        run_locked(serde_json::json!({
            "operation": "rollback", "directory": directory, "sourceId": source_id, "sourceUrl": source_url, "snapshotId": snapshot_id, "retention": validate_retention(retention)?, "retentionBudgetGiB":validate_retention_budget(retention_budget_gib)?
        }))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_uninstall(app:tauri::AppHandle,directory: String, source_id: String, source_url: String, expected_version:String,retention: Option<u8>,retention_budget_gib:Option<u16>) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        crate::external::repository_url(&source_url)?;
        ensure_not_current_directory(&directory)?;
        use tauri::Manager;
        let state=app.state::<crate::DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        crate::package_managers::require_native_idle(&config)?;
        crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
        if expected_version.trim().is_empty()||expected_version.len()>1024||expected_version.chars().any(char::is_control){return Err("Invalid installed-version review.".into());}
        let lock=directory_lock(&directory)?;
        let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
        let state=run_locked(serde_json::json!({"operation":"status","directory":directory,"sourceId":source_id,"sourceUrl":source_url}))?;
        if state.version.as_deref()!=Some(expected_version.as_str()){return Err("Installed version changed; review uninstall again.".into());}
        crate::tracked_authority::managed(&config,&source_id,&source_url,&directory)?;
        run_locked(serde_json::json!({
            "operation": "uninstall", "directory": directory, "sourceId": source_id, "sourceUrl": source_url, "retention": validate_retention(retention)?, "retentionBudgetGiB":validate_retention_budget(retention_budget_gib)?
        }))
    }).await.map_err(|e| e.to_string())?
}

#[derive(serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase")]
pub struct StartupDataReview{pub revision:Option<String>,pub files:Vec<StartupDataFile>}
#[derive(serde::Serialize,serde::Deserialize)]
#[serde(rename_all="camelCase")]
pub struct StartupDataFile{path:String,bytes:u64,sha256:String,text:String}
pub(crate) fn startup_data_review(directory:&str,id:&str,url:&str)->Result<Option<StartupDataReview>,String>{
    #[cfg(windows)]{
        if !crate::external::valid_id(id){return Err("Invalid managed source ID.".into());}
        crate::external::repository_url(url)?;
        ensure_not_current_directory(directory)?;
        let lock=directory_lock(directory)?;let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
        let review:StartupDataReview=run_windows_worker(serde_json::json!({"operation":"startup-review","directory":directory,"sourceId":id,"sourceUrl":url}))?;
        if review.files.len()>32||review.files.iter().any(|f|f.path.is_empty()||f.path.len()>4096||f.bytes>16384||f.text.len()>65536||!valid_startup_data_revision(&f.sha256))||
           review.files.iter().map(|f|f.bytes).sum::<u64>()>65536||review.revision.as_ref().is_some_and(|r|!valid_startup_data_revision(r))||
           review.files.is_empty()!=review.revision.is_none(){return Err("Invalid startup data review.".into());}
        Ok(Some(review))
    }
    #[cfg(not(windows))]{let _=(directory,id,url);Ok(None)}
}
pub(crate) fn valid_startup_data_revision(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))}
pub(crate) fn check_startup_installation(directory:&str,id:&str,url:&str,data_revision:Option<&str>)->Result<(),String>{
    if !cfg!(any(windows,target_os="linux",target_os="macos")){return Err("Managed startup unavailable.".into());}
    ensure_not_current_directory(directory)?;
    if data_revision.is_some_and(|r|!cfg!(windows)||!valid_startup_data_revision(r)){return Err("Invalid or unsupported startup data revision.".into());}
    let state=run(serde_json::json!({"operation":"launch","directory":directory,"sourceId":id,"sourceUrl":url,"startupVerified":true,"startupDataRevision":data_revision}))?;
    if state.version.is_none()||state.executable.is_none(){return Err("No verified managed executable.".into());}Ok(())
}
#[cfg(any(windows,target_os="linux",target_os="macos"))]
pub(crate) fn launch_startup_installation(directory:&str,id:&str,url:&str,data_revision:Option<&str>,authorized:impl FnOnce()->Result<(),String>)->Result<(),String>{
    if data_revision.is_some_and(|r|!cfg!(windows)||!valid_startup_data_revision(r)){return Err("Invalid or unsupported startup data revision.".into());}
    crate::external::repository_url(url)?;
    ensure_not_current_directory(directory)?;
    let lock=directory_lock(directory)?;let _guard=lock.try_lock().map_err(|_|"Managed directory is busy.")?;
    let state=run_locked(serde_json::json!({"operation":"launch","directory":directory,"sourceId":id,"sourceUrl":url,"startupVerified":true,"startupDataRevision":data_revision}))?;
    let executable=state.executable.ok_or("No verified managed executable.")?;
    if state.running==Some(true){return Ok(());}
    authorized()?;
    #[cfg(target_os="macos")]{
        crate::package_managers::query::run(std::path::Path::new("/usr/bin/open"),&[executable],std::time::Instant::now()+std::time::Duration::from_secs(20),false,None)?;
        return Ok(());
    }
    #[cfg(not(target_os="macos"))]{
    let path=std::path::Path::new(&executable);
    crate::check_regular_file(path)?;
    let mut command=std::process::Command::new(path);
    if let Some(parent)=path.parent(){command.current_dir(parent);}
    use std::process::Stdio;
    #[cfg(target_os="linux")]
    command.env_remove("APPIMAGE").env_remove("APPDIR");
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
    Ok(())
    }
}
#[tauri::command]
pub async fn portable_launch(app: tauri::AppHandle, directory: String, source_id: String, source_url: String, launch_arguments: Option<String>, launch_environment: Option<String>) -> Result<&'static str, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        use tauri::Manager;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let row=crate::tracked_authority::source(&config,&source_id)?;
        crate::tracked_authority::managed_binding(&row,&source_url,&directory)?;
        crate::tracked_authority::reviewed_launch_options(&row,launch_arguments.as_deref(),launch_environment.as_deref())?;
        if current_portable_state(&directory, &source_url)?.is_some() {
            use tauri::Manager;
            if let Some(window) = app.get_webview_window("main") {
                window.show().map_err(|e| e.to_string())?;
                window.unminimize().map_err(|e| e.to_string())?;
                window.set_focus().map_err(|e| e.to_string())?;
                return Ok("focused");
            }
            return Ok("running");
        }
        let arguments = launch_arguments.as_deref().map(crate::process::parse_launch_arguments).transpose()?.unwrap_or_default();
        let environment = launch_environment.as_deref().map(crate::process::parse_launch_environment).transpose()?.unwrap_or_default();
        crate::external::repository_url(&source_url)?;
        let lock = directory_lock(&directory)?;
        let _guard = lock.try_lock().map_err(|_| "Managed directory is busy; retry after the active operation.")?;
        let row=crate::tracked_authority::source(&config,&source_id)?;
        crate::tracked_authority::managed_binding(&row,&source_url,&directory)?;
        crate::tracked_authority::reviewed_launch_options(&row,launch_arguments.as_deref(),launch_environment.as_deref())?;
        let state = run_locked(serde_json::json!({
            "operation": "launch", "directory": directory, "sourceId": source_id, "sourceUrl": source_url
        }))?;
        let executable = state.executable.ok_or("Portable executable is not installed.")?;
        if state.running == Some(true) {
            #[cfg(windows)]
            if crate::window_focus::focus_existing(&state.process_ids, std::path::Path::new(&executable)) {
                return Ok("focused");
            }
            return Ok("running");
        }
        #[cfg(target_os="macos")]
        {
            if !environment.is_empty(){return Err("Custom launch environments are unavailable for managed macOS bundles.".into());}
            let mut args=vec![executable];
            if !arguments.is_empty(){args.push("--args".into());args.extend(arguments);}
            crate::package_managers::query::run(std::path::Path::new("/usr/bin/open"),&args,std::time::Instant::now()+std::time::Duration::from_secs(20),false,None).map_err(|_|"LaunchServices did not accept the bundle open request.")?;
            return Ok("launched");
        }
        #[cfg(not(target_os="macos"))]
        {
        let path = std::path::Path::new(&executable);
        let mut command = std::process::Command::new(path);
        if let Some(parent) = path.parent() { command.current_dir(parent); }
        use std::process::Stdio;
        let mut child = command.args(arguments).envs(environment)
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .spawn().map_err(|e| e.to_string())?;
        std::thread::spawn(move || { let _ = child.wait(); });
        Ok("launched")
        }
    }).await.map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_identity_requires_an_explicit_github_repository() {
        assert_eq!(parse_package_marker(r#"{"schema":1,"sourceUrl":"https://github.com/lgg/Updainium"}"#).unwrap(), "https://github.com/lgg/Updainium");
        for bad in ["1", r#"{"schema":2,"sourceUrl":"https://github.com/a/b"}"#,
            r#"{"schema":1,"sourceUrl":"https://github.com/a/b?token=secret"}"#,
            r#"{"schema":1,"sourceUrl":"https://example.com/a/b"}"#] {
            assert!(parse_package_marker(bad).is_err());
        }
    }

    #[cfg(windows)]
    #[test]
    fn equivalent_windows_path_spellings_share_a_lock() {
        let first = directory_lock("D:\\Apps\\Test").unwrap();
        let second = directory_lock("d:/apps/test/").unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        let other = directory_lock("D:\\Apps\\Other").unwrap();
        assert!(!Arc::ptr_eq(&first, &other));
    }
}

#[cfg(test)]
mod automatic_readiness_tests{
    use super::*;
    #[test]fn unknown_running_state_does_not_authorize_unattended_install(){
        let state=|running:Option<bool>|PortableState{version:Some("1".into()),executable:Some("app".into()),rollback:false,snapshots:vec![],is_self:None,running,process_ids:vec![],cleanup_pending:None};
        assert!(require_stopped_version(&state(Some(false)),"1").is_ok());
        assert!(require_stopped_version(&state(None),"1").is_err());
        assert!(require_stopped_version(&state(Some(true)),"1").is_err());
        assert!(require_stopped_version(&state(Some(false)),"2").is_err());
    }
}

#[cfg(test)]mod reviewed_lifecycle_tests{
    use super::*;
    #[test]fn rollback_requires_exact_current_observation_and_unique_snapshot(){
        let mut state=PortableState{version:Some("2".into()),executable:Some("app".into()),rollback:true,snapshots:vec![RollbackSnapshot{id:"snap".into(),version:"1".into()}],is_self:None,running:None,process_ids:vec![],cleanup_pending:None};
        assert!(require_rollback_review(&state,Some("2"),"snap","1").is_ok());
        assert!(require_rollback_review(&state,Some("3"),"snap","1").is_err());
        assert!(require_rollback_review(&state,Some("2"),"snap","0").is_err());
        assert!(require_rollback_review(&state,Some("2"),"other","1").is_err());
        state.version=None;state.executable=None;
        assert!(require_rollback_review(&state,None,"snap","1").is_ok());
        state.snapshots.push(RollbackSnapshot{id:"snap".into(),version:"1".into()});
        assert!(require_rollback_review(&state,None,"snap","1").is_err());
    }
    #[test]fn expected_absence_must_be_explicit(){
        use serde_json::json;
        assert_eq!(reviewed_version(&json!({"version":null})).unwrap(),None);
        assert_eq!(reviewed_version(&json!({"version":"v1"})).unwrap(),Some("v1"));
        for value in [json!({}),json!(null),json!({"version":false}),json!({"version":" "}),json!({"version":"v1","other":1})]{assert!(reviewed_version(&value).is_err());}
    }
}

#[cfg(test)]
mod retention_limits_tests {
    use super::{validate_retention,validate_retention_budget};
    #[test]
    fn retention_defaults_and_exact_bounds() {
        assert_eq!(validate_retention(None).unwrap(),1);
        for count in 1..=5 { assert_eq!(validate_retention(Some(count)).unwrap(),count); }
        for count in [0,6,255] { assert!(validate_retention(Some(count)).is_err()); }
        assert_eq!(validate_retention_budget(None).unwrap(),16);
        for budget in [1,16,128] { assert_eq!(validate_retention_budget(Some(budget)).unwrap(),budget); }
        for budget in [0,129,u16::MAX] { assert!(validate_retention_budget(Some(budget)).is_err()); }
    }
}

// Attempted entries that remain are moved behind unattempted entries. The
// order is persisted in the existing manifest, so restarts do not reset fairness.
#[cfg(any(target_os="linux",target_os="macos"))]
fn rotate_retired<T>(entries:&mut Vec<T>,attempted:usize){
    let count=attempted.min(entries.len());entries.rotate_left(count);
}
#[cfg(all(test,any(target_os="linux",target_os="macos")))]
#[test]
fn retired_rotation_preserves_blocked_entries_and_advances(){
    let mut rows=vec!["blocked-a","blocked-b","eligible-c","eligible-d"];
    rotate_retired(&mut rows,2);
    assert_eq!(rows,vec!["eligible-c","eligible-d","blocked-a","blocked-b"]);
    rotate_retired(&mut rows,1);
    assert_eq!(rows,vec!["eligible-d","blocked-a","blocked-b","eligible-c"]);
}
