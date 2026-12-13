use serde::Serialize;
use sha2::{Sha256,Digest};
use serde_json::{json, Value};
use std::{fs, io::{Read, Write}, path::{Path, PathBuf}, time::{SystemTime, UNIX_EPOCH}};
use crate::external::{API_VERSION, repository_url, valid_id};

const MAX_SETTINGS: u64 = 64 * 1024 * 1024;
const STALE_MS: u64 = 24 * 60 * 60 * 1000;
const IDENTIFIER: &str = "com.livrasand.updainium";

#[cfg(any(windows, test))]
fn portable_config_dir(executable: &Path) -> Option<PathBuf> {
    let directory = executable.parent()?;
    if directory.join("updainium.portable").is_file() {
        Some(directory.join("app-data"))
    } else {
        None
    }
}

pub fn config_dir() -> Result<PathBuf, String> {
    if let Some(path) = std::env::var_os("UPDAINIUM_CONFIG_DIR") {
        let path = PathBuf::from(path);
        if path.is_absolute() { return Ok(path); }
        return Err("UPDAINIUM_CONFIG_DIR must be absolute.".into());
    }
    device_config_dir()
}
pub(crate) fn device_config_dir()->Result<PathBuf,String>{
    #[cfg(target_os = "windows")]
    if let Some(directory) = std::env::current_exe().ok().as_deref().and_then(portable_config_dir) {
        return Ok(directory);
    }
    account_config_dir()
}
/// Credential vault entries are account-wide, even when the executable is portable.
pub(crate) fn account_config_dir()->Result<PathBuf,String>{
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    base.map(|p| p.join(IDENTIFIER)).ok_or_else(|| "Cannot locate application configuration.".into())
}

/// One writer per device catalog. The operating system releases the lease when
/// the process exits, including crashes. Never unlink the lease file.
pub(crate) struct CatalogLease { _file: fs::File }
pub(crate) const CATALOG_BUSY:&str="Catalog writer is busy.";
impl CatalogLease {
    pub(crate) fn acquire_wait(directory:&Path,budget:std::time::Duration)->Result<Self,String>{
        let started=std::time::Instant::now();
        loop{
            match Self::acquire(directory){
                Ok(lease)=>return Ok(lease),
                Err(error) if error=="Catalog writer is busy."=>{
                    let remaining=budget.saturating_sub(started.elapsed());
                    if remaining.is_zero(){return Err(CATALOG_BUSY.into());}
                    std::thread::sleep(remaining.min(std::time::Duration::from_millis(250)));
                },
                Err(error)=>return Err(error),
            }
        }
    }
    pub(crate) fn acquire(directory:&Path)->Result<Self,String>{
        fs::create_dir_all(directory).map_err(|_|"Cannot create catalog directory.")?;
        let path=directory.join(".catalog-writer.lock");
        let mut options=fs::OpenOptions::new();
        options.read(true).write(true).create(true);
        #[cfg(unix)] {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
        }
        #[cfg(windows)] {
            use std::os::windows::fs::OpenOptionsExt;
            options.share_mode(0).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
        }
        let file=options.open(&path).map_err(|e|{
            if matches!(e.raw_os_error(),Some(32|33)) {"Catalog writer is busy.".to_owned()}else{"Cannot open catalog writer lease.".to_owned()}
        })?;
        let meta=file.metadata().map_err(|_|"Cannot inspect catalog writer lease.")?;
        if !meta.is_file(){return Err("Invalid catalog writer lease.".into());}
        #[cfg(windows)] {
            use std::os::windows::{fs::MetadataExt,io::AsRawHandle};
            use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
            let mut identity:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
            if meta.file_attributes()&0x400!=0||unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut identity)}==0||identity.nNumberOfLinks!=1{return Err("Invalid or linked catalog writer lease.".into());}
        }
        #[cfg(unix)] {
            use std::os::{fd::AsRawFd,unix::fs::MetadataExt};
            if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o077!=0||meta.nlink()!=1{return Err("Catalog writer lease is not an owner-only regular file.".into());}
            if unsafe{libc::flock(file.as_raw_fd(),libc::LOCK_EX|libc::LOCK_NB)}!=0 {
                let error=std::io::Error::last_os_error();
                return Err(if error.kind()==std::io::ErrorKind::WouldBlock{"Catalog writer is busy."}else{"Cannot acquire catalog writer lease."}.into());
            }
            let named=fs::symlink_metadata(&path).map_err(|_|"Catalog writer lease path disappeared.")?;
            if !named.is_file()||named.dev()!=meta.dev()||named.ino()!=meta.ino()||named.nlink()!=1{return Err("Catalog writer lease changed during admission.".into());}
        }
        Ok(Self{_file:file})
    }
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[cfg(windows)]
pub(crate) fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    move_file_windows(from,to,true)
}
#[cfg(windows)]
fn move_file_windows(from: &Path,to: &Path,replace:bool)->std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" { fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32; }
    let from: Vec<_> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<_> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // MOVEFILE_WRITE_THROUGH, optionally MOVEFILE_REPLACE_EXISTING.
    let flags=0x8|if replace{0x1}else{0};
    for attempt in 0..5 {
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), flags) } != 0 { return Ok(()); }
        let err = std::io::Error::last_os_error();
        if attempt == 4 || !matches!(err.raw_os_error(), Some(5 | 32 | 33)) { return Err(err); }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    unreachable!()
}
#[cfg(not(windows))]
pub(crate) fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> { fs::rename(from, to) }

/// Publish a newly chosen file without replacing a destination that appeared
/// after review. Unsupported filesystems fail closed rather than using rename.
#[cfg(windows)]
pub(crate) fn publish_new_file(from:&Path,to:&Path)->std::io::Result<()>{
    move_file_windows(from,to,false)
}
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) fn publish_new_file(from:&Path,to:&Path)->std::io::Result<()>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let convert=|p:&Path|CString::new(p.as_os_str().as_bytes()).map_err(|_|std::io::Error::new(std::io::ErrorKind::InvalidInput,"Invalid publication path."));
    let from=convert(from)?;let to=convert(to)?;
    #[cfg(target_os="linux")]
    let result=unsafe{libc::syscall(libc::SYS_renameat2,libc::AT_FDCWD,from.as_ptr(),libc::AT_FDCWD,to.as_ptr(),libc::RENAME_NOREPLACE)};
    #[cfg(target_os="macos")]
    let result=unsafe{libc::renamex_np(from.as_ptr(),to.as_ptr(),libc::RENAME_EXCL)};
    if result==0{Ok(())}else{Err(std::io::Error::last_os_error())}
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
pub(crate) fn publish_new_file(_: &Path,_: &Path)->std::io::Result<()>{
    Err(std::io::Error::new(std::io::ErrorKind::Unsupported,"Exclusive file publication unavailable."))
}

fn read_settings_bytes(directory: &Path) -> Result<Option<Vec<u8>>, String> {
    let path=directory.join("settings.json");
    // Readers hold a snapshot of the opened file, not a lease on its name.
    // Atomic replacement may legitimately change the path while we read.
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)] {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)] {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1 | 2 | 4).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = match options.open(&path) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot read settings: {e}")),
    };
    let meta = file.metadata().map_err(|e| format!("Cannot inspect settings: {e}"))?;
    if !meta.is_file() { return Err("Settings must be a regular file.".into()); }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return Err("Linked settings are not supported.".into()); }
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_SETTINGS { return Err("Settings exceed the size limit.".into()); }
    Ok(Some(bytes))
}

pub fn read_settings(directory: &Path) -> Result<Option<String>, String> {
    read_settings_bytes(directory)?.map(|bytes| String::from_utf8(bytes)
        .map_err(|_| "Settings contain invalid UTF-8.".to_owned())).transpose()
}

/// Exact byte revision, including invalid UTF-8, and a distinct missing-file
/// state. Never treat a read error as an absent catalog.
fn revision(bytes:Option<&[u8]>)->String{
    bytes.map(|value|format!("{:x}",Sha256::digest(value))).unwrap_or_else(||"missing".into())
}
pub(crate) fn content_revision(content:&str)->String{revision(Some(content.as_bytes()))}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct SettingsSnapshot{
    content:Option<String>,
    revision:String,
    invalid_utf8:bool,
}
pub(crate) fn settings_snapshot(directory:&Path)->Result<SettingsSnapshot,String>{
    let bytes=read_settings_bytes(directory)?;
    let revision=revision(bytes.as_deref());
    let (content,invalid_utf8)=match bytes{
        None=>(None,false),
        Some(bytes)=>match String::from_utf8(bytes){Ok(text)=>(Some(text),false),Err(_)=>(None,true)}
    };
    Ok(SettingsSnapshot{content,revision,invalid_utf8})
}
pub(crate) fn settings_revision(directory:&Path)->Result<String,String>{Ok(revision(read_settings_bytes(directory)?.as_deref()))}
pub(crate) fn require_revision(directory:&Path,expected:&str)->Result<(),String>{
    if revision(read_settings_bytes(directory)?.as_deref())!=expected{
        return Err("Settings changed on disk. Restart Updainium and review the current catalog before saving again.".into());
    }
    Ok(())
}
#[cfg(test)]
pub fn recover_settings(directory: &Path, content: &str) -> Result<Option<String>, String> {
    let expected=settings_snapshot(directory)?.revision;
    recover_settings_checked(directory,content,&expected)
}
pub(crate) fn recover_settings_checked(directory:&Path,content:&str,expected:&str)->Result<Option<String>,String>{
    let bytes=read_settings_bytes(directory)?;
    if revision(bytes.as_deref())!=expected{return Err("Settings changed before recovery. Restart and review the current catalog.".into());}
    let recovery = if let Some(bytes) = bytes {
        use std::sync::atomic::{AtomicU64, Ordering};
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let filename = format!("settings-recovery-{}-{}-{}.json", std::process::id(), now_ms(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = directory.join(&filename);
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
        let mut file = options.open(&path).map_err(|e| e.to_string())?;
        if let Err(e) = file.write_all(&bytes).and_then(|_| file.sync_all()) {
            drop(file);
            let _ = fs::remove_file(path);
            return Err(e.to_string());
        }
        Some(filename)
    } else { None };
    write_settings_checked(directory,content,expected)?;
    Ok(recovery)
}

#[cfg(test)]
pub fn write_settings_atomic(directory: &Path, content: &str) -> Result<(), String> {
    let expected=settings_snapshot(directory)?.revision;
    write_settings_checked(directory,content,&expected).map(|_|())
}
pub(crate) fn write_settings_checked(directory:&Path,content:&str,expected:&str)->Result<String,String>{
    if content.len() as u64 > MAX_SETTINGS { return Err("Settings exceed the size limit.".into()); }
    let value: Value = serde_json::from_str(content).map_err(|_| "Invalid settings JSON.")?;
    if value["version"] != 1 { return Err("Invalid settings schema.".into()); }
    let sources = value["sources"].as_array().ok_or("Invalid settings schema.")?;
    if sources.len() > 1000 { return Err("Library exceeds the source limit.".into()); }
    let mut ids = std::collections::HashSet::new();
    for row in sources {
        let id = row["id"].as_str().filter(|id| valid_id(id)).ok_or("Invalid application ID.")?;
        if !ids.insert(id) { return Err("Library contains ambiguous duplicate application IDs.".into()); }
    }
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    let path=directory.join("settings.json");
    match fs::symlink_metadata(&path){
        Ok(_)=>crate::check_regular_file(&path)?,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(format!("Cannot inspect settings: {e}")),
    }
    require_revision(directory,expected)?;
    crate::package_managers::guard_native_catalog_write(directory,&value)?;
    let _shortcut_guard=crate::shortcuts::guard_catalog_write(directory,&value)?;
    let next_revision=content_revision(content);
    if next_revision==expected {
        require_revision(directory,expected)?;
        return Ok(next_revision);
    }
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = directory.join(format!(".settings-{}-{}-{}.tmp", std::process::id(), now_ms(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    let result = (|| -> Result<String,String> {
        file.write_all(content.as_bytes()).map_err(|e|e.to_string())?;
        file.sync_all().map_err(|e|e.to_string())?;
        drop(file);
        // Recheck after staging as well as before any side effects. The
        // process-wide CatalogLease serializes all cooperating app writers;
        // arbitrary external editors do not participate in that lease.
        require_revision(directory,expected)?;
        replace_file(&temp,&path).map_err(|e|e.to_string())?;
        #[cfg(unix)] { fs::File::open(directory).and_then(|file|file.sync_all()).map_err(|e|format!("Settings were replaced but directory durability could not be confirmed: {e}"))?; }
        Ok(next_revision)
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
struct Entry {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    package_identity: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    installation_origin:Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    update_authority:Option<String>,
    lifecycle_allowed:bool,
    policy_blocked:bool,
    ignored:bool,
    installed_version: Option<String>,
    latest_version: Option<String>,
    update_state: &'static str,
    portable: bool,
    last_checked_at: Option<u64>,
    stale: bool,
}
fn safe_text(value: &Value, max: usize) -> Option<String> {
    let v = value.as_str()?;
    if v.is_empty() || v.len() > max || v.chars().any(char::is_control) { return None; }
    Some(v.to_owned())
}
fn credential_marker(value:&str)->bool{
    let lower=value.to_ascii_lowercase();
    ["ghp_","gho_","ghu_","ghs_","ghr_","github_pat_","glpat-","bearer "].iter().any(|prefix|lower.contains(prefix))
}
/// Public CLI evidence is deliberately narrower than native display text.
/// Preserve complete version identities when safe; never truncate into a
/// different version or turn a withheld observation into verified absence.
pub(crate) fn public_version(value:&str,native:bool,opaque:bool)->bool{
    if value.is_empty()||value.len()>256||!value.is_ascii()||!value.as_bytes()[0].is_ascii_alphanumeric()||value.trim()!=value||credential_marker(value)||value.as_bytes().get(1)==Some(&b':')&&value.as_bytes()[0].is_ascii_alphabetic(){return false;}
    if value.bytes().all(|b|b.is_ascii_alphanumeric()||b".+~:_-".contains(&b)||native&&b==b','){return true;}
    if native||!opaque{return false;}
    let lower=value.to_ascii_lowercase();
    value.bytes().all(|b|b.is_ascii_alphanumeric()||b" .+~_-/".contains(&b))&&
        !value.split('/').any(|p|p.is_empty()||matches!(p,"."|".."))&&
        !["token","secret","password"].iter().any(|p|lower.contains(p))
}
fn safe_source_url(value: &Value) -> Option<String> {
    let raw = value.as_str()?;
    if credential_marker(raw){return None;}
    let url = repository_url(raw).ok()?;
    if !matches!(url.host_str()?, "github.com" | "gitlab.com" | "codeberg.org") || url.port().is_some() { return None; }
    let parts: Vec<_> = url.path_segments()?.collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'))) { return None; }
    Some(url.to_string())
}
fn public_package_identity(value:&Value)->Option<Value>{
    let manager=safe_text(&value["manager"],32)?;
    if !crate::package_managers::is_manager_id(&manager){return None;}
    let field=|key:&str|safe_text(&value[key],256).filter(|v|!credential_marker(v)&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@:/-".contains(&b))&&!v.split('/').any(|p|matches!(p,"."|"..")));
    let id=field("id")?;let source=field("source")?;let scope=field("scope")?;
    let mut result=json!({"manager":manager,"id":id,"source":source,"scope":scope});
    if manager=="flatpak"{let variant=field("variant")?;if variant.split('/').count()!=2{return None;}result["variant"]=json!(variant);}
    crate::package_managers::valid_package_identity(&result).then_some(result)
}
pub fn enabled_managers(directory:&Path)->Result<Vec<String>,String>{
    let Some(bytes)=read_settings_bytes(directory)? else{return Ok(vec![]);};
    let root:Value=serde_json::from_slice(&bytes).map_err(|_|"Library data is corrupt.")?;
    if !root.is_object()||(!root["version"].is_null()&&root["version"]!=1)||!root["sources"].is_array(){return Err("Unsupported library schema.".into());}
    Ok(enabled_manager_values(&root))
}
fn enabled_manager_values(root:&Value)->Vec<String>{
    let mut values:Vec<String>=root["plugins"]["nativeManagers"].as_array().into_iter().flatten().filter_map(|value|value.as_str()).filter(|id|crate::package_managers::is_manager_id(id)).map(str::to_owned).collect();
    values.sort();values.dedup();values
}
pub(crate) fn catalog_identity_key(source:&Value)->Option<String>{
    if !source["packageIdentity"].is_null(){return crate::package_managers::catalog_identity_key(&source["packageIdentity"]);}
    let url=repository_url(source["url"].as_str()?).ok()?;
    let key=url.as_str().trim_end_matches('/').to_owned();
    Some(if url.host_str()==Some("github.com"){key.to_ascii_lowercase()}else{key})
}
pub(crate) fn duplicate_catalog_keys(sources:&[Value])->std::collections::HashSet<String>{
    let mut seen=std::collections::HashSet::new();let mut duplicate=std::collections::HashSet::new();
    for row in sources{
        if let Some(key)=catalog_identity_key(row){if !seen.insert(key.clone()){duplicate.insert(key);}}
    }
    duplicate
}
fn recent(timestamp: Option<u64>, now: u64) -> bool {
    timestamp.is_some_and(|t| t <= now && now - t <= STALE_MS)
}
fn project(source: &Value, now: u64) -> Option<Entry> {
    let id = safe_text(&source["id"], 128)?;
    if !valid_id(&id) { return None; }
    let name = safe_text(&source["repo"], 1024)?.rsplit('/').next()?.to_owned();
    if name.is_empty()||credential_marker(&name)||name.contains('\\')||name.as_bytes().get(1)==Some(&b':')&&name.as_bytes()[0].is_ascii_alphabetic() { return None; }
    let state = &source["externalStatus"];
    let native_identity=public_package_identity(&source["packageIdentity"]);
    let native=native_identity.is_some();
    let opaque=!native&&source["versionExtractionPattern"].as_str().is_some_and(crate::version_semantics::template_supported);
    let visible=|value:&Value|value.as_str().filter(|v|public_version(v,native,opaque)).map(str::to_owned);
    let latest=visible(&source["version"]);
    let installed=visible(&state["installedVersion"]);
    let withheld=(!source["version"].is_null()&&source["version"].as_str()!=Some("")&&latest.is_none())||
        (!state["installedVersion"].is_null()&&installed.is_none())||
        (!state["latestVersion"].is_null()&&state["latestVersion"].as_str()!=Some("")&&visible(&state["latestVersion"]).is_none());
    let release_at = state["releaseCheckedAt"].as_u64();
    let installed_at = state["installedCheckedAt"].as_u64();
    let release_fresh = recent(release_at, now) && state["releaseSucceeded"] == true
        && state["latestVersion"].as_str() == latest.as_deref();
    let installed_fresh = recent(installed_at, now);
    let expects_native=!source["packageIdentity"].is_null()||source["url"].as_str().is_some_and(|url|url.starts_with("pkg:"));
    let invalid_native=expects_native&&(native_identity.is_none()||!crate::package_managers::valid_catalog_binding(source));
    let invalid_route=invalid_native||!crate::tracked_authority::valid_route_shape(source);
    let confirmed_absence=native&&installed_fresh&&state["installedVersion"].is_null()&&state["updateState"]=="not-installed";
    let stale = withheld || invalid_route || !installed_fresh || (!release_fresh&&!confirmed_absence);
    let tag=if native_identity.is_some(){latest.as_deref()}else{source["releaseTag"].as_str().or(latest.as_deref())};
    let policy_blocked=tag.is_some()&&!crate::version_semantics::policy_allows(source,tag,native_identity.is_some());
    let ignored=crate::version_semantics::policy_ignored(source,now);
    let update_state = if stale { "unknown" } else {
        match state["updateState"].as_str() {
            Some("update-available") if installed.is_some() && latest.is_some()&&!policy_blocked&&!ignored => "update-available",
            Some("up-to-date") if installed.is_some() && latest.is_some() => "up-to-date",
            Some("not-installed") if state["installedVersion"].is_null() => "not-installed",
            _ => "unknown",
        }
    };
    let provenance:Value=serde_json::from_str(include_str!("../../src/lib/inventoryContract.json")).ok()?;
    let installation_origin=source["installationOrigin"].as_str().filter(|v|provenance["origins"].get(*v).is_some()).map(str::to_owned);
    let update_authority=source["updateAuthority"].as_str().filter(|v|provenance["authorities"].get(*v).is_some()).map(str::to_owned);
    Some(Entry {
        installation_origin,update_authority,policy_blocked,ignored,lifecycle_allowed:!invalid_route&&crate::tracked_authority::allowed(source)&&source["trackingOnly"].as_bool()!=Some(true),
        id, name, source_url: if source["privateProvider"].is_null()&&source["privateCatalogOrigin"].is_null(){safe_source_url(&source["url"])}else{None},
        package_identity: native_identity,
        installed_version: installed, latest_version: latest,
        update_state, portable: !invalid_route&&source["portableDirectory"].as_str().is_some_and(|p| !p.is_empty()),
        last_checked_at: release_at, stale,
    })
}

pub fn query(directory: &Path, verb: &str, now: u64) -> Result<Value, String> {
    let Some(bytes) = read_settings_bytes(directory)? else {
        let mut result=json!({"apiVersion":API_VERSION,"state":"missing","total":0,"unknown":0,"updateCount":0,"apps":[]});
        if matches!(verb,"list"|"status"){result["localInventory"]=inventory_section(Ok(json!({"state":"missing","distinctGroupCount":0,"entries":[]})),verb=="list");}
        return Ok(result);
    };
    let root: Value = serde_json::from_slice(&bytes).map_err(|_| "Library data is corrupt.")?;
    if !root.is_object() || (!root["version"].is_null() && root["version"] != 1) { return Err("Unsupported library schema.".into()); }
    let sources = root["sources"].as_array().ok_or("Library sources are missing.")?;
    if sources.len() > 1000 { return Err("Library exceeds the source limit.".into()); }
    let mut ids = std::collections::HashSet::new();
    if sources.iter().filter_map(|row| row["id"].as_str()).any(|id| !ids.insert(id)) {
        return Err("Library contains ambiguous duplicate application IDs.".into());
    }
    let duplicates=duplicate_catalog_keys(sources);
    let mut entries: Vec<_> = sources.iter().filter_map(|source|{
        let mut entry=project(source,now)?;
        if catalog_identity_key(source).is_some_and(|key|duplicates.contains(&key)){
            entry.update_state="unknown";entry.stale=true;entry.lifecycle_allowed=false;
        }
        Some(entry)
    }).collect();
    let enabled=enabled_manager_values(&root);
    for entry in &mut entries{
        if entry.package_identity.as_ref().and_then(|identity|identity["manager"].as_str()).is_some_and(|id|!enabled.iter().any(|value|value==id)){
            entry.update_state="unknown";entry.stale=true;entry.lifecycle_allowed=false;
        }
    }
    entries.sort_by(|a,b| a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.id.cmp(&b.id)));
    let total = entries.len();
    let unknown = entries.iter().filter(|e| e.update_state == "unknown").count();
    let update_count = entries.iter().filter(|e| e.update_state == "update-available").count();
    let data_state = if total != sources.len() || unknown > 0 { "partial" } else { "ready" };
    match verb {
        "updates" => entries.retain(|e| e.update_state == "update-available"),
        "status" => entries.clear(),
        "list" => {}
        _ => return Err("Unknown read-only query.".into()),
    }
    let mut result=json!({"apiVersion":API_VERSION,"state":data_state,"total":total,"unknown":unknown,"updateCount":update_count,"apps":entries});
    if matches!(verb,"list"|"status"){
        let section=inventory_section(project_local_inventory(&root,now),verb=="list");
        if section["state"]=="error"{result["state"]=json!("partial");}
        result["localInventory"]=section;
    }
    Ok(result)
}

/// Separate read-only projection of device-local observations; no paths, native
/// identifiers, URLs, credentials, command fields or execution capabilities.
fn inventory_text(value:&Value,max:usize)->Option<&str>{
    value.as_str().filter(|v|!v.trim().is_empty()&&v.encode_utf16().count()<=max&&!v.chars().any(char::is_control))
}
fn inventory_public_name(name:&str)->Option<&str>{
    let lower=name.to_ascii_lowercase();
    (!credential_marker(name)&&!name.contains('/')&&!name.contains('\\')&&
     !(name.as_bytes().get(1)==Some(&b':')&&name.as_bytes()[0].is_ascii_alphabetic())&&
     !["token=","password=","secret=","token:","password:","secret:"].iter().any(|marker|lower.contains(marker))).then_some(name)
}
pub fn local_inventory(directory:&Path)->Result<Value,String>{
    let Some(bytes)=read_settings_bytes(directory)? else{return Ok(json!({"apiVersion":API_VERSION,"state":"missing","distinctGroupCount":0,"entries":[]}));};
    let root:Value=serde_json::from_slice(&bytes).map_err(|_|"Library data is corrupt.")?;
    if root["version"]!=1||!root["sources"].is_array(){return Err("Unsupported library schema.".into());}
    project_local_inventory(&root,now_ms())
}

const INVENTORY_STALE_MS:u64=7*86_400_000;

// Mirror the frontend's conservative, platform-independent observation grouping.
fn inventory_directory(raw:&str)->Option<String>{
    let bytes=raw.as_bytes();
    let windows=bytes.len()>=3&&bytes[0].is_ascii_alphabetic()&&bytes[1]==b':'&&matches!(bytes[2],b'/'|b'\\');
    let mut path=raw.to_owned();
    if windows{
        path=path.replace('\\',"/");path.replace_range(..1,&raw[..1].to_ascii_uppercase());
        if path[2..].contains(':')||path.split('/').skip(1).any(|p|p.ends_with(['.',' '])){return None;}
    }else if !path.starts_with('/')||path.starts_with("//"){return None;}
    if path.contains('\\')||path.chars().any(char::is_control)||path.split('/').skip(1).any(|p|matches!(p,"."|"..")){return None;}
    let path=path.trim_end_matches('/');
    if path.is_empty()||windows&&path.len()==2||path.contains("//"){None}else{Some(path.to_owned())}
}
fn inventory_section(projected:Result<Value,String>,include_entries:bool)->Value{
    let (state,count,stale,groups,entries)=match projected{
        Ok(result)=>{
            let entries=result["entries"].as_array().cloned().unwrap_or_default();
            let stale=entries.iter().filter(|row|row["stale"]==true).count();
            (result["state"].as_str().unwrap_or("error").to_owned(),json!(entries.len()),json!(stale),result["distinctGroupCount"].clone(),entries)
        },
        Err(_)=>("error".into(),Value::Null,Value::Null,Value::Null,Vec::new()),
    };
    let mut section=json!({"state":state,"observationCount":count,"staleCount":stale,"distinctGroupCount":groups});
    if include_entries{section["entries"]=json!(entries);}
    section
}

fn project_local_inventory(root:&Value,now:u64)->Result<Value,String>{
    let data=&root["plugins"]["localInventory"];
    if data.is_null(){return Ok(json!({"apiVersion":API_VERSION,"state":"ready","distinctGroupCount":0,"entries":[]}));}
    if root["version"]!=1{return Err("Unsupported library schema.".into());}
    let rows=data["entries"].as_array().filter(|a|a.len()<=1000).ok_or("Invalid local inventory schema.")?;
    if data["version"]!=1||serde_json::to_vec(data).map_err(|_|"Invalid local inventory schema.")?.len()>1024*1024{return Err("Invalid local inventory schema.".into());}
    let contract:Value=serde_json::from_str(include_str!("../../src/lib/inventoryContract.json")).map_err(|_|"Invalid inventory contract.")?;
    if contract["version"]!=1{return Err("Unsupported inventory contract.".into());}
    let origins=contract["origins"].as_object().ok_or("Invalid inventory contract.")?;
    let authorities=contract["authorities"].as_object().ok_or("Invalid inventory contract.")?;
    let adapters=contract["adapters"].as_object().ok_or("Invalid inventory contract.")?;
    let mut ids=std::collections::HashSet::new();let mut keys=std::collections::HashSet::new();let mut exact=std::collections::HashSet::new();let mut separate=0usize;let mut entries=Vec::new();
    for row in rows{
        let id=safe_text(&row["id"],42).filter(|v|v.starts_with("local-")&&v.len()==42&&v[6..].bytes().enumerate().all(|(i,b)|if [8,13,18,23].contains(&i){b==b'-'}else{b.is_ascii_digit()||matches!(b,b'a'..=b'f')})).ok_or("Invalid local inventory ID.")?;
        if !ids.insert(id.clone()){return Err("Ambiguous local inventory ID.".into());}
        let adapter=row["adapter"].as_str().filter(|v|adapters.contains_key(*v)).ok_or("Invalid inventory adapter.")?;
        let name=inventory_text(&row["name"],1024).ok_or("Invalid local inventory name.")?;
        let native_id=inventory_text(&row["nativeId"],1024).ok_or("Invalid local inventory native ID.")?;
        let scope=inventory_text(&row["scope"],128).ok_or("Invalid local inventory scope.")?;
        let path=match row.get("path"){Some(v)=>Some(inventory_text(v,4096).ok_or("Invalid local inventory path.")?),None=>None};
        if let Some(v)=row.get("build"){inventory_text(v,256).ok_or("Invalid local inventory build.")?;}
        if !keys.insert((adapter,native_id,scope,path)){return Err("Ambiguous local inventory identity.".into());}
        if let Some((family,directory))=contract["productFamilies"][adapter].as_str().zip(path.and_then(inventory_directory)){exact.insert((family,native_id,scope,directory));}else{separate+=1;}
        let detected=adapters.get(adapter).and_then(Value::as_str).filter(|v|origins.contains_key(*v)).ok_or("Invalid inventory contract.")?;
        let origin=if row.get("originOverride").is_none(){detected}else{row["originOverride"].as_str().filter(|v|origins.contains_key(*v)).ok_or("Invalid inventory origin.")?};
        let authority=if row.get("authorityOverride").is_none(){"unknown"}else{row["authorityOverride"].as_str().filter(|v|authorities.contains_key(*v)).ok_or("Invalid inventory authority.")?};
        let observed_at=row["observedAt"].as_u64().filter(|v|*v>0&&*v<=8_640_000_000_000_000).ok_or("Invalid inventory observation time.")?;
        let evidence=match row.get("evidence"){Some(v)=>Some(v.as_str().filter(|v|contract["evidence"].get(*v).is_some()).ok_or("Invalid local inventory evidence.")?),None=>None};
        entries.push(json!({"evidence":evidence,"id":id,"name":inventory_public_name(name),"adapter":adapter,"origin":origin,"detectedOrigin":detected,"originUserAssigned":!row["originOverride"].is_null(),"authority":authority,"authorityUserAssigned":!row["authorityOverride"].is_null(),"observedAt":observed_at,"stale":observed_at>now||now.saturating_sub(observed_at)>=INVENTORY_STALE_MS,"installedState":"unknown","readOnly":true}));
    }
    Ok(json!({"apiVersion":API_VERSION,"state":"ready","distinctGroupCount":exact.len()+separate,"entries":entries}))
}

/// Bounded, read-only projection of the existing GUI operation history.
pub fn history(directory: &Path, id: Option<&str>) -> Result<Value, String> {
    if id.is_some_and(|id| !valid_id(id)) { return Err("Invalid application ID.".into()); }
    let Some(bytes) = read_settings_bytes(directory)? else {
        return Ok(json!({"apiVersion":API_VERSION,"state":"missing","limit":200,"history":[]}));
    };
    let root: Value = serde_json::from_slice(&bytes).map_err(|_| "Library data is corrupt.")?;
    if !root.is_object() || (!root["version"].is_null() && root["version"] != 1) || !root["sources"].is_array() {
        return Err("Unsupported library schema.".into());
    }
    let empty = Vec::new();
    let rows = if root["operationHistory"].is_null() { &empty } else {
        root["operationHistory"].as_array().ok_or("Invalid operation history.")?
    };
    let mut partial=rows.len()>200;
    let mut result=Vec::new();
    let mut counts=std::collections::HashMap::<&str,usize>::new();
    for row in rows.iter().rev().take(200){if let Some(id)=row["id"].as_str(){*counts.entry(id).or_default()+=1;}}
    for row in rows.iter().rev().take(200) {
        let (Some(entry_id), Some(source_id), Some(operation), Some(outcome), Some(at)) = (
            row["id"].as_str().filter(|v| valid_id(v)),
            row["sourceId"].as_str().filter(|v| valid_id(v)),
            row["operation"].as_str(), row["outcome"].as_str(), row["at"].as_u64()
        ) else { partial = true; continue; };
        if !matches!(operation,"install"|"update"|"rollback"|"uninstall"|"predownload"|"self-update")
            || !matches!(outcome,"completed"|"installer-opened"|"verified"|"failed"|"cancelled"|"downloaded"|"reconciliation-required")
            || counts.get(entry_id)!=Some(&1)||at>8_640_000_000_000_000 { partial = true; continue; }
        if id.is_some_and(|id| id != source_id) { continue; }
        // Never expose sourceRef, raw errors, paths, or arbitrary version text.
        let version = |key: &str| row[key].as_str().filter(|v|public_version(v,true,false));
        let error = row["errorCode"].as_str().filter(|v| matches!(*v,"checksum"|"network"|"rate-limit"|"permission"|"conflict"|"running"|"unsupported"|"cancelled"|"other"));
        result.push(json!({"id":entry_id,"sourceId":source_id,"operation":operation,"outcome":outcome,"at":at,"from":version("from"),"to":version("to"),"errorCode":error}));
    }
    Ok(json!({"apiVersion":API_VERSION,"state":if partial {"partial"} else {"ready"},"limit":200,"history":result}))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(any(unix,windows))]
    #[test]
    fn bounded_lease_retry_does_not_replace_an_active_writer(){
        let dir=std::env::temp_dir().join(format!("updainium-lease-retry-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        let owner=CatalogLease::acquire(&dir).unwrap();
        assert_eq!(CatalogLease::acquire_wait(&dir,std::time::Duration::ZERO).err().as_deref(),Some(CATALOG_BUSY));
        assert!(dir.join(".catalog-writer.lock").is_file());
        drop(owner);
        let next=CatalogLease::acquire_wait(&dir,std::time::Duration::ZERO).unwrap();
        drop(next);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn projection_is_whitelisted_and_stale_is_not_up_to_date() {
        let s = json!({"id":"app-1","repo":"github.com/a/b","url":"https://github.com/a/b",
            "version":"v2","portableDirectory":"C:\\Private","assetUrl":"https://secret",
            "launchEnvironment":"TOKEN=secret","externalStatus":{"installedVersion":"v1","latestVersion":"v2",
            "releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        let e = project(&s, 11).unwrap();
        assert_eq!(e.update_state, "update-available");
        let text = serde_json::to_string(&e).unwrap();
        assert!(!text.contains("secret") && !text.contains("Private"));
        assert_eq!(project(&s, STALE_MS+11).unwrap().update_state, "unknown");
        assert!(safe_source_url(&json!("https://user:secret@github.com/a/b")).is_none());
        assert!(safe_source_url(&json!("https://example.com/a/b")).is_none());
    }
    #[test]
    fn public_version_projection_preserves_native_formats_but_withholds_unsafe_evidence(){
        for value in ["2:1.0-2","1.2.3,build42","1.0.0~rc1+vendor","v1.2.3"]{assert!(public_version(value,true,false),"{value}");}
        for value in ["ghp_secret","glpat-secret","https://host/path","C:\\private","C:private","/home/private","foo\nbar"," 1.0"]{assert!(!public_version(value,true,false),"{value}");}
        assert!(public_version("release/v1.2",false,true));
        assert!(!public_version("release/v1.2",false,false));
        let base=json!({"id":"native","repo":"homebrew/homebrew/cask/app","url":"pkg://homebrew/homebrew%2Fcask%2Fapp?source=cask&scope=prefix","packageIdentity":{"manager":"homebrew","id":"homebrew/cask/app","source":"cask","scope":"prefix"},"version":"1.0,2","externalStatus":{"installedVersion":"1.0,1","latestVersion":"1.0,2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        let native=project(&base,11).unwrap();assert_eq!(native.update_state,"update-available");assert_eq!(native.installed_version.as_deref(),Some("1.0,1"));
        let mut direct=json!({"id":"app","repo":"a/b","url":"https://github.com/a/b","version":"v2","externalStatus":{"installedVersion":"C:\\private","latestVersion":"v2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"not-installed"}});
        let entry=project(&direct,11).unwrap();
        assert_eq!(entry.update_state,"unknown");assert!(entry.installed_version.is_none());assert!(entry.stale);
        direct["externalStatus"]["installedVersion"]=json!("v1");
        direct["version"]=json!("ghp_secret");
        direct["externalStatus"]["latestVersion"]=json!("ghp_secret");
        let entry=project(&direct,11).unwrap();
        assert!(entry.latest_version.is_none());assert_eq!(entry.update_state,"unknown");
        assert!(!serde_json::to_string(&entry).unwrap().contains("ghp_secret"));
        assert!(safe_source_url(&json!("https://github.com/a/ghp_secret")).is_none());
        assert!(public_version(base["version"].as_str().unwrap(),true,false));
    }
    #[test]
    fn cached_offers_respect_current_policy_and_tracking_only_is_not_mutation_authority(){
        let base=json!({"id":"app","repo":"github.com/a/b","url":"https://github.com/a/b","version":"v2","releaseTag":"v2",
            "externalStatus":{"installedVersion":"v1","latestVersion":"v2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        assert_eq!(project(&base,11).unwrap().update_state,"update-available");
        for (key,value) in [("pinnedVersion",json!("v1")),("skippedVersion",json!("2")),("skippedVersions",json!(["v2"])),("skippedVersions",json!("invalid"))]{
            let mut row=base.clone();row[key]=value;let entry=project(&row,11).unwrap();
            assert!(entry.policy_blocked);assert_eq!(entry.update_state,"unknown");
        }
        let mut row=base.clone();row["ignoreIndefinitely"]=json!(true);let entry=project(&row,11).unwrap();
        assert!(entry.ignored);assert_eq!(entry.update_state,"unknown");
        let mut row=base.clone();row["trackingOnly"]=json!(true);
        assert!(!project(&row,11).unwrap().lifecycle_allowed);
    }
    #[test]
    fn native_absence_uses_fresh_inventory_without_a_release_offer(){
        let mut source=json!({"id":"native-1","repo":"winget/Git.Git","url":"pkg://winget/Git.Git?source=winget&scope=user","packageIdentity":{"manager":"winget","id":"Git.Git","source":"winget","scope":"user"},"version":"","externalStatus":{"installedCheckedAt":10,"releaseSucceeded":false,"updateState":"not-installed"}});
        assert_eq!(project(&source,11).unwrap().update_state,"not-installed");
        assert!(!project(&source,11).unwrap().stale);
        assert_eq!(project(&source,STALE_MS+11).unwrap().update_state,"unknown");
        source["externalStatus"]["updateState"]=json!("unknown");
        assert_eq!(project(&source,11).unwrap().update_state,"unknown");
    }
    #[test]
    fn inventory_exact_groups_keep_scope_and_reject_unsafe_paths(){
        let now=1_000_000_000u64;
        let row=|id:&str,adapter:&str,scope:&str,path:&str|json!({"id":id,"name":"Fixture","adapter":adapter,"nativeId":"GameA","scope":scope,"path":path,"observedAt":now});
        let data=json!({"version":1,"sources":[],"plugins":{"localInventory":{"version":1,"entries":[
            row("local-00000000-0000-4000-8000-000000000001","epic","library","D:/Games/Game"),
            row("local-00000000-0000-4000-8000-000000000002","heroic-epic","library","d:\\Games\\Game"),
            row("local-00000000-0000-4000-8000-000000000003","epic","system","D:/Games/Game")
        ]}}});
        let result=project_local_inventory(&data,now).unwrap();
        assert_eq!(result["distinctGroupCount"],2);assert_eq!(result["entries"].as_array().unwrap().len(),3);
        assert!(!result.to_string().contains("Games/Game"));
        for path in ["D:/","/","//remote/share","D:/Games//Game","D:/../other","D:/Games./Game","D:/Games/Game:stream"]{assert!(inventory_directory(path).is_none(),"{path}");}
    }
    #[test]
    fn local_inventory_projection_has_no_device_paths_or_execution_bindings(){
        for name in ["https://host/private","C:private","C:\\private","ghp_secret","TOKEN=secret","Bearer private"]{assert!(inventory_public_name(name).is_none());}
        assert_eq!(inventory_public_name("Example Application"),Some("Example Application"));
        assert!(inventory_text(&json!("bad\u{0085}name"),1024).is_none());
        let dir=std::env::temp_dir().join(format!("updainium-inventory-projection-{}-{}",std::process::id(),now_ms()));
        fs::create_dir_all(&dir).unwrap();
        let data=json!({"version":1,"sources":[],"plugins":{"localInventory":{"version":1,"entries":[{"id":"local-00000000-0000-4000-8000-000000000001","name":"Fixture","adapter":"steam","nativeId":"private-native-id","scope":"library","path":"/private/path","url":"https://private.example/a/b","command":"private-command","observedAt":now_ms(),"authorityOverride":"vendor"}]}}});
        write_settings_atomic(&dir,&data.to_string()).unwrap();
        let result=local_inventory(&dir).unwrap();
        let row=&result["entries"][0];
        assert_eq!(row["origin"],"steam");assert_eq!(row["authority"],"vendor");assert_eq!(row["installedState"],"unknown");assert_eq!(row["readOnly"],true);
        assert!(!result.to_string().contains("private"));
        let now=data["plugins"]["localInventory"]["entries"][0]["observedAt"].as_u64().unwrap();
        let list=query(&dir,"list",now).unwrap();
        assert_eq!(list["total"],0);assert_eq!(list["updateCount"],0);assert_eq!(list["apps"],json!([]));
        assert_eq!(list["localInventory"]["distinctGroupCount"],1);
        assert_eq!(list["localInventory"]["observationCount"],1);assert_eq!(list["localInventory"]["staleCount"],0);
        assert_eq!(list["localInventory"]["entries"][0]["readOnly"],true);
        assert!(!list.to_string().contains("private"));
        let status=query(&dir,"status",now+INVENTORY_STALE_MS).unwrap();
        assert_eq!(status["localInventory"]["staleCount"],1);
        assert!(status["localInventory"].get("entries").is_none());
        let future=query(&dir,"list",now.saturating_sub(7*86_400_000)).unwrap();
        assert_eq!(future["localInventory"]["entries"][0]["stale"],true);
        assert!(query(&dir,"updates",now).unwrap().get("localInventory").is_none());
        let mut duplicate=data.clone();
        let rows=duplicate["plugins"]["localInventory"]["entries"].as_array_mut().unwrap();
        let mut copy=rows[0].clone();
        copy["id"]=json!("local-00000000-0000-4000-8000-000000000002");
        rows.push(copy);
        write_settings_atomic(&dir,&duplicate.to_string()).unwrap();
        assert!(local_inventory(&dir).is_err());
        let partial=query(&dir,"list",now).unwrap();
        assert_eq!(partial["state"],"partial");assert_eq!(partial["localInventory"]["state"],"error");
        assert!(partial["localInventory"]["observationCount"].is_null());assert_eq!(partial["localInventory"]["entries"],json!([]));
        for (field,value) in [("scope",json!(" ")),("path",Value::Null),("evidence",json!("invalid")),("originOverride",Value::Null)]{
            let mut invalid=data.clone();
            invalid["plugins"]["localInventory"]["entries"][0][field]=value;
            write_settings_atomic(&dir,&invalid.to_string()).unwrap();
            assert!(local_inventory(&dir).is_err(),"{field}");
        }
        let mut gdk=data.clone();
        let entry=&mut gdk["plugins"]["localInventory"]["entries"][0];
        entry["adapter"]=json!("xbox-gdk");
        entry["evidence"]=json!("gdk-association");
        entry.as_object_mut().unwrap().remove("authorityOverride");
        write_settings_atomic(&dir,&gdk.to_string()).unwrap();
        let result=local_inventory(&dir).unwrap();
        assert_eq!(result["entries"][0]["origin"],"unknown");
        assert_eq!(result["entries"][0]["authority"],"unknown");
        assert_eq!(result["entries"][0]["evidence"],"gdk-association");
        assert!(!result.to_string().contains("private"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn private_catalog_provenance_redacts_url_independently_of_authentication(){
        let mut source=json!({"id":"app-1","repo":"github.com/owner/example","url":"https://github.com/owner/example","privateCatalogOrigin":true});
        assert!(project(&source,0).unwrap().source_url.is_none());
        source["privateCatalogOrigin"]=json!(false);
        assert!(project(&source,0).unwrap().source_url.is_none());
        source.as_object_mut().unwrap().remove("privateCatalogOrigin");
        assert_eq!(project(&source,0).unwrap().source_url.as_deref(),Some("https://github.com/owner/example"));
    }
    #[test]
    fn native_projection_is_allowlisted_and_private_url_not_exported(){
        let source=json!({"id":"native-1","repo":"winget/Git.Git","url":"https://github.com/private/repo","privateProvider":"github","packageIdentity":{"manager":"winget","id":"Git.Git","source":"winget","scope":"user","token":"secret"}});
        let entry=project(&source,0).unwrap();assert!(entry.source_url.is_none());assert_eq!(entry.package_identity.unwrap(),json!({"manager":"winget","id":"Git.Git","source":"winget","scope":"user"}));
        assert_eq!(enabled_manager_values(&json!({"plugins":{"nativeManagers":["winget","evil","winget"]}})),vec!["winget"]);
    }
    #[test]
    fn portable_directory_is_selected_even_before_first_gui_launch() {
        let dir = std::env::temp_dir().join(format!("updainium-portable-config-test-{}-{}",std::process::id(),now_ms()));
        fs::create_dir_all(&dir).unwrap();
        let executable = dir.join("updainium-cli.exe");
        assert_eq!(portable_config_dir(&executable), None);
        fs::write(dir.join("updainium.portable"), "1").unwrap();
        assert_eq!(portable_config_dir(&executable), Some(dir.join("app-data")));
        assert!(!dir.join("app-data").exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn recovery_preserves_original_bytes_and_read_errors_are_not_missing() {
        let dir = std::env::temp_dir().join(format!("updainium-recovery-test-{}-{}",std::process::id(),now_ms()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(read_settings(&dir).unwrap(), None);
        let path = dir.join("settings.json");
        fs::create_dir(&path).unwrap();
        assert!(read_settings(&dir).is_err());
        assert!(recover_settings(&dir, r#"{"version":1,"sources":[]}"#).is_err());
        fs::remove_dir(&path).unwrap();
        let original = b"{broken\xff";
        fs::write(&path, original).unwrap();
        assert!(read_settings(&dir).is_err());
        let name = recover_settings(&dir, r#"{"version":1,"sources":[]}"#).unwrap().unwrap();
        assert_eq!(fs::read(dir.join(name)).unwrap(), original);
        assert!(read_settings(&dir).unwrap().unwrap().contains("\"sources\":[]"));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn history_projection_is_bounded_and_does_not_expose_local_metadata() {
        let dir = std::env::temp_dir().join(format!("updainium-history-test-{}-{}",std::process::id(),now_ms()));
        fs::create_dir_all(&dir).unwrap();
        assert_eq!(history(&dir,None).unwrap()["state"],"missing");
        let value = json!({"version":1,"sources":[],"operationHistory":[
            {"id":"old","sourceId":"a","operation":"install","outcome":"completed","at":1,"sourceRef":"private.example/a/b","from":"https://secret","to":"v2","error":"private-path"},
            {"id":"bad","sourceId":"a","operation":"update","outcome":"made-up","at":2},
            {"id":"new","sourceId":"b","operation":"update","outcome":"reconciliation-required","at":3,"errorCode":"conflict"}
        ]});
        write_settings_atomic(&dir,&value.to_string()).unwrap();
        let data=history(&dir,None).unwrap();
        assert_eq!(data["state"],"partial");
        assert_eq!(data["history"][0]["id"],"new");
        assert_eq!(data["history"][1]["to"],"v2");
        assert!(data["history"][1]["from"].is_null());
        let serialized=data.to_string();
        assert!(!serialized.contains("private")&&!serialized.contains("secret"));
        assert_eq!(history(&dir,Some("a")).unwrap()["history"].as_array().unwrap().len(),1);
        let mut repeated=value.clone();repeated["operationHistory"].as_array_mut().unwrap().push(value["operationHistory"][0].clone());
        write_settings_atomic(&dir,&repeated.to_string()).unwrap();
        let result=history(&dir,None).unwrap();assert_eq!(result["state"],"partial");assert!(result["history"].as_array().unwrap().iter().all(|row|row["id"]!="old"));
        write_settings_atomic(&dir,&value.to_string()).unwrap();
        let duplicate = json!({"version":1,"sources":[{"id":"a"},{"id":"a"}]}).to_string();
        assert!(write_settings_atomic(&dir,&duplicate).is_err());
        assert_eq!(history(&dir,None).unwrap(),data);
        fs::write(dir.join("settings.json"),duplicate).unwrap();
        assert!(query(&dir,"list",100).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn ambiguous_bindings_are_not_projected_as_actionable_updates(){
        let native=json!({"id":"native","repo":"winget/Git.Git","url":"pkg://winget/Git.Git?source=winget&scope=user","packageIdentity":{"manager":"winget","id":"Git.Git","source":"winget","scope":"user"},"version":"2","externalStatus":{"installedVersion":"1","latestVersion":"2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        assert!(project(&native,11).unwrap().lifecycle_allowed);
        let mut invalid=native.clone();invalid["id"]=json!("invalid");invalid["url"]=json!("https://github.com/a/b");
        let projected=project(&invalid,11).unwrap();assert_eq!(projected.update_state,"unknown");assert!(!projected.lifecycle_allowed);
        let mut alias=native.clone();alias["id"]=json!("alias");alias["packageIdentity"]["id"]=json!("git.git");alias["repo"]=json!("winget/git.git");alias["url"]=json!("pkg://winget/git.git?source=winget&scope=user");
        assert_eq!(catalog_identity_key(&native),catalog_identity_key(&alias));
        assert_eq!(duplicate_catalog_keys(&[native.clone(),invalid,alias]).len(),1);
        let direct=json!({"id":"a","repo":"a/b","url":"https://github.com/a/b","version":"2","externalStatus":{"installedVersion":"1","latestVersion":"2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        let mut bad=direct.clone();bad["trackingOnly"]=json!(true);bad["portableDirectory"]=json!("/apps");assert_eq!(project(&bad,11).unwrap().update_state,"unknown");
        let mut duplicate=direct.clone();duplicate["id"]=json!("b");duplicate["url"]=json!("https://github.com/A/B/");
        let dir=std::env::temp_dir().join(format!("updainium-cli-duplicates-{}-{}",std::process::id(),now_ms()));
        fs::create_dir(&dir).unwrap();
        write_settings_atomic(&dir,&json!({"version":1,"sources":[direct,duplicate]}).to_string()).unwrap();
        let data=query(&dir,"list",11).unwrap();
        assert_eq!(data["state"],"partial");assert_eq!(data["updateCount"],0);assert_eq!(data["unknown"],2);
        assert!(data["apps"].as_array().unwrap().iter().all(|row|row["lifecycleAllowed"]==false));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn malformed_native_identity_is_not_a_confirmed_update() {
        let source=json!({"id":"a","repo":"winget/app","url":"pkg:invalid","version":"v2","packageIdentity":{"manager":"unknown"},"externalStatus":{"installedVersion":"v1","latestVersion":"v2","releaseCheckedAt":10,"installedCheckedAt":10,"releaseSucceeded":true,"updateState":"update-available"}});
        assert_eq!(project(&source,11).unwrap().update_state,"unknown");
    }
    #[test]
    fn invalid_source_ids_and_oversized_catalogs_do_not_replace_settings() {
        let dir = std::env::temp_dir().join(format!("updainium-settings-bounds-{}-{}",std::process::id(),now_ms()));
        let initial = r#"{"version":1,"sources":[]}"#;
        write_settings_atomic(&dir,initial).unwrap();
        for id in ["", "constructor", "__proto__", "../a"] {
            assert!(write_settings_atomic(&dir,&json!({"version":1,"sources":[{"id":id}]}).to_string()).is_err());
        }
        let oversized: Vec<_> = (0..1001).map(|i|json!({"id":format!("source-{i}")})).collect();
        let data = json!({"version":1,"sources":oversized}).to_string();
        assert!(write_settings_atomic(&dir,&data).is_err());
        assert_eq!(read_settings(&dir).unwrap().as_deref(),Some(initial));
        fs::write(dir.join("settings.json"),data).unwrap();
        assert!(query(&dir,"list",100).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn linked_settings_are_neither_read_nor_replaced() {
        let dir = std::env::temp_dir().join(format!("updainium-settings-link-{}-{}",std::process::id(),now_ms()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("original.json");
        fs::write(&target,b"original").unwrap();
        std::os::unix::fs::symlink(&target,dir.join("settings.json")).unwrap();
        assert!(read_settings(&dir).is_err());
        assert!(write_settings_atomic(&dir,r#"{"version":1,"sources":[]}"#).is_err());
        assert_eq!(fs::read(&target).unwrap(),b"original");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn exact_revision_protects_creation_save_and_recovery(){
        let dir=std::env::temp_dir().join(format!("updainium-settings-revision-{}-{}",std::process::id(),now_ms()));
        let _lease=CatalogLease::acquire(&dir).unwrap();
        let initial=r#"{"version":1,"sources":[]}"#;
        let next=r#"{"version":1,"sources":[],"plugins":{"changed":true}}"#;
        let missing=settings_snapshot(&dir).unwrap();
        assert_eq!(missing.revision,"missing");assert!(!missing.invalid_utf8);
        let first=write_settings_checked(&dir,initial,&missing.revision).unwrap();
        assert_eq!(first,content_revision(initial));
        let before=fs::metadata(dir.join("settings.json")).unwrap().modified().unwrap();
        assert_eq!(write_settings_checked(&dir,initial,&first).unwrap(),first);
        assert_eq!(fs::metadata(dir.join("settings.json")).unwrap().modified().unwrap(),before);
        assert!(write_settings_checked(&dir,next,&missing.revision).is_err());
        let next_rev=write_settings_checked(&dir,next,&first).unwrap();
        assert!(write_settings_checked(&dir,initial,&first).is_err());
        assert_eq!(settings_snapshot(&dir).unwrap().revision,next_rev);
        fs::write(dir.join("settings.json"),b"broken\xff").unwrap();
        let invalid=settings_snapshot(&dir).unwrap();
        assert!(invalid.invalid_utf8&&invalid.content.is_none());
        assert!(recover_settings_checked(&dir,initial,&next_rev).is_err());
        assert_eq!(fs::read(dir.join("settings.json")).unwrap(),b"broken\xff");
        let backup=recover_settings_checked(&dir,initial,&invalid.revision).unwrap().unwrap();
        assert_eq!(fs::read(dir.join(backup)).unwrap(),b"broken\xff");
        drop(_lease);fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn query_missing_corrupt_and_concurrent_atomic_writes() {
        let dir = std::env::temp_dir().join(format!("updainium-query-test-{}-{}",std::process::id(),now_ms()));
        assert_eq!(query(&dir,"list",100).unwrap()["state"],"missing");
        write_settings_atomic(&dir,r#"{"version":1,"sources":[]}"#).unwrap();
        let other = dir.clone();
        let reader = std::thread::spawn(move || {
            for _ in 0..50 { assert_eq!(query(&other,"list",100).unwrap()["state"],"ready"); }
        });
        for _ in 0..20 { write_settings_atomic(&dir,r#"{"version":1,"sources":[]}"#).unwrap(); }
        reader.join().unwrap();
        fs::write(dir.join("settings.json"),"{broken").unwrap();
        assert!(query(&dir,"list",100).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}

#[cfg(test)]
mod cross_process_lease_tests{
    use super::*;
    use std::{process::{Child,Command},time::{Duration,Instant}};
    #[test]
    fn catalog_lease_fixture_child(){
        let Some(root)=std::env::var_os("UPDAINIUM_TEST_LEASE_ROOT")else{return;};
        let root=PathBuf::from(root);
        let _lease=CatalogLease::acquire(&root).expect("fixture lease");
        fs::write(root.join("ready"),b"ready").unwrap();
        let deadline=Instant::now()+Duration::from_secs(15);
        while Instant::now()<deadline&&!root.join("release").exists(){std::thread::sleep(Duration::from_millis(40));}
    }
    #[test]
    fn live_process_contention_and_crash_release_keep_single_writer(){
        struct Fixture{root:PathBuf,child:Child}
        impl Drop for Fixture{
            fn drop(&mut self){
                let _=fs::write(self.root.join("release"),b"release");
                if self.child.try_wait().ok().flatten().is_none(){let _=self.child.kill();}
                let _=self.child.wait();let _=fs::remove_dir_all(&self.root);
            }
        }
        for crash in [false,true]{
            let root=std::env::temp_dir().join(format!("updainium-live-lease-{}-{}-{crash}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();fs::write(root.join("user-data"),b"keep").unwrap();
            let test_name=format!("{}::catalog_lease_fixture_child",module_path!().split_once("::").unwrap().1);
            let child=Command::new(std::env::current_exe().unwrap()).args(["--exact",&test_name,"--nocapture"]).env("UPDAINIUM_TEST_LEASE_ROOT",&root).spawn().unwrap();
            let mut fixture=Fixture{root,child};
            let deadline=Instant::now()+Duration::from_secs(5);
            while !fixture.root.join("ready").exists(){
                assert!(Instant::now()<deadline&&fixture.child.try_wait().unwrap().is_none(),"child did not acquire the lease");
                std::thread::sleep(Duration::from_millis(40));
            }
            let started=Instant::now();
            assert_eq!(CatalogLease::acquire_wait(&fixture.root,Duration::from_millis(150)).err().as_deref(),Some(CATALOG_BUSY));
            assert!(started.elapsed()>=Duration::from_millis(150));
            if crash{fixture.child.kill().unwrap();}else{fs::write(fixture.root.join("release"),b"release").unwrap();}
            let status=fixture.child.wait().unwrap();
            if !crash{assert!(status.success());}
            let owner=CatalogLease::acquire_wait(&fixture.root,Duration::from_secs(2)).unwrap();
            assert_eq!(CatalogLease::acquire(&fixture.root).err().as_deref(),Some(CATALOG_BUSY));
            drop(owner);
            assert!(fixture.root.join(".catalog-writer.lock").is_file());
            assert_eq!(fs::read(fixture.root.join("user-data")).unwrap(),b"keep");
        }
    }
    #[cfg(unix)]
    #[test]
    fn linked_or_shared_lease_is_not_an_authority(){
        use std::os::unix::fs::PermissionsExt;
        let root=std::env::temp_dir().join(format!("updainium-unsafe-lease-{}-{}",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let lease=CatalogLease::acquire(&root).unwrap();drop(lease);
        let path=root.join(".catalog-writer.lock");
        fs::hard_link(&path,root.join("alias")).unwrap();
        assert_ne!(CatalogLease::acquire(&root).err().as_deref(),Some(CATALOG_BUSY));
        assert!(CatalogLease::acquire(&root).is_err());
        fs::remove_file(root.join("alias")).unwrap();
        fs::set_permissions(&path,fs::Permissions::from_mode(0o644)).unwrap();
        assert!(CatalogLease::acquire(&root).is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
