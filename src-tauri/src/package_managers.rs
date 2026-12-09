//! Explicit local discovery, without executing a package manager or querying its catalog.
use serde::Serialize;
use tauri::Manager;
mod query;
mod adapters;
mod actions;
pub use actions::{NativeActionRequest,NativeActionResult};
pub use query::{query, ManagerQuery, QueryResult};
use std::{path::{Path, PathBuf}, ffi::OsString,collections::HashMap,sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,AtomicU64,Ordering}}};
static NEXT_QUERY:AtomicU64=AtomicU64::new(1);
static QUERIES:OnceLock<Mutex<HashMap<String,Arc<AtomicBool>>>>=OnceLock::new();
fn queries()->&'static Mutex<HashMap<String,Arc<AtomicBool>>>{QUERIES.get_or_init(||Mutex::new(HashMap::new()))}

pub const CONTRACT_VERSION: u32 = 1;

pub(crate) fn is_manager_id(id:&str)->bool{MANAGERS.iter().any(|manager|manager.id==id)}

#[derive(Clone, Copy)]
struct Manager {
    id: &'static str,
    platform: &'static str,
    executables: &'static [&'static str],
}

const MANAGERS: &[Manager] = &[
    Manager { id: "winget", platform: "windows", executables: &["winget.exe"] },
    Manager { id: "msstore", platform: "windows", executables: &["winget.exe"] },
    Manager { id: "scoop", platform: "windows", executables: &["scoop.ps1", "scoop.exe"] },
    Manager { id: "chocolatey", platform: "windows", executables: &["choco.exe"] },
    Manager { id: "homebrew", platform: "macos", executables: &["brew"] },
    Manager { id: "macports", platform: "macos", executables: &["port"] },
    Manager { id: "flatpak", platform: "linux", executables: &["flatpak"] },
    Manager { id: "snap", platform: "linux", executables: &["snap"] },
    Manager { id: "apt", platform: "linux", executables: &["apt-get"] },
    Manager { id: "dnf", platform: "linux", executables: &["dnf5", "dnf"] },
    Manager { id: "pacman", platform: "linux", executables: &["pacman"] },
    Manager { id: "aur", platform: "linux", executables: &["paru", "yay"] },
];

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub id: &'static str,
    pub platform: &'static str,
    pub platform_supported: bool,
    pub executable_found: bool,
    pub executable_name: Option<&'static str>,
    pub capabilities: Vec<&'static str>,
}

fn is_candidate(path: &Path) -> bool {
    let Ok(meta) = path.metadata() else { return false; };
    if !meta.is_file() { return false; }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if meta.permissions().mode() & 0o111 == 0 { return false; }
    }
    true
}

fn directories(path: Option<OsString>, platform: &str) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = path.as_ref().map(|value| std::env::split_paths(value).filter(|dir| dir.is_absolute()).collect()).unwrap_or_default();
    if platform == "macos" {
        for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin"] {
            let path = PathBuf::from(dir);
            if !dirs.contains(&path) { dirs.push(path); }
        }
    }
    if platform == "linux" {
        for dir in ["/usr/local/bin", "/usr/bin", "/bin", "/snap/bin"] {
            let path = PathBuf::from(dir);
            if !dirs.contains(&path) { dirs.push(path); }
        }
    }
    dirs
}

fn discover_with(platform: &str, dirs: &[PathBuf], check: impl Fn(&Path) -> bool) -> Vec<Discovery> {
    MANAGERS.iter().map(|manager| {
        let supported = manager.platform == platform;
        let found = if supported {
            manager.executables.iter().copied().find(|name| dirs.iter().any(|dir| dir.is_absolute() && check(&dir.join(name))))
        } else { None };
        Discovery { id: manager.id, platform: manager.platform, platform_supported: supported, executable_found: found.is_some(), executable_name: found, capabilities: if found.is_some() { adapters::capabilities(manager.id,found.unwrap_or_default()) } else { vec![] } }
    }).collect()
}

pub(super) fn require_enabled(directory:&Path,manager:&str)->Result<(),String>{
    if !is_manager_id(manager)||!crate::external_store::enabled_managers(directory)?.iter().any(|id|id==manager){return Err("Package manager is disabled on this device.".into());}
    Ok(())
}

pub fn discover() -> Vec<Discovery> {
    let platform = std::env::consts::OS;
    let dirs = directories(std::env::var_os("PATH"), platform);
    discover_with(platform, &dirs, is_candidate)
}

#[tauri::command]
pub async fn discover_package_managers() -> Result<Vec<Discovery>, String> {
    tauri::async_runtime::spawn_blocking(discover).await.map_err(|_| "Package manager discovery failed.".to_owned())
}

#[tauri::command]
pub async fn query_package_manager(app:tauri::AppHandle,manager: String, request: ManagerQuery, request_id:Option<String>) -> Result<QueryResult, String> {
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    let id=request_id.unwrap_or_else(||format!("internal-{}",NEXT_QUERY.fetch_add(1,Ordering::Relaxed)));
    if id.is_empty()||id.len()>100||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid package query identifier.".into());}
    let flag=Arc::new(AtomicBool::new(false));
    {
        let mut active=queries().lock().map_err(|_|"Package query registry is unavailable.")?;
        if active.len()>=4{return Err("Too many active package queries. Try again after a query completes.".into());}
        if active.contains_key(&id){return Err("Package query identifier is already active.".into());}
        active.insert(id.clone(),flag.clone());
    }
    let result=tauri::async_runtime::spawn_blocking(move || {
        require_enabled(&directory,&manager)?;
        let result=query::query_with_cancel(&manager,request,Some(&flag))?;
        require_enabled(&directory,&manager)?;
        Ok(result)
    }).await;
    if let Ok(mut active)=queries().lock(){active.remove(&id);}
    result.map_err(|_|"Package manager query failed.".to_owned())?
}
#[tauri::command]
pub async fn execute_package_action(app:tauri::AppHandle,request:NativeActionRequest)->Result<NativeActionResult,String>{
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    tauri::async_runtime::spawn_blocking(move||actions::execute(&directory,request)).await.map_err(|_|"Native package operation worker failed.".to_owned())?
}
#[tauri::command]
pub fn cancel_package_query(request_id:String)->Result<bool,String>{
    let active=queries().lock().map_err(|_|"Package query registry is unavailable.")?;
    if let Some(flag)=active.get(&request_id){flag.store(true,Ordering::Release);Ok(true)}else{Ok(false)}
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_current_platform_is_probed_and_store_shares_winget() {
        let dir = if cfg!(windows) { PathBuf::from(r"C:\test") } else { PathBuf::from("/test") };
        let rows = discover_with("windows", &[dir], |path| path.file_name().unwrap() == "winget.exe");
        assert_eq!(rows.len(), 12);
        assert!(rows.iter().find(|row| row.id == "winget").unwrap().executable_found);
        assert!(rows.iter().find(|row| row.id == "msstore").unwrap().executable_found);
        assert!(rows.iter().filter(|row| row.platform != "windows").all(|row| !row.platform_supported && !row.executable_found));
    }
    #[test]
    fn ignores_relative_paths_and_detects_native_variants() {
        let dir = if cfg!(windows) { PathBuf::from(r"C:\test") } else { PathBuf::from("/test") };
        let rows = discover_with("linux", &[PathBuf::from("."), dir], |path| {
            assert!(path.is_absolute());
            matches!(path.file_name().and_then(|name|name.to_str()), Some("dnf5" | "yay"))
        });
        assert_eq!(rows.iter().find(|row| row.id == "dnf").unwrap().executable_name, Some("dnf5"));
        assert_eq!(rows.iter().find(|row| row.id == "aur").unwrap().executable_name, Some("yay"));
    }
}
