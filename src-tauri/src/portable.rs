use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortableState {
    version: Option<String>,
    executable: Option<String>,
    rollback: bool,
}

#[cfg(target_os = "windows")]
fn run(input: serde_json::Value) -> Result<PortableState, String> {
    use std::{os::windows::process::CommandExt, process::Command};
    let system_root = std::env::var_os("SystemRoot").ok_or("Windows SystemRoot is unavailable.")?;
    let powershell = std::path::PathBuf::from(system_root)
        .join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let output = Command::new(powershell)
        .args(["-NoProfile", "-NonInteractive", "-Command", "& ([scriptblock]::Create($env:UPDAINIUM_PORTABLE_SCRIPT))"])
        .env("UPDAINIUM_PORTABLE_SCRIPT", include_str!("portable.ps1"))
        .env("UPDAINIUM_PORTABLE_INPUT", input.to_string())
        .creation_flags(0x08000000)
        .output().map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|error| format!("Invalid portable operation response: {error}"))
}

#[cfg(not(target_os = "windows"))]
fn run(_: serde_json::Value) -> Result<PortableState, String> {
    Err("Portable ZIP management is currently supported on Windows only.".into())
}

#[tauri::command]
pub async fn portable_default_root(app: tauri::AppHandle) -> Result<String, String> {
    use tauri::Manager;
    if !cfg!(target_os = "windows") { return Err("Portable ZIP management is Windows only.".into()); }
    Ok(app.path().app_local_data_dir().map_err(|e| e.to_string())?.join("Portable").to_string_lossy().into_owned())
}

#[tauri::command]
pub async fn portable_state(directory: String, source_id: String) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || run(serde_json::json!({
        "operation": "status", "directory": directory, "sourceId": source_id
    }))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_install(
    app: tauri::AppHandle, directory: String, source_id: String, path: String,
    version: String, sha256: String, executable: Option<String>,
) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || {
        use tauri::Manager;
        let cache = std::fs::canonicalize(app.path().app_cache_dir().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let archive = std::fs::canonicalize(&path).map_err(|e| e.to_string())?;
        if !archive.starts_with(&cache) || !archive.is_file() || archive.extension().and_then(|e| e.to_str()).is_none_or(|e| !e.eq_ignore_ascii_case("zip")) {
            return Err("Portable installation requires a downloaded ZIP in the application cache.".into());
        }
        // Keep the original Windows path for .NET Framework, which cannot reliably open verbatim paths.
        run(serde_json::json!({
            "operation": "install", "directory": directory, "sourceId": source_id,
            "archive": path, "version": version, "sha256": sha256, "executable": executable
        }))
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_rollback(directory: String, source_id: String) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || run(serde_json::json!({
        "operation": "rollback", "directory": directory, "sourceId": source_id
    }))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_uninstall(directory: String, source_id: String) -> Result<PortableState, String> {
    tauri::async_runtime::spawn_blocking(move || run(serde_json::json!({
        "operation": "uninstall", "directory": directory, "sourceId": source_id
    }))).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn portable_launch(directory: String, source_id: String, launch_arguments: Option<String>, launch_environment: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = run(serde_json::json!({
            "operation": "status", "directory": directory, "sourceId": source_id
        }))?;
        let executable = state.executable.ok_or("Portable executable is not installed.")?;
        let arguments = launch_arguments.as_deref().map(crate::process::parse_launch_arguments).transpose()?.unwrap_or_default();
        let environment = launch_environment.as_deref().map(crate::process::parse_launch_environment).transpose()?.unwrap_or_default();
        let path = std::path::Path::new(&executable);
        let mut command = std::process::Command::new(path);
        if let Some(parent) = path.parent() { command.current_dir(parent); }
        command.args(arguments).envs(environment).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }).await.map_err(|e| e.to_string())?
}
