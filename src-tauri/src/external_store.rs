use serde::Serialize;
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
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME").map(|p| PathBuf::from(p).join("Library/Application Support"));
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let base = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".config")));
    base.map(|p| p.join(IDENTIFIER)).ok_or_else(|| "Cannot locate application configuration.".into())
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

#[cfg(windows)]
pub(crate) fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" { fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32; }
    let from: Vec<_> = from.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<_> = to.as_os_str().encode_wide().chain(Some(0)).collect();
    // MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH; same-volume atomic replacement.
    for attempt in 0..5 {
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0x1 | 0x8) } != 0 { return Ok(()); }
        let err = std::io::Error::last_os_error();
        if attempt == 4 || !matches!(err.raw_os_error(), Some(5 | 32 | 33)) { return Err(err); }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    unreachable!()
}
#[cfg(not(windows))]
pub(crate) fn replace_file(from: &Path, to: &Path) -> std::io::Result<()> { fs::rename(from, to) }

fn read_settings_bytes(directory: &Path) -> Result<Option<Vec<u8>>, String> {
    let file = match fs::File::open(directory.join("settings.json")) {
        Ok(file) => file,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("Cannot read settings: {e}")),
    };
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS + 1).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_SETTINGS { return Err("Settings exceed the size limit.".into()); }
    Ok(Some(bytes))
}

pub fn read_settings(directory: &Path) -> Result<Option<String>, String> {
    read_settings_bytes(directory)?.map(|bytes| String::from_utf8(bytes)
        .map_err(|_| "Settings contain invalid UTF-8.".to_owned())).transpose()
}

pub fn recover_settings(directory: &Path, content: &str) -> Result<Option<String>, String> {
    let recovery = if let Some(bytes) = read_settings_bytes(directory)? {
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
    write_settings_atomic(directory, content)?;
    Ok(recovery)
}

pub fn write_settings_atomic(directory: &Path, content: &str) -> Result<(), String> {
    if content.len() as u64 > MAX_SETTINGS { return Err("Settings exceed the size limit.".into()); }
    let value: Value = serde_json::from_str(content).map_err(|_| "Invalid settings JSON.")?;
    if value["version"] != 1 || !value["sources"].is_array() { return Err("Invalid settings schema.".into()); }
    fs::create_dir_all(directory).map_err(|e| e.to_string())?;
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let temp = directory.join(format!(".settings-{}-{}-{}.tmp", std::process::id(), now_ms(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; options.mode(0o600); }
    let mut file = options.open(&temp).map_err(|e| e.to_string())?;
    let result = (|| -> std::io::Result<()> {
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        drop(file);
        replace_file(&temp, &directory.join("settings.json"))?;
        #[cfg(unix)] { fs::File::open(directory)?.sync_all()?; }
        Ok(())
    })();
    if result.is_err() { let _ = fs::remove_file(&temp); }
    result.map_err(|e| e.to_string())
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
fn safe_source_url(value: &Value) -> Option<String> {
    let raw = value.as_str()?;
    let url = repository_url(raw).ok()?;
    if !matches!(url.host_str()?, "github.com" | "gitlab.com" | "codeberg.org") || url.port().is_some() { return None; }
    let parts: Vec<_> = url.path_segments()?.collect();
    if parts.len() != 2 || parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b,b'-'|b'_'|b'.'))) { return None; }
    Some(url.to_string())
}
fn public_package_identity(value:&Value)->Option<Value>{
    let manager=safe_text(&value["manager"],32)?;
    if !crate::package_managers::is_manager_id(&manager){return None;}
    let field=|key:&str|safe_text(&value[key],256).filter(|v|v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@:/-".contains(&b))&&!v.split('/').any(|p|matches!(p,"."|"..")));
    let id=field("id")?;let source=field("source")?;let scope=field("scope")?;
    let mut result=json!({"manager":manager,"id":id,"source":source,"scope":scope});
    if manager=="flatpak"{let variant=field("variant")?;if variant.split('/').count()!=2{return None;}result["variant"]=json!(variant);}
    crate::package_managers::valid_package_identity(&result).then_some(result)
}
pub fn enabled_managers(directory:&Path)->Result<Vec<String>,String>{
    let Some(bytes)=read_settings_bytes(directory)? else{return Ok(vec![]);};
    let root:Value=serde_json::from_slice(&bytes).map_err(|_|"Library data is corrupt.")?;
    if !root.is_object()||(!root["version"].is_null()&&root["version"]!=1){return Err("Unsupported library schema.".into());}
    Ok(enabled_manager_values(&root))
}
fn enabled_manager_values(root:&Value)->Vec<String>{
    let mut values:Vec<String>=root["plugins"]["nativeManagers"].as_array().into_iter().flatten().filter_map(|value|value.as_str()).filter(|id|crate::package_managers::is_manager_id(id)).map(str::to_owned).collect();
    values.sort();values.dedup();values
}
fn recent(timestamp: Option<u64>, now: u64) -> bool {
    timestamp.is_some_and(|t| t <= now && now - t <= STALE_MS)
}
fn project(source: &Value, now: u64) -> Option<Entry> {
    let id = safe_text(&source["id"], 128)?;
    if !valid_id(&id) { return None; }
    let name = safe_text(&source["repo"], 1024)?.rsplit('/').next()?.to_owned();
    if name.is_empty() { return None; }
    let state = &source["externalStatus"];
    let latest = safe_text(&source["version"], 256);
    let installed = safe_text(&state["installedVersion"], 256);
    let release_at = state["releaseCheckedAt"].as_u64();
    let installed_at = state["installedCheckedAt"].as_u64();
    let release_fresh = recent(release_at, now) && state["releaseSucceeded"] == true
        && state["latestVersion"].as_str() == latest.as_deref();
    let installed_fresh = recent(installed_at, now);
    let native_identity=public_package_identity(&source["packageIdentity"]);
    let confirmed_absence=native_identity.is_some()&&installed_fresh&&installed.is_none()&&state["updateState"]=="not-installed";
    let stale = !installed_fresh || (!release_fresh&&!confirmed_absence);
    let update_state = if stale { "unknown" } else {
        match state["updateState"].as_str() {
            Some("update-available") if installed.is_some() && latest.is_some() => "update-available",
            Some("up-to-date") if installed.is_some() && latest.is_some() => "up-to-date",
            Some("not-installed") if installed.is_none() => "not-installed",
            _ => "unknown",
        }
    };
    Some(Entry {
        id, name, source_url: if source["privateProvider"].is_null(){safe_source_url(&source["url"])}else{None},
        package_identity: native_identity,
        installed_version: installed, latest_version: latest,
        update_state, portable: source["portableDirectory"].as_str().is_some_and(|p| !p.is_empty()),
        last_checked_at: release_at, stale,
    })
}

pub fn query(directory: &Path, verb: &str, now: u64) -> Result<Value, String> {
    let Some(bytes) = read_settings_bytes(directory)? else {
        return Ok(json!({"apiVersion":API_VERSION,"state":"missing","total":0,"unknown":0,"updateCount":0,"apps":[]}));
    };
    let root: Value = serde_json::from_slice(&bytes).map_err(|_| "Library data is corrupt.")?;
    if !root.is_object() || (!root["version"].is_null() && root["version"] != 1) { return Err("Unsupported library schema.".into()); }
    let sources = root["sources"].as_array().ok_or("Library sources are missing.")?;
    let mut entries: Vec<_> = sources.iter().filter_map(|s| project(s, now)).collect();
    let enabled=enabled_manager_values(&root);
    for entry in &mut entries{
        if entry.package_identity.as_ref().and_then(|identity|identity["manager"].as_str()).is_some_and(|id|!enabled.iter().any(|value|value==id)){
            entry.update_state="unknown";entry.stale=true;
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
    Ok(json!({"apiVersion":API_VERSION,"state":data_state,"total":total,"unknown":unknown,"updateCount":update_count,"apps":entries}))
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn native_absence_uses_fresh_inventory_without_a_release_offer(){
        let mut source=json!({"id":"native-1","repo":"winget/Git.Git","packageIdentity":{"manager":"winget","id":"Git.Git","source":"winget","scope":"user"},"version":"","externalStatus":{"installedCheckedAt":10,"releaseSucceeded":false,"updateState":"not-installed"}});
        assert_eq!(project(&source,11).unwrap().update_state,"not-installed");
        assert!(!project(&source,11).unwrap().stale);
        assert_eq!(project(&source,STALE_MS+11).unwrap().update_state,"unknown");
        source["externalStatus"]["updateState"]=json!("unknown");
        assert_eq!(project(&source,11).unwrap().update_state,"unknown");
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
