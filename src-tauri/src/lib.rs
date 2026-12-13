use std::{
    collections::HashMap,
    fs,
    io::{Read, Write},
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
    sync::Arc,
    time::Duration,
};
pub mod archive;
mod provider_http;
mod shared_catalog;
mod private_provider;
mod backup;
mod cache_permissions;
mod download_control;
mod download_budget;
#[cfg(any(windows,test))]
mod binary_review;
mod request_registry;
mod shutdown_gate;
use download_control::{transfer_ready,controlled_digest,reviewed_digest,DigestReview,open_partial,backoff_delay,is_strong_etag,parse_resume_range};
mod appearance;
mod theme_manager;
mod plugin_import;
mod theme_package;
mod deep_link;
pub mod cli_delivery;
pub mod external;
pub mod external_store;
pub mod headless_check;
pub mod automation_runner;
mod automation_schedule;
mod automation_policy;
mod os_scheduler;
mod version_semantics;
mod release_native;
pub mod package_managers;
mod github;
mod credential_revocation;
mod gist_git;
mod process;
mod portable;
mod installer_location;
mod ordinary_process;
mod distribution_notices;
pub use distribution_notices::notices as license_notices;
mod installation_link;
mod installed_inventory;
mod tracked_authority;
mod store_inventory;
#[cfg(windows)]
mod direct_windows;
#[cfg(target_os="macos")]
mod direct_macos;
#[cfg(target_os="linux")]
mod direct_linux;
mod adoption;
mod shortcuts;
pub fn launch_managed_startup(id:&str)->Result<(),String>{shortcuts::launch_managed_startup(id)}
mod startup;
mod storage;
mod signature;
mod automatic_updates;
pub mod self_update;
#[cfg(windows)]
mod window_focus;
use sha2::{Digest, Sha256};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::PageLoadEvent,
    Emitter, Manager,
};
use tauri_plugin_autostart::MacosLauncher;
#[cfg(target_os = "macos")]
use tauri_plugin_deep_link::DeepLinkExt;
use tokio::sync::Mutex;

#[derive(serde::Serialize)]
struct Platform {
    os: &'static str,
    arch: &'static str,
}

#[derive(serde::Serialize)]
struct DownloadedAsset {
    path: String,
    sha256: String,
    verified: bool,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CachedInstaller {
    file_name: String,
    path: String,
    size: u64,
    source_id: Option<String>,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct InstallerCacheInfo {
    directory: String,
    installers: Vec<CachedInstaller>,
    total_size: u64,
}

#[derive(serde::Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    download_id: String,
    phase: &'static str,
    received: u64,
    total: Option<u64>,
}

#[derive(Clone)]
struct DownloadControl {
    cancelled: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    sequence:Arc<AtomicU64>,
    clock:Arc<std::sync::Mutex<download_budget::ActiveClock>>,
}

#[derive(Default)]
struct DownloadsState {
    downloads: Mutex<HashMap<String, DownloadControl>>,
    transfer: Arc<Mutex<()>>,
}

// IPC cancellation never releases the worker-owned cache/mutation lease.
struct TransferWaiter{cancelled:Arc<AtomicBool>,settled:bool}
impl Drop for TransferWaiter{
    fn drop(&mut self){if !self.settled{self.cancelled.store(true,Ordering::SeqCst);}}
}
#[derive(serde::Serialize, serde::Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadMeta {
    etag: Option<String>,
    last_modified: Option<String>,
    received: u64,
    #[serde(default)]
    source_id: Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")]
    sha256:Option<String>,
}

fn emit_download_progress(
    app: &tauri::AppHandle,
    download_id: &str,
    phase: &'static str,
    received: u64,
    total: Option<u64>,
) {
    let _ = app.emit(
        "download-progress",
        DownloadProgress {
            download_id: download_id.to_owned(),
            phase,
            received,
            total,
        },
    );
}

#[cfg(target_os = "linux")]
fn prepare_linux_rendering() {
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none() {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(not(target_os = "linux"))]
fn prepare_linux_rendering() {}

const MODEL_COMPRESSED_LIMIT:u64=128*1024*1024;
const MODEL_DECOMPRESSED_LIMIT:u64=256*1024*1024;
static MODEL_REQUESTS:std::sync::LazyLock<request_registry::SingleRequestRegistry>=std::sync::LazyLock::new(Default::default);
fn check_model_cancel(flag:&AtomicBool)->Result<(),String>{
    if flag.load(Ordering::Acquire){Err("Translation model request cancelled.".into())}else{Ok(())}
}
async fn model_io<T>(future:impl std::future::Future<Output=Result<T,reqwest::Error>>,flag:&AtomicBool)->Result<T,String>{
    tokio::pin!(future);
    loop{
        check_model_cancel(flag)?;
        tokio::select!{
            result=&mut future=>{check_model_cancel(flag)?;return result.map_err(|e|e.without_url().to_string());}
            _=tokio::time::sleep(Duration::from_millis(100))=>{}
        }
    }
}
#[tauri::command]
fn cancel_translation_model(request_id:String)->Result<bool,String>{MODEL_REQUESTS.cancel(&request_id)}
fn model_url_allowed(url:&reqwest::Url)->bool{
    url.scheme()=="https"&&url.host_str()==Some("firefox-settings-attachments.cdn.mozilla.net")&&url.port().is_none()&&url.username().is_empty()&&url.password().is_none()
}
fn decode_translation_model(compressed:&[u8],expected:Option<&str>,compressed_hash:Option<&str>,limit:u64,flag:&AtomicBool)->Result<Vec<u8>,String>{
    check_model_cancel(flag)?;
    let deadline=std::time::Instant::now()+Duration::from_secs(60);
    if compressed_hash.is_some_and(|hash|format!("{:x}",Sha256::digest(compressed))!=hash){return Err("Translation model compressed checksum mismatch.".into());}
    let mut decoder=zstd::stream::read::Decoder::new(compressed).map_err(|e|e.to_string())?;
    // Constrain the decompressor's window as well as output size.
    decoder.window_log_max(27).map_err(|e|e.to_string())?;
    let mut result=Vec::new();let mut buffer=[0u8;65536];let mut digest=Sha256::new();
    loop{
        check_model_cancel(flag)?;
        if std::time::Instant::now()>=deadline{return Err("Translation model decompression timed out.".into());}
        let n=decoder.read(&mut buffer).map_err(|e|e.to_string())?;
        if n==0{break;}
        if result.len() as u64+n as u64>limit{return Err("Translation model exceeds decompression budget.".into());}
        digest.update(&buffer[..n]);result.extend_from_slice(&buffer[..n]);
    }
    check_model_cancel(flag)?;
    if expected.is_some_and(|hash|format!("{:x}",digest.finalize())!=hash){return Err("Translation model checksum mismatch.".into());}
    Ok(result)
}
#[tauri::command]
async fn download_and_decompress_model(
    app:tauri::AppHandle,url:String,expected_hash:Option<String>,expected_compressed_hash:Option<String>,max_output_bytes:Option<u64>,request_id:String
)->Result<tauri::ipc::Response,String>{
    let admission=admit_gui_mutation(&app)?;
    let output_limit=max_output_bytes.unwrap_or(MODEL_DECOMPRESSED_LIMIT).min(MODEL_DECOMPRESSED_LIMIT);
    if output_limit==0{return Err("Translation pipeline budget exhausted.".into());}
    let lease=MODEL_REQUESTS.start(request_id)?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=request_registry::CancelOnDrop(flag.clone());
    let url=parse_https_url(&url,"Invalid translation model URL.")?;
    if !model_url_allowed(&url){return Err("Only the configured Mozilla model CDN is supported.".into());}
    let expected=normalize_expected_sha256(expected_hash)?;
    let compressed_hash=normalize_expected_sha256(expected_compressed_hash)?;
    if expected.is_none()&&compressed_hash.is_none(){return Err("A published translation model checksum is required.".into());}
    let client=reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(120))
        .redirect(reqwest::redirect::Policy::custom(|attempt|{
            if attempt.previous().len()<5&&model_url_allowed(attempt.url()){attempt.follow()}else{attempt.stop()}
        })).build().map_err(|e|e.to_string())?;
    let mut response=model_io(client.get(url).send(),&flag).await?;
    if !response.status().is_success(){return Err(format!("Model download HTTP {}",response.status()));}
    if response.content_length().is_some_and(|n|n>MODEL_COMPRESSED_LIMIT){return Err("Translation model exceeds download budget.".into());}
    let mut compressed=Vec::new();
    while let Some(chunk)=model_io(response.chunk(),&flag).await?{
        if compressed.len() as u64+chunk.len() as u64>MODEL_COMPRESSED_LIMIT{return Err("Translation model exceeds download budget.".into());}
        compressed.extend_from_slice(&chunk);
    }
    // Move the lease into the worker: dropping the IPC future must not allow
    // overlapping decompression after the previous worker has already started.
    let bytes=tauri::async_runtime::spawn_blocking(move||{
        let _admission=admission;
        decode_translation_model(&compressed,expected.as_deref(),compressed_hash.as_deref(),output_limit,&lease.flag)
    }).await.map_err(|_|"Translation model worker failed.".to_owned())??;
    check_model_cancel(&flag)?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod translation_model_tests{
    use super::*;
    #[test]fn model_download_origin_and_decode_are_bounded(){
        assert!(model_url_allowed(&reqwest::Url::parse("https://firefox-settings-attachments.cdn.mozilla.net/main-workspace/model").unwrap()));
        for url in ["http://firefox-settings-attachments.cdn.mozilla.net/model","https://firefox-settings-attachments.cdn.mozilla.net.evil.example/model","https://firefox-settings-attachments.cdn.mozilla.net:444/model","https://user@firefox-settings-attachments.cdn.mozilla.net/model"]{
            assert!(!model_url_allowed(&reqwest::Url::parse(url).unwrap()));
        }
        let flag=AtomicBool::new(false);
        let plain=b"test model bytes";
        let packed=zstd::stream::encode_all(&plain[..],1).unwrap();
        let plain_hash=format!("{:x}",Sha256::digest(plain));
        let packed_hash=format!("{:x}",Sha256::digest(&packed));
        assert_eq!(decode_translation_model(&packed,Some(&plain_hash),Some(&packed_hash),64,&flag).unwrap().as_slice(),&plain[..]);
        assert!(decode_translation_model(&packed,Some(&plain_hash),None,2,&flag).is_err());
        assert!(decode_translation_model(&packed,Some(&packed_hash),None,64,&flag).is_err());
        assert!(decode_translation_model(&packed,None,Some(&plain_hash),64,&flag).is_err());
        flag.store(true,Ordering::Release);
        assert!(decode_translation_model(&packed,Some(&plain_hash),Some(&packed_hash),64,&flag).unwrap_err().contains("cancelled"));
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    prepare_linux_rendering();
    tauri::Builder::default()
        .manage(github::GithubState::default())
        .manage(github::GistSyncRequest::default())
        .manage(github::ApiTokenState::default())
        .manage(provider_http::PageCache::default())
        .manage(provider_http::SearchRequests::default())
        .manage(provider_http::MetadataRequests::default())
        .manage(shared_catalog::CatalogFetch::default())
        .manage(deep_link::PendingDeepLinks::default())
        .manage(WindowLifecycle::default())
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            // Raw process arguments are the sole delivery path for secondary instances.
            // OS URL events are consumed separately on macOS, where the plugin does
            // not translate argv into URL events.
            if argv.iter().skip(1).any(|arg|arg=="--safe-appearance"){enable_safe_appearance(app);}
            deep_link::handle_args(app, &argv.into_iter().skip(1).collect::<Vec<_>>());
            show_main_window(app);
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .on_page_load(|webview, payload| {
            if webview.label() != "main" || !matches!(payload.event(), PageLoadEvent::Finished) {
                return;
            }
            // SPA reloads and background refreshes must not bring a hidden
            // window to the foreground. Show only on the initial page load.
            let state=webview.app_handle().state::<WindowLifecycle>();
            if !state.shown.swap(true,Ordering::AcqRel){
                show_main_window(webview.app_handle());
            }
        })
        .on_window_event(|window,event|{
            if window.label()!="main"{return;}
            if let tauri::WindowEvent::CloseRequested{api,..}=event{
                let app=window.app_handle();
                let state=app.state::<WindowLifecycle>();
                if !state.background.load(Ordering::Acquire){
                    api.prevent_close();
                    request_gui_exit(app);
                    return;
                }
                // Do not trap the main window when a tray cannot be shown.
                let available=app.tray_by_id("main").is_some_and(|tray|tray.set_visible(true).is_ok());
                if !available{state.background.store(false,Ordering::Release);api.prevent_close();request_gui_exit(app);return;}
                if window.hide().is_ok(){
                    api.prevent_close();
                    #[cfg(target_os="macos")]
                    let _=app.set_dock_visibility(false);
                }else{
                    state.background.store(false,Ordering::Release);
                    api.prevent_close();
                    request_gui_exit(app);
                }
            }
        })
        .setup(|app| {
            let dir=app.path().app_config_dir()?;
            #[cfg(windows)]
            let lease={
                use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW,MB_OK,MB_ICONWARNING,MB_RETRYCANCEL,IDRETRY};
                let title:Vec<u16>="Updainium".encode_utf16().chain(Some(0)).collect();
                let mut retries=0;
                loop{
                    match external_store::CatalogLease::acquire_wait(&dir,Duration::from_secs(10)){
                        Ok(lease)=>break lease,
                        Err(error) if error==external_store::CATALOG_BUSY=>{
                            let message=if retries<2{"Another Updainium process is using the catalog. Let its installation or update finish, then choose Retry. Cancel closes only this launch."}else{"The catalog is still busy. Reopen Updainium after the active operation finishes. No operation was interrupted."};
                            let wide:Vec<u16>=message.encode_utf16().chain(Some(0)).collect();
                            let result=unsafe{MessageBoxW(std::ptr::null_mut(),wide.as_ptr(),title.as_ptr(),MB_ICONWARNING|if retries<2{MB_RETRYCANCEL}else{MB_OK})};
                            if retries<2&&result==IDRETRY{retries+=1;continue;}
                            return Err(std::io::Error::other(message).into());
                        }
                        Err(error)=>{
                            let wide:Vec<u16>=error.encode_utf16().chain(Some(0)).collect();
                            unsafe{MessageBoxW(std::ptr::null_mut(),wide.as_ptr(),title.as_ptr(),MB_OK|MB_ICONWARNING);}
                            return Err(std::io::Error::other(error).into());
                        }
                    }
                }
            };
            #[cfg(not(windows))]
            let lease=external_store::CatalogLease::acquire_wait(&dir,Duration::from_secs(10)).map_err(|error|std::io::Error::other(if error==external_store::CATALOG_BUSY{"Another Updainium process is using the catalog. Reopen after the active operation finishes.".to_owned()}else{error}))?;
            appearance::recover_pending(&dir).map_err(std::io::Error::other)?;
            app.manage(lease);
            if std::env::args_os().skip(1).any(|arg|arg==std::ffi::OsStr::new("--safe-appearance")){enable_safe_appearance(app.handle());}
            #[cfg(target_os = "macos")]
            {
                let menu = Menu::default(app.handle())?;
                if let Some(app_menu) = menu.items()?.first().and_then(|item| item.as_submenu()) {
                    app_menu.set_text("Updainium")?;
                }
                app.set_menu(menu)?;
            }
            #[cfg(target_os = "macos")]
            {
                let open_url_handle = app.handle().clone();
                app.deep_link().on_open_url(move |event| {
                    let urls: Vec<String> = event.urls().into_iter().map(|url| url.to_string()).collect();
                    deep_link::handle_urls(&open_url_handle, &urls);
                    show_main_window(&open_url_handle);
                });
                let startup_urls: Vec<String> = app.deep_link().get_current().ok().flatten()
                    .unwrap_or_default().into_iter().map(|url| url.to_string()).collect();
                deep_link::handle_urls(app.handle(), &startup_urls);
            }
            deep_link::handle_args(app.handle(), &std::env::args_os().skip(1).filter_map(|arg| arg.into_string().ok()).collect::<Vec<_>>());

            // A missing tray host is not a reason to crash the desktop app.
            let tray_result=(||->Result<(),Box<dyn std::error::Error>>{
            let status = MenuItem::with_id(
                app,
                "update-status",
                "No update checks yet",
                false,
                None::<&str>,
            )?;
            let show_updates = MenuItem::with_id(
                app,
                "show-updates",
                "Show available updates",
                true,
                None::<&str>,
            )?;
            let check_now = MenuItem::with_id(
                app,
                "check-now",
                "Check for updates now",
                true,
                None::<&str>,
            )?;
            let open = MenuItem::with_id(app, "open", "Open Updainium", true, None::<&str>)?;
            let safe_appearance = MenuItem::with_id(app, "safe-appearance", "Recover default appearance (this session)", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let separator = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(
                app,
                &[&status, &show_updates, &check_now, &separator, &open, &safe_appearance, &quit],
            )?;
            let icon = app.default_window_icon().cloned()
                .ok_or_else(||std::io::Error::other("Default tray icon is unavailable."))?;

            let tray=TrayIconBuilder::with_id("main")
                .icon(icon)
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "open" => show_main_window(app),
                    "show-updates" => {
                        show_main_window(app);
                        deep_link::enqueue_tray_action(app,external::Kind::Review);
                    }
                    "check-now" => {
                        show_main_window(app);
                        deep_link::enqueue_tray_action(app,external::Kind::Refresh);
                    }
                    "safe-appearance" => {enable_safe_appearance(app);show_main_window(app);}
                    "quit" => request_gui_exit(app),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_main_window(tray.app_handle());
                    }
                })
                .build(app)?;
            app.manage(TrayStatusItem(status));
            tray.set_visible(false)?;
            Ok(())
            })();
            if let Err(error)=tray_result{eprintln!("System tray unavailable: {error}");}
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            package_managers::discover_package_managers,
            package_managers::query_package_manager,
            package_managers::review_aur_package,
            package_managers::cancel_package_query,
            package_managers::execute_package_action,
            package_managers::pending_package_action,
            package_managers::acknowledge_package_action,
            package_managers::finish_verified_package_action,
            review_direct_uninstall,
            shared_catalog::handoff_catalog_notification,
            ordinary_process::pending_ordinary_action,
            ordinary_process::acknowledge_ordinary_action,
            distribution_notices::export_distribution_notices,
            package_managers::extension::package_adapter_preview,
            package_managers::extension::package_adapter_register,
            package_managers::extension::package_adapter_list,
            package_managers::extension::package_adapter_enable,
            package_managers::extension::package_adapter_remove,
            package_managers::extension::package_adapter_query,
            package_managers::extension::package_adapter_cancel,
            deep_link::peek_pending_deep_link,
            deep_link::ack_pending_deep_link,
            read_settings,
            read_settings_snapshot,
            appearance::read_appearance_files,
            plugin_import::plugin_install_local,
            plugin_import::plugin_read_source,
            safe_appearance_enabled,
            complete_gui_exit,
            theme_manager::theme_state,
            theme_manager::theme_pick_import,
            theme_manager::theme_install_css,
            theme_manager::theme_apply,
            theme_manager::theme_uninstall,
            theme_manager::theme_custom_css,
            theme_package::theme_discover,
            theme_package::theme_preview_remote,
            theme_package::theme_install_remote,
            recover_settings,
            write_settings_atomic,
            download_and_decompress_model,
            cancel_translation_model,
            backup::export_settings_file,
            backup::export_catalog_file,
            backup::import_settings_file,
            github::github_status,
            github::github_disconnect,
            github::github_connect_token,
            github::github_cancel_request,
            github::github_list_backups,
            github::github_backup_info,
            github::github_atomic_backup_available,
            github::github_sync_snapshot,
            github::github_sync_upload,
            github::github_cancel_sync,
            github::github_backup_history,
            github::github_read_backup,
            github::github_write_backup,
            github::github_api_token_status,
            github::github_api_token_save,
            github::github_api_token_clear,
            github::github_api_token_validate,
            private_provider::private_provider_save,
            private_provider::private_provider_status,
            private_provider::private_provider_clear,
            get_platform,
            set_background_mode,
            get_background_mode,
            set_tray_update_status,
            process::get_running_app_state,
            process::quit_running_app,
            process::open_installed_app,
            identify_installed_app_identifier,
            identify_app_identifier_from_path,
            get_installed_app_version,
            uninstall_app,
            download_release_asset,
            download_release_asset_resilient,
            prefetch_release_asset,
            cancel_download,
            pause_download,
            resume_download,
            download_control_state,
            hash_file,
            hash_cached_release_asset,
            verify_cached_release_signature,
            signature::verify_installed_signature,
            fetch_release_metadata,
            release_native::select_builtin_release,
            automation_schedule::plan_weekly_job,
            automation_policy::check_automatic_constraints,
            os_scheduler::os_scheduler_status,
            os_scheduler::os_scheduler_set,
            provider_http::fetch_provider_page,
            shared_catalog::fetch_shared_catalog,
            shared_catalog::cancel_shared_catalog,
            shared_catalog::save_catalog_credential,
            shared_catalog::clear_catalog_credential,
            shared_catalog::accept_shared_catalog,
            provider_http::search_github_repositories,
            provider_http::cancel_github_repository_search,
            provider_http::cancel_metadata_request,
            fetch_repository_icon,
            open_cached_installer,
            review_historical_release,
            installation_link::inspect_existing_installation,
            store_inventory::inspect_store_inventory,
            store_inventory::cancel_store_inventory,
            installed_inventory::installed_inventory,
            installed_inventory::cancel_installed_inventory,
            adoption::portable_discovery,
            adoption::portable_adoption_preview,
            adoption::portable_adoption_commit,
            adoption::portable_import_preview,
            adoption::portable_import_commit,
            adoption::cancel_portable_adoption,
            shortcuts::shortcut_locations,
            shortcuts::shortcut_status,
            shortcuts::shortcut_apply,
            shortcuts::shortcut_startup_review,
            shortcuts::leftover_scan,
            shortcuts::leftover_remove,
            installer_location::inspect_installer_location,
            installer_location::open_installer_with_location,
            startup::startup_inventory,
            startup::cancel_startup_inventory,
            startup::startup_review_entry,
            startup::startup_set_enabled,
            startup::startup_runtime_action,
            startup::startup_open_native_settings,
            startup::startup_history,
            startup::startup_acknowledge_history,
            portable::portable_default_root,
            portable::portable_validate_root,
            portable::portable_self_info,
            self_update::start_portable_self_update,
            self_update::confirm_self_update_ready,
            portable::portable_state,
            portable::portable_install,
            portable::portable_rollback,
            portable::portable_open_folder,
            portable::portable_relocate,
            portable::portable_reclaim_preview,
            portable::portable_reclaim_commit,
            portable::portable_uninstall,
            portable::portable_launch,
            open_in_editor,
            get_installer_cache_info,
            storage::storage_inventory,
            storage::cancel_storage_inventory,
            storage::cache_cleanup_preview,
            storage::cache_cleanup_selected
        ])
        .manage(DownloadsState::default())
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app,event|{
            if let tauri::RunEvent::ExitRequested{api,..}=event{
                let state=app.state::<WindowLifecycle>();
                let request=state.exit_request.load(Ordering::Acquire);
                if request&EXIT_APPROVED!=0{
                    let id=request&!EXIT_APPROVED;
                    let closed=state.mutations.close_if_idle();
                    let blocker=if closed{shutdown_blocker(app)}else{Some("frontend")};
                    if let Some(reason)=blocker{
                        api.prevent_exit();
                        if closed{state.mutations.reopen();}
                        if state.exit_request.compare_exchange(request,0,Ordering::AcqRel,Ordering::Acquire).is_ok(){
                            discard_exit_update(&state,id);
                            report_blocked_exit(app,reason,Some(id));
                        }
                    }else if let Err(error)=launch_exit_update(&state,id){
                        api.prevent_exit();
                        state.mutations.reopen();
                        let _=state.exit_request.compare_exchange(request,0,Ordering::AcqRel,Ordering::Acquire);
                        eprintln!("Self-update launch refused: {error}");
                        report_blocked_exit(app,"selfUpdate",Some(id));
                    }
                }else{
                    api.prevent_exit();
                    request_gui_exit(app);
                }
            }
        });
}

// Shared guard for window close, tray Quit and runtime exit events. The
// transfer guard is released before asking the event loop to exit.
fn shutdown_blocker(app:&tauri::AppHandle)->Option<&'static str>{
    let state=app.state::<DownloadsState>();
    let Ok(_transfer)=state.transfer.try_lock()else{return Some("transfer");};
    if package_managers::native_action_active(){return Some("native");}
    if startup::internal_operation_active(){return Some("startup");}
    if SETTINGS_TRANSACTION.try_lock().is_err(){return Some("settings");}
    None
}
// Pending and approved are phases of the same request, not separate atomics.
// Keep the request reserved until the event loop consumes the approval.
const EXIT_APPROVED:u64=1<<63;
fn report_blocked_exit(app:&tauri::AppHandle,reason:&'static str,request:Option<u64>){
    show_main_window(app);
    let _=app.emit("shutdown-blocked",serde_json::json!({"reason":reason,"requestId":request.map(|id|id.to_string())}));
}
fn discard_exit_update(state:&WindowLifecycle,id:u64){
    if let Ok(mut pending)=state.exit_update.lock(){
        if pending.as_ref().is_some_and(|(owner,_)|*owner==id){pending.take();}
    }
}
fn launch_exit_update(state:&WindowLifecycle,id:u64)->Result<(),String>{
    let mut pending=state.exit_update.lock().map_err(|_|"Self-update shutdown state unavailable.")?;
    match pending.take(){
        Some((owner,update)) if owner==id=>update.launch(),
        Some(other)=>{*pending=Some(other);Err("Self-update belongs to another exit request.".into())},
        None=>Ok(()),
    }
}
fn request_gui_exit(app:&tauri::AppHandle){
    let _=request_gui_exit_with(app,None);
}
fn request_gui_exit_with(app:&tauri::AppHandle,update:Option<self_update::PreparedExit>)->Result<(),String>{
    let state=app.state::<WindowLifecycle>();
    if state.exit_request.load(Ordering::Acquire)!=0{return Err("Another shutdown request is active.".into());}
    if let Some(reason)=shutdown_blocker(app){report_blocked_exit(app,reason,None);return Err(format!("Shutdown blocked: {reason}"));}
    let id=state.exit_sequence.fetch_add(1,Ordering::AcqRel).wrapping_add(1)&!EXIT_APPROVED;
    let id=id.max(1);
    {
        let mut pending=state.exit_update.lock().map_err(|_|"Self-update shutdown state unavailable.")?;
        state.exit_request.compare_exchange(0,id,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"Another shutdown request is active.")?;
        *pending=update.map(|prepared|(id,prepared));
    }
    if app.emit("shutdown-request",id.to_string()).is_err(){
        let _=state.exit_request.compare_exchange(id,0,Ordering::AcqRel,Ordering::Acquire);
        discard_exit_update(&state,id);
        report_blocked_exit(app,"frontend",Some(id));return Err("Could not request safe shutdown.".into());
    }
    let handle=app.clone();
    tauri::async_runtime::spawn(async move{
        tokio::time::sleep(Duration::from_secs(20)).await;
        let state=handle.state::<WindowLifecycle>();
        if state.exit_request.compare_exchange(id,0,Ordering::AcqRel,Ordering::Acquire).is_ok(){
            discard_exit_update(&state,id);
            report_blocked_exit(&handle,"timeout",Some(id));
        }
    });
    Ok(())
}
#[tauri::command]
fn complete_gui_exit(app:tauri::AppHandle,request_id:String,reason:Option<String>)->Result<bool,String>{
    let id=request_id.parse::<u64>().map_err(|_|"Invalid shutdown request.")?;
    let state=app.state::<WindowLifecycle>();
    if id==0||id&EXIT_APPROVED!=0||state.exit_request.load(Ordering::Acquire)!=id{
        return Err("The shutdown request expired or was superseded.".into());
    }
    let veto=reason.as_deref().map(|reason|match reason{"draft"=>"draft","busy"=>"frontend","settings"=>"settings","timeout"=>"timeout",_=>"frontend"}).or_else(||shutdown_blocker(&app));
    if let Some(reason)=veto{
        state.exit_request.compare_exchange(id,0,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"The shutdown request expired or was superseded.")?;
        discard_exit_update(&state,id);
        report_blocked_exit(&app,reason,Some(id));return Ok(false);
    }
    state.exit_request.compare_exchange(id,id|EXIT_APPROVED,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"The shutdown request expired or was superseded.")?;
    app.exit(0);
    Ok(true)
}

// Keep the verified file handle alive through the open request. On Windows it denies
// writes and deletion while the system receives the installer path.
fn cached_installer_path(directory: &Path, path: &Path) -> Result<std::path::PathBuf,String>{
    let cache = fs::canonicalize(directory).map_err(|e| e.to_string())?;
    check_regular_file(path)?;
    let installer = fs::canonicalize(path).map_err(|e| e.to_string())?;
    if installer.parent() != Some(cache.as_path()) || !is_cached_installer(&installer) {
        return Err("The installer is not a regular file in the download cache.".into());
    }
    Ok(installer)
}

#[tauri::command]
async fn hash_cached_release_asset(app:tauri::AppHandle,path:String,url:String,file_name:String,source_id:String,expected_sha256:Option<String>)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"Another download or cache operation is active.")?;
        let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let expected=normalize_expected_sha256(expected_sha256)?;
        let name=verified_cache_name(&url,&file_name,expected.as_deref().unwrap_or("unverified"),Some(&source_id))?;
        let installer=cached_installer_path(&directory,Path::new(&path))?;
        if installer.file_name().and_then(|v|v.to_str())!=Some(name.as_str()){
            return Err("Cached installer belongs to a different release asset. Download it again.".into());
        }
        let actual=file_digest(&installer)?;
        // Return a published mismatch for explicit failed evidence in the UI.
        // A matching hash still requires the source-bound cache metadata.
        if expected.as_ref().is_none_or(|value|value==&actual){
            require_cached_asset_binding(&directory,&name,&source_id,&url,&file_name,expected.as_deref(),&actual)?;
        }
        Ok(actual)
    }).await.map_err(|_|"Could not verify the cached installer.".to_owned())?
}

fn verify_cached_installer(directory: &Path, path: &Path, sha256: &str) -> Result<(std::path::PathBuf, fs::File), String> {
    let digest = normalize_expected_sha256(Some(sha256.to_owned()))?.ok_or("Missing installer checksum.")?;
    let installer=cached_installer_path(directory,path)?;
    let mut file = open_regular_file(&installer)?;
    if digest_reader(&mut file)? != digest {
        return Err("Cached installer failed SHA-256 verification. Download it again.".into());
    }
    Ok((installer, file))
}

#[tauri::command]
async fn verify_cached_release_signature(app:tauri::AppHandle,path:String,url:String,file_name:String,source_id:String,source_url:String,reviewed_version:String,expected_sha256:Option<String>,sha256:String)->Result<signature::Report,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
        let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let expected=normalize_expected_sha256(expected_sha256)?;
        let digest=normalize_expected_sha256(Some(sha256))?.ok_or("Missing installer checksum.")?;
        if expected.as_ref().is_some_and(|value|value!=&digest){return Err("Published SHA-256 verification failed.".into());}
        let name=verified_cache_name(&url,&file_name,expected.as_deref().unwrap_or("unverified"),Some(&source_id))?;
        let (installer,_handle)=verify_cached_installer(&directory,Path::new(&path),&digest)?;
        if installer.file_name().and_then(|v|v.to_str())!=Some(name.as_str()){return Err("Cached installer belongs to a different release asset.".into());}
        require_cached_asset_binding(&directory,&name,&source_id,&url,&file_name,expected.as_deref(),&digest)?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let row=tracked_authority::catalog_source(&config,&source_id)?;
        if row["url"].as_str()!=Some(source_url.as_str()){return Err("Signature source binding changed.".into());}
        let (evidence,_)=signature::inspect_release(&config,&source_id,&source_url,&reviewed_version,&url,&file_name,expected.as_deref(),&installer)?;
        if file_digest(&installer)?!=digest{return Err("Package changed during signature verification.".into());}
        Ok(evidence)
    }).await.map_err(|_|"Signature verification worker failed.".to_owned())?
}

#[tauri::command]
async fn open_cached_installer(app: tauri::AppHandle, path: String, sha256: String, source_id:String,source_url:String,version:String,asset_url:String,file_name:String,expected_sha256:Option<String>,historical:Option<bool>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=admit_gui_mutation(&app)?;
        open_cached_installer_inner(app,path,sha256,source_id,source_url,version,asset_url,file_name,expected_sha256,historical.unwrap_or(false))
    })
        .await.map_err(|_|"Installer launch worker failed.".to_owned())?
}

// Every install route uses the same reviewed release and cache identity contract.
fn historical_proof(app:&tauri::AppHandle,config:&Path,source_id:&str,source_url:&str,version:&str,asset_url:&str,file_name:&str,expected:Option<String>,historical:bool)->Result<Option<release_native::HistoricalProof>,String>{
    if !historical{return Ok(None);}
    let row=tracked_authority::source(config,source_id)?;
    if row["url"].as_str()!=Some(source_url)||row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null(){return Err("Historical source binding changed.".into());}
    let expected=normalize_expected_sha256(expected)?;
    let cache=app.state::<provider_http::PageCache>();
    let tokens=app.state::<github::ApiTokenState>();
    let proof=tauri::async_runtime::block_on(async{
        tokio::time::timeout(Duration::from_secs(90),release_native::historical_proof(&row,version,asset_url,file_name,expected.as_deref(),cache.inner(),tokens.inner())).await
    }).map_err(|_|"Historical release verification timed out.")??;
    Ok(Some(proof))
}
#[tauri::command]
async fn review_historical_release(app:tauri::AppHandle,source_id:String,source_url:String,version:String,asset_url:String,file_name:String,expected_sha256:Option<String>)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let proof=historical_proof(&app,&config,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256.clone(),true)?;
        let row=tracked_authority::source(&config,&source_id)?;
        let expected=normalize_expected_sha256(expected_sha256)?;
        require_reviewed_release(&row,&version,&asset_url,&file_name,expected.as_deref(),proof.as_ref())
    }).await.map_err(|_|"Historical release review worker failed.".to_owned())?
}
// A malformed persisted checksum is not an absent published checksum.
fn stored_release_checksum(row:&serde_json::Value)->Result<Option<String>,String>{
    match &row["sha256"]{
        serde_json::Value::Null=>Ok(None),
        serde_json::Value::String(value)=>normalize_expected_sha256(Some(value.clone())),
        _=>Err("The stored published SHA-256 checksum is invalid.".into()),
    }
}
fn release_observation_allows_download(row:&serde_json::Value)->bool{
    matches!(&row["releaseCheckSucceeded"],serde_json::Value::Null|serde_json::Value::Bool(true))
}
fn release_integrity_allows_mutation(row:&serde_json::Value)->bool{
    matches!(&row["hashVerified"],serde_json::Value::Null|serde_json::Value::Bool(true))&&
        match &row["verificationStatus"]{
            serde_json::Value::Null=>true,
            serde_json::Value::String(status)=>matches!(status.as_str(),"verified"|"pending"|"unverified"|"unavailable"),
            _=>false,
        }
}
fn require_reviewed_release(row:&serde_json::Value,version:&str,asset_url:&str,file_name:&str,expected:Option<&str>,historical:Option<&release_native::HistoricalProof>)->Result<(),String>{
    let tag=version;
    if version.trim().is_empty()||version.len()>1024||version.chars().any(char::is_control)||
        !version_semantics::policy_allows(row,Some(tag),false){
        return Err("The reviewed release is blocked by the current version policy.".into());
    }
    parse_https_url(asset_url,"The reviewed asset requires HTTPS.")?;
    if let Some(proof)=historical{
        if !proof.matches(row,version,asset_url,file_name,expected){return Err("Historical asset proof expired or the source binding changed.".into());}
        if row["version"].as_str()==Some(version)&&row["assetUrl"].as_str()==Some(asset_url)&&
            (!release_integrity_allows_mutation(row)||stored_release_checksum(row)?.as_deref()!=expected){
            return Err("The selected historical asset has invalid or changed verification evidence.".into());
        }
    }else{
        if !release_observation_allows_download(row)||row["version"].as_str()!=Some(version)||
            row["assetUrl"].as_str()!=Some(asset_url)||row["assetName"].as_str()!=Some(file_name)||
            stored_release_checksum(row)?.as_deref()!=expected||!release_integrity_allows_mutation(row){
            return Err("Reviewed release asset changed or failed verification.".into());
        }
    }
    Ok(())
}
fn require_cached_asset_binding(cache:&Path,name:&str,source_id:&str,asset_url:&str,file_name:&str,expected:Option<&str>,actual_sha256:&str)->Result<(),String>{
    let actual=normalize_expected_sha256(Some(actual_sha256.to_owned()))?.ok_or("Missing installer checksum.")?;
    if expected.is_some_and(|digest|digest!=actual.as_str()){return Err("Published SHA-256 verification failed.".into());}
    let key=verified_cache_name(asset_url,file_name,expected.unwrap_or("unverified"),Some(source_id))?;
    if key!=name{return Err("Cached installer belongs to a different release asset.".into());}
    let size=open_regular_file(&cache.join(name))?.metadata().map_err(|e|e.to_string())?.len();
    if !load_download_meta(cache,name).is_some_and(|m|m.source_id.as_deref()==Some(source_id)&&m.received==size&&m.sha256.as_deref().is_none_or(|v|v==actual.as_str())){
        return Err("Cached installer belongs to a different or unbound release asset. Download it again.".into());
    }
    Ok(())
}
fn require_cached_direct_binding(config:&Path,cache:&Path,name:&str,source_id:&str,source_url:&str,version:&str,asset_url:&str,file_name:&str,expected_sha256:Option<String>,actual_sha256:&str,historical:Option<&release_native::HistoricalProof>)->Result<(),String>{
    package_managers::require_native_idle(config)?;
    let row=tracked_authority::source(config,source_id)?;
    tracked_authority::direct(&row)?;
    if row["url"].as_str()!=Some(source_url){return Err("Reviewed repository binding changed.".into());}
    let expected=normalize_expected_sha256(expected_sha256)?;
    require_reviewed_release(&row,version,asset_url,file_name,expected.as_deref(),historical)?;
    require_cached_asset_binding(cache,name,source_id,asset_url,file_name,expected.as_deref(),actual_sha256)
}
fn open_cached_installer_inner(app:tauri::AppHandle,path:String,sha256:String,source_id:String,source_url:String,version:String,asset_url:String,file_name:String,expected_sha256:Option<String>,historical:bool)->Result<(),String>{
    let state = app.state::<DownloadsState>();
    let _transfer = state.transfer.try_lock().map_err(|_| "Another download or cache operation is active.")?;
    let directory = app.path().app_cache_dir().map_err(|e| e.to_string())?;
    let (installer, _verified_file) = verify_cached_installer(&directory, Path::new(&path), &sha256)?;
    let name=installer.file_name().and_then(|v|v.to_str()).ok_or("Invalid cached installer name.")?;
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    let proof=historical_proof(&app,&config,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256.clone(),historical)?;
    require_cached_direct_binding(&config,&directory,name,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256.clone(),&sha256,proof.as_ref())?;
    let published=normalize_expected_sha256(expected_sha256.clone())?;
    let (_,signature_policy)=signature::require_release(&config,&source_id,&source_url,&version,&asset_url,&file_name,published.as_deref(),&installer)?;
    require_cached_direct_binding(&config,&directory,name,&source_id,&source_url,&version,&asset_url,&file_name,expected_sha256,&sha256,proof.as_ref())?;
    #[cfg(unix)]
    if file_digest(&installer)?!=normalize_expected_sha256(Some(sha256))?.ok_or("Missing installer checksum.")?{return Err("Package changed during signature verification.".into());}
    signature::require_same_policy(&config,&source_id,&signature_policy)?;
    #[cfg(target_os = "linux")]
    {
        if has_appimage_extension(&installer) || is_executable(&installer) {
            ensure_executable(&installer)?;
            return launch_executable(&installer);
        }
        if running_as_appimage() {
            return open_with_host_environment(installer.to_str().ok_or("Invalid installer path.")?);
        }
    }
    // Windows shell handlers expect ordinary DOS paths rather than verbatim paths.
    let verified_path = installer.to_str().ok_or("Invalid installer path.")?;
    #[cfg(windows)]
    let verified_path = verified_path.strip_prefix(r"\\?\").filter(|p| p.as_bytes().get(1) == Some(&b':')).ok_or("Installer is not on a local Windows drive.")?;
    tauri_plugin_opener::open_path(verified_path, None::<&str>).map_err(|error| error.to_string())
}

#[cfg_attr(not(unix), allow(dead_code))]
fn has_appimage_extension(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("appimage"))
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(unix)]
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn ensure_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt,PermissionsExt};
    let file=open_regular_file(path)?;
    let meta=file.metadata().map_err(|e|e.to_string())?;
    if meta.uid()!=unsafe{libc::geteuid()}||meta.nlink()!=1{return Err("Executable ownership or links are unsafe.".into());}
    let mode=meta.permissions().mode();
    if mode&0o7000!=0{return Err("Special executable permission bits are not supported.".into());}
    if mode&0o100==0{file.set_permissions(fs::Permissions::from_mode((mode&0o777)|0o100)).map_err(|e|e.to_string())?;}
    Ok(())
}

#[cfg(target_os = "linux")]
fn running_as_appimage() -> bool {
    std::env::var_os("APPIMAGE").is_some() && std::env::var_os("APPDIR").is_some()
}

#[cfg(target_os = "linux")]
fn launch_executable(path: &Path) -> Result<(), String> {
    let mut command = Command::new(path);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Some(parent) = path.parent() {
        command.current_dir(parent);
    }
    strip_appdir_environment(&mut command);
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

#[cfg(target_os = "linux")]
fn open_with_host_environment(path: &str) -> Result<(), String> {
    let mut last_error = "No program was available to open the installer.".to_owned();
    for program in ["xdg-open", "gio", "kde-open"] {
        let mut command = Command::new(program);
        if program == "gio" {
            command.arg("open");
        }
        command.arg(path);
        command
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        strip_appdir_environment(&mut command);
        match command.spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                return Ok(());
            }
            Err(error) => last_error = error.to_string(),
        }
    }
    Err(last_error)
}

#[cfg(target_os = "linux")]
fn strip_appdir_environment(command: &mut Command) {
    let appdir = std::env::var("APPDIR").unwrap_or_default();
    if !appdir.is_empty() {
        let appdir_prefix = format!("{appdir}/");
        for (key, value) in std::env::vars_os() {
            let value = value.to_string_lossy();
            if !value.contains(appdir.as_str()) {
                continue;
            }
            let kept: Vec<&str> = value
                .split(':')
                .filter(|entry| {
                    !entry.is_empty()
                        && *entry != appdir.as_str()
                        && !entry.starts_with(appdir_prefix.as_str())
                })
                .collect();
            if kept.is_empty() {
                command.env_remove(&key);
            } else {
                command.env(&key, kept.join(":"));
            }
        }
    }
    for key in ["APPIMAGE", "APPDIR", "ARGV0"] {
        command.env_remove(key);
    }
}

#[tauri::command]
async fn open_in_editor(app:tauri::AppHandle,path:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let requested=Path::new(&path);
        let name=requested.file_name().and_then(|v|v.to_str()).ok_or("Invalid editor file.")?;
        if !matches!(name,"settings.json"|"keymap.json"|"styles.css"|"init.js"|"theme"){return Err("Only Updainium configuration files can be opened in the editor.".into());}
        let directory=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let expected=directory.join(name);
        if name=="init.js" && requested==expected {
            fs::create_dir_all(&directory).map_err(|e|e.to_string())?;
            crate::appearance::checked_dir(&directory)?;
            if let Err(error)=fs::symlink_metadata(&expected){
                if error.kind()!=std::io::ErrorKind::NotFound{return Err(error.to_string());}
                fs::OpenOptions::new().write(true).create_new(true).open(&expected).map_err(|e|e.to_string())?;
            }
        }
        check_regular_file(&expected)?;
        let canonical=fs::canonicalize(&expected).map_err(|e|e.to_string())?;
        if fs::canonicalize(requested).map_err(|e|e.to_string())?!=canonical{return Err("The requested file is outside the application configuration.".into());}
        #[cfg(windows)]{
            let system=std::env::var_os("SystemRoot").map(std::path::PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory unavailable.")?;
            let editor=system.join("System32").join("notepad.exe");
            check_regular_file(&editor)?;
            // Pass the path as one native argument. Never use cmd/start, file
            // associations or a shell: configuration names include init.js.
            Command::new(editor).arg(&expected).spawn().map_err(|e|e.to_string())?;
            return Ok(());
        }
        #[cfg(unix)]{
            use std::sync::atomic::AtomicUsize;
            static EDITORS:AtomicUsize=AtomicUsize::new(0);
            struct EditorLease;
            impl Drop for EditorLease{fn drop(&mut self){EDITORS.fetch_sub(1,Ordering::AcqRel);}}
            EDITORS.fetch_update(Ordering::AcqRel,Ordering::Acquire,|n|(n<8).then_some(n+1)).map_err(|_|"Too many editor launches are active.")?;
            let lease=EditorLease;
            #[cfg(target_os="macos")]
            let mut command={let mut c=Command::new("/usr/bin/open");c.arg("-t").arg(&expected);c};
            #[cfg(target_os="linux")]
            let mut command={
                let editor=std::env::var_os("VISUAL").or_else(||std::env::var_os("EDITOR"))
                    .filter(|p|Path::new(p).is_absolute()&&Path::new(p).is_file())
                    .or_else(||["/usr/bin/gnome-text-editor","/usr/bin/gedit","/usr/bin/kate","/usr/bin/kwrite","/usr/bin/xed","/usr/bin/mousepad","/usr/bin/leafpad"].iter().find(|p|Path::new(p).is_file()).map(|p|std::ffi::OsString::from(*p)))
                    .ok_or("No supported text editor found. Configure an absolute VISUAL or EDITOR executable.")?;
                let mut c=Command::new(editor);c.arg(&expected);strip_appdir_environment(&mut c);c
            };
            #[cfg(not(any(target_os="linux",target_os="macos")))]
            let mut command:Command=return Err("Opening the configuration editor is unavailable on this platform.".into());
            command.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
            // Start the process on a bounded reaper thread; do not keep an IPC
            // request or the main event loop waiting for the editor to exit.
            let (send,receive)=std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new().name("config-editor".into()).spawn(move||{
                let _lease=lease;
                match command.spawn(){
                    Ok(mut child)=>{let _=send.send(Ok(()));let _=child.wait();}
                    Err(error)=>{let _=send.send(Err(error.to_string()));}
                }
            }).map_err(|e|e.to_string())?;
            return receive.recv_timeout(Duration::from_secs(5)).map_err(|_|"Editor launch acknowledgement unavailable.".to_owned())?;
        }
        #[allow(unreachable_code)]
        Err("Opening the configuration editor is unavailable on this platform.".into())
    }).await.map_err(|_|"Configuration editor worker failed.".to_owned())?
}

fn show_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    #[cfg(target_os = "macos")]
    let _ = app.set_dock_visibility(true);
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[tauri::command]
async fn read_settings(app: tauri::AppHandle) -> Result<Option<String>, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || external_store::read_settings(&dir))
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn read_settings_snapshot(app:tauri::AppHandle)->Result<external_store::SettingsSnapshot,String>{
    let dir=app.path().app_config_dir().map_err(|e|e.to_string())?;
    tauri::async_runtime::spawn_blocking(move||external_store::settings_snapshot(&dir)).await.map_err(|e|e.to_string())?
}
static SETTINGS_TRANSACTION:std::sync::Mutex<()>=std::sync::Mutex::new(());

#[tauri::command]
async fn recover_settings(app: tauri::AppHandle, content: String,expected_revision:String,appearance:Option<appearance::Appearance>) -> Result<Option<String>, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=admit_gui_mutation(&app)?;
        let state=app.state::<DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"An installation or transfer is active; recovery is blocked.")?;
        let _transaction=SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        package_managers::require_native_idle(&dir)?;
        external_store::require_revision(&dir,&expected_revision)?;
        let result=appearance::with_appearance_checked(&dir,appearance,&expected_revision,&content,||external_store::recover_settings_checked(&dir,&content,&expected_revision));
        if result.is_ok(){package_managers::cancel_disabled_queries(&dir);}
        result
    })
        .await.map_err(|e| e.to_string())?
}

#[tauri::command]
async fn write_settings_atomic(app: tauri::AppHandle, content: String,expected_revision:String,appearance:Option<appearance::Appearance>,restoring_backup:Option<bool>,catalog_review:Option<shared_catalog::CatalogCommitReview>) -> Result<String, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    let catalog_guard=match catalog_review{Some(review)=>Some(shared_catalog::guard_catalog_commit(&app,review).await?),None=>None};
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=admit_gui_mutation(&app)?;
        let state=app.state::<DownloadsState>();
        let _transfer=if restoring_backup==Some(true){Some(state.transfer.try_lock().map_err(|_|"An installation or transfer is active; backup restore is blocked.")?)}else{None};
        let _transaction=SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        if restoring_backup==Some(true){package_managers::require_native_idle(&dir)?;}
        external_store::require_revision(&dir,&expected_revision)?;
        if let Some(guard)=&catalog_guard{guard.prepare(&dir,&content)?;}
        let commit=||appearance::with_appearance_checked(&dir,appearance,&expected_revision,&content,||external_store::write_settings_checked(&dir,&content,&expected_revision));
        let result=match &catalog_guard{Some(guard)=>guard.commit(commit),None=>commit()};
        if result.is_ok(){package_managers::cancel_disabled_queries(&dir);}
        result
    })
        .await.map_err(|e| e.to_string())?
}

struct TrayStatusItem(MenuItem<tauri::Wry>);
#[derive(Default)]
struct WindowLifecycle{
    background:AtomicBool,shown:AtomicBool,safe_appearance:AtomicBool,
    exit_sequence:AtomicU64,exit_request:AtomicU64,
    mutations:shutdown_gate::MutationGate,
    exit_update:std::sync::Mutex<Option<(u64,self_update::PreparedExit)>>,
}

pub(crate) fn admit_gui_mutation<R:tauri::Runtime>(app:&tauri::AppHandle<R>)->Result<shutdown_gate::MutationLease,String>{
    app.state::<WindowLifecycle>().mutations.admit()
}

fn enable_safe_appearance(app:&tauri::AppHandle){
    app.state::<WindowLifecycle>().safe_appearance.store(true,Ordering::Release);
    let _=app.emit("safe-appearance-enabled",());
}
#[tauri::command]
fn safe_appearance_enabled(app:tauri::AppHandle)->bool{
    app.state::<WindowLifecycle>().safe_appearance.load(Ordering::Acquire)
}

#[tauri::command]
fn set_tray_update_status(app:tauri::AppHandle,count:usize,complete:Option<bool>)->Result<(),String>{
    let Some(status)=app.try_state::<TrayStatusItem>() else{return Ok(());};
    let text=match (count,complete==Some(true)){
        (0,true)=>"Everything is up to date".to_string(),(0,false)=>"No confirmed updates (check incomplete)".to_string(),
        (1,true)=>"1 update available".to_string(),(1,false)=>"1 update confirmed (check incomplete)".to_string(),
        (n,true)=>format!("{n} updates available"),(n,false)=>format!("{n} updates confirmed (check incomplete)"),
    };
    status.0.set_text(text).map_err(|e|e.to_string())
}

#[tauri::command]
fn get_background_mode(app:tauri::AppHandle)->bool{
    app.state::<WindowLifecycle>().background.load(Ordering::Acquire)
}

#[tauri::command]
fn set_background_mode(app:tauri::AppHandle,enabled:bool)->Result<(),String>{
    let state=app.state::<WindowLifecycle>();
    // Disable the hide-on-close policy immediately, even if the tray backend
    // fails to remove its icon. Enabling requires positive tray evidence.
    if !enabled{state.background.store(false,Ordering::Release);}
    let Some(tray)=app.tray_by_id("main") else{
        return if enabled{Err("The system tray is unavailable.".into())}else{Ok(())};
    };
    match tray.set_visible(enabled){
        Ok(())=>{state.background.store(enabled,Ordering::Release);Ok(())}
        Err(error)=>{state.background.store(false,Ordering::Release);Err(error.to_string())}
    }
}

fn https_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let url = attempt.url();
            if attempt.previous().len() < 10 && url.scheme() == "https" && url.host_str().is_some() && url.username().is_empty() && url.password().is_none() {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|error| error.to_string())
}

fn parse_https_url(url: &str, rejection: &'static str) -> Result<reqwest::Url, String> {
    let parsed = reqwest::Url::parse(url).map_err(|error| error.to_string())?;
    if parsed.scheme() != "https" || parsed.host_str().is_none() || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(rejection.into());
    }
    Ok(parsed)
}

#[cfg(test)]
fn token_for_host<'a>(url: &reqwest::Url, token: Option<&'a str>) -> Option<&'a str> {
    (url.host_str() == Some("api.github.com")).then_some(token).flatten()
}

#[tauri::command]
async fn fetch_release_metadata(
    api_urls: Vec<String>,
    private_access: Option<private_provider::PrivateAccess>,
    token_state: tauri::State<'_, github::ApiTokenState>,
    cache: tauri::State<'_, provider_http::PageCache>,
    request_id:Option<String>,requests:tauri::State<'_,provider_http::MetadataRequests>,
    complete_release_list:Option<bool>,
) -> Result<serde_json::Value, String> {
    requests.run(request_id,async{
        let page=if complete_release_list==Some(true){
            provider_http::fetch_release_list(&cache,&token_state,api_urls,provider_http::Mode::PublicTracking,private_access).await?
        }else{provider_http::fetch_page(&cache,&token_state,api_urls,provider_http::Mode::PublicTracking,private_access).await?};
        if complete_release_list==Some(true)&&page.has_next!=Some(false){return Err("Release search is incomplete after the page limit. Review exact releases in history.".into());}
        Ok(page.payload)
    }).await
}

#[tauri::command]
async fn fetch_repository_icon(
    api_url: String,
    private_access: Option<private_provider::PrivateAccess>,
    token_state: tauri::State<'_, github::ApiTokenState>,
    cache: tauri::State<'_, provider_http::PageCache>,
) -> Result<Option<String>, String> {
    let payload = provider_http::fetch_page(&cache, &token_state, vec![api_url], provider_http::Mode::PublicTracking,private_access)
        .await?.payload;
    let icon_url = payload.get("avatar_url").and_then(serde_json::Value::as_str)
        .or_else(|| payload.get("owner").and_then(|owner| owner.get("avatar_url")).and_then(serde_json::Value::as_str));
    match icon_url {
        Some(url) => parse_https_url(url, "The repository icon must come from an HTTPS source.").map(|url| Some(url.to_string())),
        None => Ok(None),
    }
}

#[tauri::command]
fn get_platform() -> Platform {
    Platform {
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
    }
}

fn native_observation_workers()->&'static request_registry::BlockingWorkerBudget{
    static BUDGET:std::sync::OnceLock<request_registry::BlockingWorkerBudget>=std::sync::OnceLock::new();
    BUDGET.get_or_init(||request_registry::BlockingWorkerBudget::new(4))
}
#[tauri::command]
async fn identify_installed_app_identifier(app_name:String)->Result<Option<String>,String>{
    native_observation_workers().run(std::time::Duration::from_secs(30),move||{
        if app_name.len()>256||app_name.chars().any(char::is_control)||normalized_app_name(&app_name).is_empty(){return Err("Enter a valid repository name to identify the installed app.".into());}
        #[cfg(any(windows,target_os="macos"))]
        {return installed_inventory::suggest_by_name(&app_name);}
        #[cfg(target_os="linux")]
        {return direct_linux::suggest_by_name(&app_name);}
        #[allow(unreachable_code)]
        Err("Installed app identification is unavailable on this platform.".into())
    }).await
}

#[tauri::command]
async fn identify_app_identifier_from_path(path: String) -> Result<String, String> {
    native_observation_workers().run(std::time::Duration::from_secs(30),move||identify_app_identifier_from_path_inner(path)).await
}
fn identify_app_identifier_from_path_inner(path:String)->Result<String,String>{
    let path = std::path::Path::new(&path);
    if !path.exists() {
        return Err("The selected app file does not exist.".into());
    }

    #[cfg(target_os = "macos")]
    {
        return identify_macos_app_identifier_from_path(path);
    }
    #[cfg(target_os = "windows")]
    {
        return identify_windows_app_identifier_from_path(path);
    }
    #[cfg(target_os = "linux")]
    {
        return identify_linux_app_identifier_from_path(path);
    }
    #[allow(unreachable_code)]
    Err("App identification from a file is not supported on this operating system.".into())
}

fn normalized_app_name(name: &str) -> String {
    name.chars()
        .filter(|character| character.is_ascii_alphanumeric())
        .map(|character| character.to_ascii_lowercase())
        .collect()
}

#[cfg(target_os = "macos")]
fn identify_macos_app_identifier_from_path(path:&Path)->Result<String,String>{
    let (id,_,unique)=installed_inventory::resolve_macos_path(path)?;
    if !unique{return Err("The selected bundle has no unique supported installed identity.".into());}
    Ok(id)
}

#[cfg(target_os = "windows")]
fn identify_windows_app_identifier_from_path(path:&Path)->Result<String,String>{
    installed_inventory::resolve_windows_path(path).map(|(id,_)|id)
}

#[cfg(target_os = "linux")]
fn identify_linux_app_identifier_from_path(path:&Path)->Result<String,String>{direct_linux::identify_path(path)}

#[tauri::command]
async fn get_installed_app_version(identifier: String, expected_scope: Option<String>, expected_manager: Option<String>) -> Result<Option<String>, String> {
    native_observation_workers().run(std::time::Duration::from_secs(30),move||{
        if let Some(manager)=expected_manager.as_deref(){
            if manager!="dnf"||expected_scope.as_deref()!=Some("system"){return Err("Unsupported scoped RPM migration request.".into());}
            #[cfg(target_os="linux")] {return direct_linux::rpm_migration_version(&identifier);}
            #[cfg(not(target_os="linux"))] {return Err("RPM migration is unavailable on this operating system.".into());}
        }
        get_installed_app_version_inner(identifier,expected_scope)
    }).await
}
fn get_installed_app_version_inner(identifier:String,expected_scope:Option<String>)->Result<Option<String>,String>{
    validate_identifier(&identifier)?;

    #[cfg(target_os = "macos")]
    {
        if expected_scope.is_some() { return Err("Scoped direct migration is unavailable on macOS.".into()); }
        return installed_macos_version(&identifier);
    }
    #[cfg(target_os = "windows")]
    {
        return installed_windows_version(&identifier, expected_scope.as_deref());
    }
    #[cfg(target_os = "linux")]
    {
        if expected_scope.as_deref().is_some_and(|scope| scope != "system") { return Err("Invalid direct package installation scope.".into()); }
        return installed_linux_version(&identifier, expected_scope.is_some());
    }
    #[allow(unreachable_code)]
    Err("Installed app detection is not supported on this operating system.".into())
}

pub(crate) fn validate_identifier(identifier: &str) -> Result<(), String> {
    if identifier.is_empty() || identifier.len()>256 || identifier.starts_with('-') || identifier.trim()!=identifier
        || !identifier
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || " .-_{}+~:@".contains(character))
    {
        return Err("The app/package identifier contains unsupported characters.".into());
    }
    Ok(())
}

fn current_direct_review(config:&Path,source_id:&str,source_url:&str,identifier:&str,version:&str)->Result<(),String>{
    let raw=external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    tracked_authority::reviewed_direct_uninstall(&root,source_id,source_url,identifier,version)
}
#[tauri::command]
async fn review_direct_uninstall(app:tauri::AppHandle,identifier:String,source_id:String,source_url:String,expected_version:String)->Result<String,String>{
    validate_identifier(&identifier)?;
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    native_observation_workers().run(Duration::from_secs(45),move||{
        package_managers::require_native_idle(&config)?;
        current_direct_review(&config,&source_id,&source_url,&identifier,&expected_version)?;
        let (_,_,review)=uninstall_app_plan(&identifier,&expected_version)?;
        current_direct_review(&config,&source_id,&source_url,&identifier,&expected_version)?;
        Ok(review)
    }).await
}
#[tauri::command]
async fn uninstall_app(app:tauri::AppHandle,identifier:String,source_id:String,source_url:String,expected_version:String,review_fingerprint:String)->Result<(),String>{
    validate_identifier(&identifier)?;
    let cancelled=Arc::new(AtomicBool::new(false));
    let _cancel_on_drop=request_registry::CancelOnDrop(cancelled.clone());
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let _admission=admit_gui_mutation(&app)?;
        let state=app.state::<DownloadsState>();
        let transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
        let _operation=ordinary_process::admit()?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        package_managers::require_native_idle(&config)?;
        current_direct_review(&config,&source_id,&source_url,&identifier,&expected_version)?;
        let (command,msi,observed)=uninstall_app_plan(&identifier,&expected_version)?;
        tracked_authority::require_review_fingerprint(&observed,&review_fingerprint)?;
        // Expensive native observation is outside the catalog transaction. The
        // actual catalog binding and durable launch intent are checked together.
        let settings=SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        current_direct_review(&config,&source_id,&source_url,&identifier,&expected_version)?;
        let owned=ordinary_process::spawn(&config,&source_id,"uninstall",&expected_version,command,&cancelled)?;
        drop(settings);
        // Uninstallers do not consume the installer cache. The durable journal
        // and worker-owned mutation lease still exclude conflicting mutations.
        drop(transfer);
        let (status,token)=owned.wait(&config)?;
        if !status.success()&&!(msi&&matches!(status.code(),Some(1641|3010))){
            return Err("The native uninstaller exited without success. Review the installed state in Downloads and operations.".into());
        }
        let removed={
            #[cfg(target_os="macos")] {installed_macos_version(&identifier)?}
            #[cfg(windows)] {installed_windows_version(&identifier,None)?}
            #[cfg(target_os="linux")] {installed_linux_version(&identifier,false)?}
            #[cfg(not(any(windows,target_os="macos",target_os="linux")))] {Some(expected_version.clone())}
        };
        if removed.is_some(){return Err("Uninstaller exited, but removal could not be verified. Review the pending operation.".into());}
        let _settings=SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        ordinary_process::clear(&config,&token)?;
        Ok(())
    });
    match tokio::time::timeout(Duration::from_secs(120),worker).await{
        Ok(result)=>result.map_err(|_|"Native uninstall worker failed; refresh installation state.".to_owned())?,
        Err(_)=>Err("Uninstall observation timed out. The original process, if started, remains supervised. Review Downloads and operations before retrying.".into())
    }
}
fn uninstall_app_plan(identifier:&str,expected_version:&str)->Result<(Command,bool,String),String>{
    #[cfg(target_os="macos")] {return direct_macos::uninstall_plan(identifier,expected_version);}
    #[cfg(windows)] {return direct_windows::uninstall_plan(identifier,expected_version);}
    #[cfg(target_os="linux")] {return direct_linux::uninstall_plan(identifier,expected_version);}
    #[allow(unreachable_code)]
    Err("Uninstalling apps is not supported on this operating system.".into())
}

#[cfg(target_os = "macos")]
fn installed_macos_version(identifier:&str)->Result<Option<String>,String>{direct_macos::version(identifier)}

#[cfg(target_os = "windows")]
fn installed_windows_version(identifier:&str,expected_scope:Option<&str>)->Result<Option<String>,String>{direct_windows::version(identifier,expected_scope)}

#[cfg(target_os = "linux")]
fn installed_linux_version(identifier:&str,debian_only:bool)->Result<Option<String>,String>{direct_linux::version(identifier,debian_only)}

fn sanitize_download_file_name(file_name: &str) -> Result<String, String> {
    let safe_name: String = file_name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if safe_name.is_empty() || safe_name.starts_with('.') {
        return Err("The installer file name is not valid.".into());
    }
    Ok(safe_name)
}

fn normalize_expected_sha256(expected_sha256: Option<String>) -> Result<Option<String>, String> {
    expected_sha256
        .map(|digest| {
            let normalized = digest.strip_prefix("sha256:").unwrap_or(&digest);
            if normalized.len() == 64 && normalized.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                Ok(normalized.to_ascii_lowercase())
            } else {
                Err("The published SHA-256 checksum is invalid.".to_owned())
            }
        })
        .transpose()
}

fn cache_directory(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    let directory = app
        .path()
        .app_cache_dir()
        .map_err(|error| error.to_string())?;
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    cache_permissions::validate_directory(&directory)?;
    #[cfg(unix)]
    cache_permissions::tighten_private_directory(&directory)?;
    Ok(directory)
}

fn verified_cache_name(url: &str, file_name: &str, digest: &str, source: Option<&str>) -> Result<String, String> {
    let name = sanitize_download_file_name(file_name)?;
    if name.len() > 160 || name.ends_with('.') || is_installer_sidecar(Path::new(&name)) { return Err("Invalid installer file name or extension.".into()); }
    let key = format!("{:x}", Sha256::digest(format!("{}\0{}\0{}\0{}",source.unwrap_or(""),url,digest,name).as_bytes()));
    Ok(format!("asset-{key}-{name}"))
}

fn check_regular_file(path: &Path) -> Result<(), String> {
    let meta = fs::symlink_metadata(path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.file_type().is_symlink() { return Err("Invalid cached or package file.".into()); }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 { return Err("Reparse points are not supported for package files.".into()); }
    }
    Ok(())
}

fn open_regular_file(path: &Path) -> Result<fs::File, String> {
    check_regular_file(path)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(any(target_os="linux",target_os="macos"))]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(|e| e.to_string())?;
    let opened = file.metadata().map_err(|e|e.to_string())?;
    if !opened.is_file() || opened.file_type().is_symlink() { return Err("Invalid package file.".into()); }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if opened.file_attributes() & 0x400 != 0 { return Err("Reparse points are not supported for package files.".into()); }
    }
    #[cfg(any(target_os="linux",target_os="macos"))]
    {
        use std::os::unix::fs::MetadataExt;
        let observed=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
        if !observed.is_file()||observed.dev()!=opened.dev()||observed.ino()!=opened.ino(){return Err("Package file changed during open.".into());}
    }
    Ok(file)
}

/// Compare the opened regular file with both its original metadata and current
/// path. Windows handles from open_regular_file deny concurrent writes/deletes.
fn same_regular_file_metadata(a:&fs::Metadata,b:&fs::Metadata)->bool{
    if !a.is_file()||!b.is_file()||a.file_type().is_symlink()||b.file_type().is_symlink()||
        a.len()!=b.len()||a.modified().ok().zip(b.modified().ok()).is_none_or(|(a,b)|a!=b){return false;}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        if a.dev()!=b.dev()||a.ino()!=b.ino()||a.mode()!=b.mode()||a.ctime()!=b.ctime()||a.ctime_nsec()!=b.ctime_nsec(){return false;}
    }
    #[cfg(windows)]{
        use std::os::windows::fs::MetadataExt;
        if a.file_attributes()&0x400!=0||b.file_attributes()&0x400!=0||a.creation_time()!=b.creation_time()||a.last_write_time()!=b.last_write_time()||a.file_attributes()!=b.file_attributes(){return false;}
    }
    true
}
fn regular_file_unchanged(path:&Path,file:&fs::File,before:&fs::Metadata)->bool{
    file.metadata().is_ok_and(|after|same_regular_file_metadata(before,&after))&&
        fs::symlink_metadata(path).is_ok_and(|current|same_regular_file_metadata(before,&current))
}
fn digest_reader(reader: &mut impl Read) -> Result<String, String> {
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = reader.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}",hash.finalize()))
}

pub(crate) fn file_digest(path: &Path) -> Result<String, String> {
    digest_reader(&mut open_regular_file(path)?)
}

const PREFETCH_ASSET_LIMIT:u64=256*1024*1024;
const PREFETCH_CACHE_LIMIT:u64=1024*1024*1024;
fn prefetch_deadline(deadline:std::time::Instant)->Result<(),String>{
    if std::time::Instant::now()>=deadline{return Err("Automatic download deadline exceeded.".into());}Ok(())
}
#[cfg(test)]
fn review_prefetch_cache(directory:&Path,name:&str,expected:&str,deadline:std::time::Instant)->Result<(Option<DigestReview>,u64),String>{
    review_prefetch_cache_controlled(directory,name,expected,&||prefetch_deadline(deadline))
}
fn review_prefetch_cache_controlled(directory:&Path,name:&str,expected:&str,check:&impl Fn()->Result<(),String>)->Result<(Option<DigestReview>,u64),String>{
    check()?;
    cache_permissions::validate_directory(directory)?;
    let path=directory.join(name);
    match fs::symlink_metadata(&path){
        Ok(_)=>{
            let review=reviewed_digest(&path,None,Some(PREFETCH_ASSET_LIMIT),check)?;
            if review.digest==expected{return Ok((Some(review),0));}
        }
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
        Err(e)=>return Err(e.to_string()),
    }
    let mut used=0u64;
    for (index,entry) in fs::read_dir(directory).map_err(|e|e.to_string())?.enumerate(){
        check()?;
        if index>=100_000{return Err("Automatic download cache inventory exceeds limit.".into());}
        let entry=entry.map_err(|e|e.to_string())?;
        let meta=fs::symlink_metadata(entry.path()).map_err(|e|e.to_string())?;
        if meta.file_type().is_symlink(){return Err("Automatic cache contains an unsafe link.".into());}
        #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err("Automatic cache contains a reparse point.".into());}}
        if meta.is_file(){used=used.saturating_add(meta.len());}
        if used>=PREFETCH_CACHE_LIMIT{return Ok((None,0));}
    }
    Ok((None,PREFETCH_CACHE_LIMIT.saturating_sub(used).min(PREFETCH_ASSET_LIMIT)))
}

#[tauri::command]
async fn prefetch_release_asset(app: tauri::AppHandle, url: String, file_name: String, expected_sha256: String, source_id: String, private_access: Option<private_provider::PrivateAccess>) -> Result<DownloadedAsset, String> {
    let admission=crate::admit_gui_mutation(&app)?;
    let transfer=app.state::<DownloadsState>().transfer.clone().try_lock_owned().map_err(|_|"Another download is active.")?;
    let cancelled=Arc::new(AtomicBool::new(false));
    let mut waiter=TransferWaiter{cancelled:cancelled.clone(),settled:false};
    let started=std::time::Instant::now();
    let runtime=tokio::runtime::Handle::current();
    let result=tauri::async_runtime::spawn_blocking(move||{
        let _admission=admission;let _transfer=transfer;
        runtime.block_on(async{
            let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
            let raw=external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
            let root:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
            let access=authorize_prefetch(&root,&source_id,&url,&file_name,&expected_sha256,private_access.as_ref(),external_store::now_ms())?;
            let deadline=started+download_budget::configured_limit(&root,true);
            let directory=cache_directory(&app)?;
            let check=||{
                if cancelled.load(Ordering::SeqCst){return Err("Automatic download cancelled.".into());}
                prefetch_deadline(deadline)
            };
            let commit_check=||->Result<(),String>{
                check()?;
                let raw=external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
                let current:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
                authorize_prefetch(&current,&source_id,&url,&file_name,&expected_sha256,private_access.as_ref(),external_store::now_ms())?;
                check()
            };
            let watch=async{loop{if let Err(error)=check(){break Err(error);}tokio::time::sleep(Duration::from_millis(100)).await;}};
            // The future is polled on this blocking worker. Synchronous writes,
            // flush, checkpoint and commit cannot outlive its ownership.
            tokio::select!{
                result=prefetch_verified_inner(&directory,app.state::<github::ApiTokenState>().inner(),url.clone(),file_name.clone(),expected_sha256.clone(),source_id.clone(),access,&check,&commit_check)=>result,
                result=watch=>result
            }
        })
    }).await;
    waiter.settled=true;
    result.map_err(|_|"Automatic download worker failed.")?
}

/// Background transfer authorization is derived from the durable catalog, not
/// from the caller's URL, checksum or credential scope.
fn authorize_prefetch(root:&serde_json::Value,id:&str,url:&str,file_name:&str,digest:&str,provided:Option<&private_provider::PrivateAccess>,now:u64)->Result<Option<private_provider::PrivateAccess>,String>{
    let refuse=||"Background download authorization or reviewed asset changed.".to_owned();
    if root["version"]!=1||!external::valid_id(id){return Err(refuse());}
    let sources=root["sources"].as_array().filter(|v|v.len()<=1000).ok_or_else(refuse)?;
    let mut matched=sources.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or_else(refuse)?;
    if matched.next().is_some(){return Err(refuse());}
    tracked_authority::require(row)?;
    if row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null()||row["releaseCheckSucceeded"].as_bool()!=Some(true)||
        version_semantics::policy_ignored(row,now){
        return Err(refuse());
    }
    let checks=&root["plugins"]["updateChecks"];
    let apps=&checks["apps"];
    if !checks.is_object()||(!apps.is_null()&&!apps.is_object()){return Err(refuse());}
    let app=&apps[id];
    if !app.is_null()&&!app.is_object(){return Err(refuse());}
    let local=&app["prefetch"];
    let enabled=if local.is_null(){checks["prefetch"].as_bool()==Some(true)}else{local.as_bool()==Some(true)};
    if !enabled{return Err(refuse());}
    let checked=row["checkedAt"].as_str().and_then(version_semantics::timestamp_ms).ok_or_else(refuse)?;
    if now.checked_sub(checked).is_none_or(|age|age>30*60*1000){return Err(refuse());}
    let version=row["version"].as_str().ok_or_else(refuse)?;
    if digest.len()!=64||!digest.bytes().all(|b|b.is_ascii_hexdigit()){return Err(refuse());}
    let expected=normalize_expected_sha256(Some(digest.to_owned()))?.ok_or_else(refuse)?;
    require_reviewed_release(row,version,url,file_name,Some(&expected),None)?;
    let expected_access=release_native::access(row)?;
    match (&expected_access,provided){
        (None,None)=>(),
        (Some(a),Some(b)) if a.provider==b.provider&&a.repository_url==b.repository_url=>(),
        _=>return Err(refuse()),
    }
    Ok(expected_access)
}
// Own only a temporary file successfully created by this transfer. Dropping
// the async future on timeout must not leave a partial installer in the cache.
struct PrefetchTemporary {path:std::path::PathBuf,owned:bool}
impl Drop for PrefetchTemporary{
    fn drop(&mut self){if self.owned{let _=fs::remove_file(&self.path);}}
}
async fn prefetch_verified_inner(directory:&Path,tokens:&github::ApiTokenState,url:String,file_name:String,expected_sha256:String,source_id:String,private_access:Option<private_provider::PrivateAccess>,check:&impl Fn()->Result<(),String>,commit_check:&impl Fn()->Result<(),String>)->Result<DownloadedAsset,String>{
    check()?;
    cache_permissions::validate_directory(directory)?;
    let parsed = parse_https_url(&url, "The download must come from an HTTPS source.")?;
    let private_scope=private_access.as_ref().map(private_provider::Scope::from_access).transpose()?;
    let credential=if let Some(scope)=&private_scope{scope.validate_asset(&parsed)?;Some(scope.credential(tokens).await?)}else{None};
    let digest=normalize_expected_sha256(Some(expected_sha256))?.ok_or("Published checksum required.")?;
    let name=verified_cache_name(&url,&file_name,&digest,Some(&source_id))?;
    let destination=directory.join(&name);
    let temporary=directory.join(format!(".{name}.download"));
    for path in [&destination,&temporary,&meta_path_for(directory,&name)] {
        match fs::symlink_metadata(path) {
            Ok(_) => check_regular_file(path)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    // A previous process may have crashed. This exact key is exclusively
    // reserved by the catalog/transfer lock; never delete other partials.
    if temporary.exists(){fs::remove_file(&temporary).map_err(|e|e.to_string())?;}
    let (cached,limit)=review_prefetch_cache_controlled(directory,&name,&digest,check)?;
    check()?;
    if let Some(review)=cached{
        commit_check()?;
        review.recheck(&destination)?;
        ensure_verified_cache_binding(directory,&name,Some(&source_id),&digest)?;
        return Ok(DownloadedAsset{path:destination.to_str().ok_or("Invalid cache path.")?.to_owned(),sha256:digest,verified:true});
    }
    if limit==0{return Err("Automatic download cache budget is exhausted.".into());}
    let mut response=if let (Some(scope),Some(credential))=(&private_scope,&credential){
        private_provider::download(scope,credential,parsed,&file_name,None,None).await?
    }else{https_client()?.get(parsed).header(reqwest::header::USER_AGENT,"Updainium").send().await.map_err(|e|e.without_url().to_string())?}.error_for_status().map_err(|e|e.without_url().to_string())?;
    if response.status()!=reqwest::StatusCode::OK{return Err("Automatic download requires a complete response.".into());}
    let expected_len=response.content_length();
    if expected_len.is_some_and(|size|size>limit){return Err("Automatic download exceeds the cache budget.".into());}
    download_budget::check_space(directory,expected_len.unwrap_or(1))?;
    check()?;
    let mut cleanup=PrefetchTemporary{path:temporary,owned:false};
    let mut options=fs::OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&cleanup.path).map_err(|e|e.to_string())?;
    cleanup.owned=true;
    let mut hash=Sha256::new();
    let mut size=0u64;
    while let Some(chunk)=response.chunk().await.map_err(|e|e.without_url().to_string())?{
        check()?;
        size=size.checked_add(chunk.len() as u64).ok_or("Download size overflow.")?;
        if size>limit||expected_len.is_some_and(|len|size>len){return Err("Automatic download exceeds the reviewed size.".into());}
        download_budget::check_space(directory,chunk.len() as u64)?;
        file.write_all(&chunk).map_err(|e|e.to_string())?;
        hash.update(&chunk);
    }
    if expected_len.is_some_and(|len|size!=len)||format!("{:x}",hash.finalize())!=digest{return Err("Automatic download failed published SHA-256 or length verification.".into());}
    check()?;
    file.sync_all().map_err(|e|e.to_string())?;
    drop(file);
    let review=reviewed_digest(&cleanup.path,Some(size),Some(limit),check)?;
    check()?;
    if review.digest!=digest{return Err("Automatic download changed before publication.".into());}
    review.recheck(&cleanup.path)?;
    cache_permissions::validate_directory(directory)?;
    commit_check()?;
    external_store::replace_file(&cleanup.path,&destination).map_err(|e|e.to_string())?;
    cleanup.owned=false;
    #[cfg(unix)]fs::File::open(directory).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
    save_download_meta(directory,&name,&DownloadMeta{etag:None,last_modified:None,received:size,source_id:Some(source_id),sha256:Some(digest.clone())})?;
    Ok(DownloadedAsset{path:destination.to_str().ok_or("Invalid cache path.")?.to_owned(),sha256:digest,verified:true})
}

#[tauri::command]
async fn download_release_asset(
    app: tauri::AppHandle,
    url: String,
    file_name: String,
    expected_sha256: Option<String>,
    download_id: String,
    source_id: Option<String>,
    previous_path: Option<String>,
    private_access: Option<private_provider::PrivateAccess>,
) -> Result<DownloadedAsset, String> {
    download_release_asset_resilient(app,url,file_name,expected_sha256,download_id,Some(3),source_id,previous_path,private_access,None,None,None).await
}

fn meta_path_for(directory: &std::path::Path, safe_name: &str) -> std::path::PathBuf {
    directory.join(format!("{safe_name}.meta"))
}

fn partial_meta_path(directory:&Path,name:&str)->std::path::PathBuf{
    directory.join(format!("{name}.download.meta"))
}
fn missing(path:&Path)->bool{
    matches!(fs::symlink_metadata(path),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
}
fn load_download_meta(directory: &std::path::Path, safe_name: &str) -> Option<DownloadMeta> {
    read_download_meta(&meta_path_for(directory,safe_name))
}
fn read_download_meta(path:&Path)->Option<DownloadMeta>{
    let file=open_regular_file(path).ok()?;
    const MAX_META:u64=64*1024;
    if file.metadata().ok()?.len()>MAX_META{return None;}
    let mut bytes=Vec::new();
    file.take(MAX_META+1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64>MAX_META{return None;}
    serde_json::from_slice(&bytes).ok()
}

// A matching cache name is derived from the exact URL, checksum and source ID.
// Recreate missing sidecar metadata only after the caller verifies that cache key and content.
fn ensure_verified_cache_binding(directory:&Path,name:&str,source_id:Option<&str>,digest:&str)->Result<(),String>{
    let Some(source_id)=source_id else{return Ok(());};
    let received=open_regular_file(&directory.join(name))?.metadata().map_err(|e|e.to_string())?.len();
    if load_download_meta(directory,name).is_some_and(|m|m.source_id.as_deref()==Some(source_id)&&m.received==received&&m.sha256.as_deref()==Some(digest)){return Ok(());}
    save_download_meta(directory,name,&DownloadMeta{etag:None,last_modified:None,received,source_id:Some(source_id.to_owned()),sha256:Some(digest.to_owned())})
}
fn load_partial_meta(directory:&Path,name:&str,source:Option<&str>)->Option<DownloadMeta>{
    // Legacy metadata was shared. Migrate only if no completed file exists
    // and no new (possibly malformed) partial metadata has been published.
    if missing(&partial_path(directory,name)){return None;}
    let path=partial_meta_path(directory,name);
    let meta=if missing(&path)&&missing(&directory.join(name)){load_download_meta(directory,name)}else{read_download_meta(&path)}?;
    (meta.source_id.as_deref()==source&&meta.sha256.is_none()).then_some(meta)
}
fn save_partial_meta(directory:&Path,name:&str,meta:&DownloadMeta)->Result<(),String>{
    write_download_meta_file(&partial_meta_path(directory,name),meta)
}
fn remove_partial_meta(directory:&Path,name:&str){
    let path=partial_meta_path(directory,name);
    if check_regular_file(&path).is_ok(){let _=fs::remove_file(path);}
}
/// Invalidate an old validator/offset before truncating a partial. A crash
/// between truncation and the first checkpoint cannot resurrect an old ETag.
fn restart_partial(directory:&Path,name:&str,source:Option<&str>,etag:Option<String>,last_modified:Option<String>)->Result<fs::File,String>{
    save_partial_meta(directory,name,&DownloadMeta{etag,last_modified,received:0,source_id:source.map(str::to_owned),sha256:None})?;
    open_partial(&partial_path(directory,name),0,true)
}
fn save_download_meta(
    directory: &std::path::Path,
    safe_name: &str,
    meta: &DownloadMeta,
) -> Result<(), String> {
    write_download_meta_file(&meta_path_for(directory,safe_name),meta)
}
fn write_download_meta_file(path:&Path,meta:&DownloadMeta)->Result<(),String>{
    let content = serde_json::to_vec(meta).map_err(|error| error.to_string())?;
    if content.len()>64*1024{return Err("Download metadata exceeds its size limit.".into());}
    match fs::symlink_metadata(&path){
        Ok(_)=>check_regular_file(&path)?,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e.to_string()),
    }
    let nonce=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"System clock unavailable.")?.as_nanos();
    let tmp=path.with_extension(format!("meta-{}-{nonce}.tmp",std::process::id()));
    let mut options=fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]{
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file=options.open(&tmp).map_err(|e|e.to_string())?;
    let result=(||->Result<(),String>{
        file.write_all(&content).map_err(|e|e.to_string())?;
        file.sync_all().map_err(|e|e.to_string())?;
        drop(file);
        external_store::replace_file(&tmp,&path).map_err(|e|e.to_string())?;
        #[cfg(unix)]fs::File::open(path.parent().ok_or("Download metadata directory unavailable.")?).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        Ok(())
    })();
    if result.is_err(){let _=fs::remove_file(&tmp);}
    result
}

// All sequenced state changes and read-back fences run under the registry lock.
async fn set_download_control(app:&tauri::AppHandle,id:&str,sequence:Option<u64>,action:download_control::ControlAction)->Result<bool,String>{
    let state=app.state::<DownloadsState>();
    let downloads=state.downloads.lock().await;
    if let Some(control)=downloads.get(id){control.apply(sequence,action)}else{Ok(false)}
}
#[tauri::command]
async fn cancel_download(app:tauri::AppHandle,download_id:String,sequence:Option<u64>)->Result<bool,String>{
    set_download_control(&app,&download_id,sequence,download_control::ControlAction::Cancel).await
}
#[tauri::command]
async fn pause_download(app:tauri::AppHandle,download_id:String,sequence:Option<u64>)->Result<bool,String>{
    set_download_control(&app,&download_id,sequence,download_control::ControlAction::Pause).await
}
#[tauri::command]
async fn resume_download(app:tauri::AppHandle,download_id:String,sequence:Option<u64>)->Result<bool,String>{
    set_download_control(&app,&download_id,sequence,download_control::ControlAction::Resume).await
}
#[tauri::command]
async fn download_control_state(app:tauri::AppHandle,download_id:String,sequence:Option<u64>)->Result<&'static str,String>{
    let state=app.state::<DownloadsState>();
    let downloads=state.downloads.lock().await;
    if let Some(control)=downloads.get(&download_id){
        control.fence(sequence)?;
        Ok(control.observed())
    }else{Ok("missing")}
}

#[tauri::command]
// Tauri exposes command arguments as a flat object, so this boundary keeps the
// frontend call sites direct instead of nesting options in a struct.
#[allow(clippy::too_many_arguments)]
async fn download_release_asset_resilient(
    app: tauri::AppHandle,
    url: String,
    file_name: String,
    expected_sha256: Option<String>,
    download_id: String,
    max_retries: Option<u32>,
    source_id: Option<String>,
    previous_path: Option<String>,
    private_access: Option<private_provider::PrivateAccess>,
    automatic_from:Option<String>,
    historical:Option<bool>,
    reviewed_version:Option<String>,
) -> Result<DownloadedAsset, String> {
    let admission=admit_gui_mutation(&app)?;
    let state=app.state::<DownloadsState>();
    let transfer=state.transfer.clone().try_lock_owned().map_err(|_|"Another download is active.")?;
    // Register the controls before credentials, provider review and cache hashing.
    // These can await network/keychain work and must not lose cancellation.
    let control = {
        let mut downloads = state.downloads.lock().await;
        let new_control = DownloadControl {
            cancelled: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
            sequence:Arc::new(AtomicU64::new(0)),
            clock:Arc::new(std::sync::Mutex::new(download_budget::ActiveClock::new(std::time::Instant::now()))),
        };
        downloads.clear();
        downloads.insert(download_id.clone(), new_control.clone());
        new_control
    };
    let mut waiter=TransferWaiter{cancelled:control.cancelled.clone(),settled:false};
    let runtime=tokio::runtime::Handle::current();
    let result=tauri::async_runtime::spawn_blocking(move||{
        let _admission=admission;let _transfer=transfer;
        runtime.block_on(async{
            let result=download_release_asset_worker(&app,url,file_name,expected_sha256,&download_id,max_retries,source_id,previous_path,private_access,automatic_from,historical,reviewed_version,&control).await;
            app.state::<DownloadsState>().downloads.lock().await.remove(&download_id);
            result
        })
    }).await;
    waiter.settled=true;
    result.map_err(|_|"Download worker failed.")?
}
async fn download_release_asset_worker(
    app:&tauri::AppHandle,url:String,file_name:String,expected_sha256:Option<String>,download_id:&str,max_retries:Option<u32>,
    source_id:Option<String>,previous_path:Option<String>,private_access:Option<private_provider::PrivateAccess>,
    automatic_from:Option<String>,historical:Option<bool>,reviewed_version:Option<String>,control:&DownloadControl,
)->Result<DownloadedAsset,String>{
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    let root=match external_store::read_settings(&config)?{Some(raw)=>serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?,None=>serde_json::Value::Null};
    control.clock.lock().map_err(|_|"Download clock unavailable.")?.set_limit(download_budget::configured_limit(&root,false));
    control.check_budget()?;
    if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
    let max_retries=max_retries.unwrap_or(5).clamp(1,5);
    let parsed_url=parse_https_url(&url,"The download must come from an HTTPS source.")?;
    let expected_sha256=normalize_expected_sha256(expected_sha256)?;
    let safe_name=verified_cache_name(&url,&file_name,expected_sha256.as_deref().unwrap_or("unverified"),source_id.as_deref())?;
    let directory=cache_directory(app)?;
    let historical=historical.unwrap_or(false);
    if historical&&automatic_from.is_some(){return Err("Historical downloads cannot authorize automatic installation.".into());}
    let access=if let Some(id)=source_id.as_deref(){
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let row=tracked_authority::source(&config,id)?;
        if !row["packageIdentity"].is_null(){return Err("Native packages do not use direct release downloads.".into());}
        let access=release_native::access(&row)?;
        match (&access,&private_access){
            (None,None)=>(),
            (Some(a),Some(b)) if a.provider==b.provider&&a.repository_url==b.repository_url=>(),
            _=>return Err("Download credential scope does not match the tracked repository.".into()),
        }
        if historical{
            let version=reviewed_version.as_deref().ok_or("Missing exact historical tag.")?;
            let proof=download_control::budgeted_transfer(&control,tokio::time::timeout(Duration::from_secs(90),release_native::historical_proof(&row,version,&url,&file_name,expected_sha256.as_deref(),app.state::<provider_http::PageCache>().inner(),app.state::<github::ApiTokenState>().inner()))).await?.ok_or("Download cancelled")?.map_err(|_|"Historical release verification timed out.")??;
            let latest=tracked_authority::source(&config,id)?;
            require_reviewed_release(&latest,version,&url,&file_name,expected_sha256.as_deref(),Some(&proof))?;
        }else{
            // Verification may deliberately retry a failed checksum. It still
            // must refer to the current release and never substitute an endpoint.
            if row["assetUrl"].as_str()!=Some(url.as_str())||row["assetName"].as_str()!=Some(file_name.as_str())||
                !release_observation_allows_download(&row)||
                stored_release_checksum(&row)?!=expected_sha256||
                reviewed_version.as_deref().is_some_and(|version|row["version"].as_str()!=Some(version)){
                return Err("Download no longer matches the tracked release.".into());
            }
        }
        if let Some(from)=automatic_from.as_deref(){
            let digest=expected_sha256.as_deref().ok_or("Automatic transfer requires a published checksum.")?;
            let (config,cache,id,from,url,name,digest)=(config.clone(),directory.clone(),id.to_owned(),from.to_owned(),url.clone(),file_name.clone(),digest.to_owned());
            tauri::async_runtime::spawn_blocking(move||automatic_updates::authorize_transfer(&config,&cache,&id,&from,&url,&name,&digest)).await.map_err(|_|"Automatic transfer review failed.")??;
        }
        access
    }else{
        if private_access.is_some()||historical||automatic_from.is_some(){return Err("A tracked source is required for private or reviewed downloads.".into());}
        None
    };
    if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
    let private_scope=access.as_ref().map(private_provider::Scope::from_access).transpose()?;
    let credential=if let Some(scope)=&private_scope{scope.validate_asset(&parsed_url)?;Some(download_control::budgeted_transfer(&control,scope.credential(app.state::<github::ApiTokenState>().inner())).await?.ok_or("Download cancelled")??)}else{None};
    while control.paused.load(Ordering::SeqCst)&&!control.cancelled.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(200)).await;}
    if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
    if let Some(expected) = expected_sha256.as_deref() {
        let cached_path=directory.join(&safe_name);
        let (hash_path,hash_control)=(cached_path.clone(),control.clone());
        let observed=tauri::async_runtime::spawn_blocking(move||controlled_digest(&hash_path,None,&hash_control)).await.map_err(|_|"Cache verification worker failed.")?;
        if !transfer_ready(&control).await{return Err("Download cancelled".into());}
        if let Ok(review)=observed{if review.digest==expected{
            review.recheck(&cached_path)?;
            let asset=DownloadedAsset{path:cached_path.to_str().ok_or("Invalid cache path.")?.to_owned(),sha256:expected.to_owned(),verified:true};
            ensure_verified_cache_binding(&directory,&safe_name,source_id.as_deref(),expected)?;
            #[cfg(unix)]
            if has_appimage_extension(Path::new(&asset.path)) { ensure_executable(Path::new(&asset.path))?; }
            if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
            // History may be reviewed without replacing the current cached release.
            if !historical{
                if let Ok(config)=app.path().app_config_dir(){
                    if let Ok(_transaction)=SETTINGS_TRANSACTION.try_lock(){
                        let allowed=|name:&str|storage::automatic_cleanup_allowed(&config,name);
                        if let Some(previous_path)=previous_path.as_deref(){cleanup_previous_installer_path(&directory,previous_path,&safe_name,source_id.as_deref(),&allowed);}
                        if let Some(id)=source_id.as_deref(){cleanup_previous_installers_for_source(&directory,&safe_name,id,&allowed);}
                    }
                }
            }
            return Ok(asset);
        }}
    }

    let destination = directory.join(&safe_name);
    let temporary = partial_path(&directory,&safe_name);
    let (review_dir,review_partial)=(directory.clone(),temporary.clone());
    let file_limit=tauri::async_runtime::spawn_blocking(move||download_budget::file_limit(&review_dir,&review_partial)).await.map_err(|_|"Installer cache budget review failed.")??;

    for path in [&temporary,&destination,&meta_path_for(&directory,&safe_name),&partial_meta_path(&directory,&safe_name)] {
        match fs::symlink_metadata(path) {
            Ok(_) => check_regular_file(path)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound => (),
            Err(e) => return Err(e.to_string()),
        }
    }
    // A committed digest in partial metadata is publication intent, not
    // publisher verification. Recover only the exact current source/cache key.
    if missing(&temporary)&&source_id.is_some(){
        if let Some(meta)=read_download_meta(&partial_meta_path(&directory,&safe_name)){
            if meta.source_id==source_id&&meta.sha256.as_deref().is_some_and(|hash|hash.len()==64&&hash.bytes().all(|b|b.is_ascii_hexdigit())&&expected_sha256.as_deref().is_none_or(|expected|expected==hash)){
                let (hash_path,hash_control,received)=(destination.clone(),control.clone(),meta.received);
                let observed=tauri::async_runtime::spawn_blocking(move||controlled_digest(&hash_path,Some(received),&hash_control)).await.map_err(|_|"Cache recovery worker failed.")?;
                if !transfer_ready(&control).await{return Err("Download cancelled".into());}
                if let Ok(review)=observed{if meta.sha256.as_deref()==Some(review.digest.as_str()){
                    review.recheck(&destination)?;save_download_meta(&directory,&safe_name,&meta)?;remove_partial_meta(&directory,&safe_name);
                    #[cfg(unix)]if has_appimage_extension(&destination){ensure_executable(&destination)?;}
                    return Ok(DownloadedAsset{path:destination.to_str().ok_or("Invalid cache path.")?.to_owned(),sha256:review.digest,verified:expected_sha256.is_some()});
                }}
            }
        }
    }
    let mut received: u64 = 0;
    let mut etag: Option<String> = None;
    let mut last_modified: Option<String> = None;

    if let Some(meta) = load_partial_meta(&directory,&safe_name,source_id.as_deref()) {
        if meta.received > 0 && temporary.exists() {
            received = open_regular_file(&temporary)?.metadata().map_err(|e|e.to_string())?.len();
            // Extra bytes may be from an uncommitted checkpoint. A shorter
            // file cannot prove that the saved prefix survived intact.
            received=if received>=meta.received{meta.received}else{0};
        }
        etag = meta.etag.filter(|v|is_strong_etag(v));
        last_modified = meta.last_modified.filter(|v|httpdate::parse_http_date(v).is_ok());
    }
    download_budget::check_size(file_limit,received,None)?;
    if received > 0 && etag.is_none() && last_modified.is_none() { received = 0; }
    if received > 0 { drop(open_partial(&temporary,received,true)?); }

    let mut attempt = 0;

    loop {
        control.check_budget()?;
        if attempt >= max_retries { return Err("Download retry budget exhausted.".into()); }
        if control.cancelled.load(Ordering::SeqCst) {
            cleanup_partial(&directory, &safe_name);
            return Err("Download cancelled".into());
        }

        while control.paused.load(Ordering::SeqCst) {
            if control.cancelled.load(Ordering::SeqCst) {
                cleanup_partial(&directory, &safe_name);
                return Err("Download cancelled".into());
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }

        attempt += 1;

        let client = https_client()?;
        let mut request = client
            .get(parsed_url.clone())
            .header(reqwest::header::USER_AGENT, "Updainium");

        if received > 0 {
            request = request.header(reqwest::header::RANGE, format!("bytes={}-", received));
            if let Some(etag_val) = &etag {
                request = request.header(reqwest::header::IF_RANGE, etag_val);
            } else if let Some(lm) = &last_modified {
                request = request.header(reqwest::header::IF_RANGE, lm);
            }
        }

        let response_result=if let (Some(scope),Some(credential))=(&private_scope,&credential){
            // Authentication failures or ambiguous redirects are never retried anonymously.
            let range=(received>0).then(||format!("bytes={received}-"));
            let validator=if received>0{etag.clone().or_else(||last_modified.clone())}else{None};
            match download_control::budgeted_transfer(&control,private_provider::download(scope,credential,parsed_url.clone(),&file_name,range,validator)).await?{
                Some(Ok(response))=>Ok(response),
                Some(Err(private_provider::DownloadError::Transient(message)))=>Err(message),
                Some(Err(private_provider::DownloadError::Rejected(message)))=>return Err(message),
                None=>{cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
            }
        }else{match download_control::budgeted_transfer(&control,request.send()).await?{
            Some(result)=>result.map_err(|error|error.without_url().to_string()),
            None=>{cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
        }};
        let mut response = match response_result {
            Ok(resp) => resp,
            Err(error) => {
                if attempt >= max_retries {
                    return Err(format!(
                        "Download failed after {max_retries} attempts: {}", error
                    ));
                }
                let delay = backoff_delay(attempt);
                emit_download_progress(&app, &download_id, "downloading", received, None);
                if download_control::budgeted_transfer(&control,tokio::time::sleep(delay)).await?.is_none(){cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
                continue;
            }
        };

        let status = response.status();
        let total = response.content_length();

        let is_resumable = matches!(
            status,
            reqwest::StatusCode::PARTIAL_CONTENT | reqwest::StatusCode::OK
        );

        if !is_resumable {
            match status {
                reqwest::StatusCode::RANGE_NOT_SATISFIABLE => {
                    received = 0;
                    drop(restart_partial(&directory,&safe_name,source_id.as_deref(),None,None)?);
                    etag = None;
                    last_modified = None;
                    continue;
                }
                _ => {
                    if !status.is_server_error() || attempt >= max_retries {
                        return Err(format!(
                            "Download failed with status {status} after {max_retries} attempts"
                        ));
                    }
                    let delay = backoff_delay(attempt);
                    emit_download_progress(&app, &download_id, "downloading", received, total);
                    if download_control::budgeted_transfer(&control,tokio::time::sleep(delay)).await?.is_none(){cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
                    continue;
                }
            }
        }

        let response_etag = response
            .headers()
            .get(reqwest::header::ETAG)
            .and_then(|v| v.to_str().ok().filter(|s|is_strong_etag(s)).map(str::to_owned));
        let response_last_modified = response
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok().filter(|s|httpdate::parse_http_date(s).is_ok()).map(str::to_owned));

        let expected_total = if status == reqwest::StatusCode::PARTIAL_CONTENT {
            let range = response.headers().get(reqwest::header::CONTENT_RANGE).and_then(|v|v.to_str().ok()).unwrap_or("");
            let Some((end,full_size)) = parse_resume_range(range,received,total) else {
                cleanup_partial(&directory,&safe_name);
                return Err("Server returned an invalid resume range.".into());
            };
            let validator_changed = if let Some(old)=etag.as_deref() { response_etag.as_deref()!=Some(old) } else { response_last_modified.as_deref()!=last_modified.as_deref() };
            if validator_changed || end.checked_add(1)!=Some(full_size) {
                received=0; etag=None; last_modified=None;
                cleanup_partial(&directory,&safe_name);
                continue;
            }
            Some(full_size)
        } else {total};
        download_budget::check_size(file_limit,if status==reqwest::StatusCode::PARTIAL_CONTENT{received}else{0},expected_total)?;
        let mut file: fs::File = if status == reqwest::StatusCode::PARTIAL_CONTENT {
            open_partial(&temporary,received,false)?
        } else {
            received = 0;
            restart_partial(&directory,&safe_name,source_id.as_deref(),response_etag.clone(),response_last_modified.clone())?
        };

        let start_received = received;

        let mut chunk_received: u64 = 0;
        let mut last_emit = std::time::Instant::now();
        let mut last_checkpoint=last_emit;
        let mut checkpoint_received=start_received;
        emit_download_progress(&app, &download_id, "downloading", start_received, expected_total);

        let mut download_cancelled = false;
        let mut interrupted = false;
        loop {
            if !transfer_ready(&control).await{download_cancelled=true;break;}
            let chunk = match download_control::budgeted_transfer(&control,response.chunk()).await? {
                Some(Ok(Some(chunk)))=>chunk,Some(Ok(None))=>break,Some(Err(_))=>{interrupted=true;break;},
                None=>{download_cancelled=true;break;}
            };
            if control.cancelled.load(Ordering::SeqCst) {
                download_cancelled = true;
                break;
            }
            while control.paused.load(Ordering::SeqCst) {
                if control.cancelled.load(Ordering::SeqCst) {
                    download_cancelled = true;
                    break;
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            if control.cancelled.load(Ordering::SeqCst) {
                download_cancelled = true;
                break;
            }
            chunk_received=chunk_received.checked_add(chunk.len() as u64).ok_or("Download size overflow.")?;
            if start_received.checked_add(chunk_received).is_none_or(|bytes|expected_total.is_some_and(|total|bytes>total)){drop(file);cleanup_partial(&directory,&safe_name);return Err("Server exceeded its declared download size.".into());}
            let current=start_received+chunk_received;
            download_budget::check_size(file_limit,current,expected_total)?;
            control.check_budget()?;
            let checkpoint=(response_etag.is_some()||response_last_modified.is_some())&&
                (current-checkpoint_received>=8*1024*1024||last_checkpoint.elapsed()>=Duration::from_secs(5));
            let (write_dir,write_name)=(directory.clone(),safe_name.clone());
            let checkpoint_meta=checkpoint.then(||DownloadMeta{etag:response_etag.clone(),last_modified:response_last_modified.clone(),received:current,source_id:source_id.clone(),sha256:None});
            file=tauri::async_runtime::spawn_blocking(move||->Result<fs::File,String>{
                download_budget::check_space(&write_dir,chunk.len() as u64)?;
                file.write_all(&chunk).map_err(|error|error.to_string())?;
                if let Some(meta)=checkpoint_meta{file.sync_data().map_err(|e|e.to_string())?;save_partial_meta(&write_dir,&write_name,&meta)?;}
                Ok(file)
            }).await.map_err(|_|"Download write worker failed.")??;
            if checkpoint{checkpoint_received=current;last_checkpoint=std::time::Instant::now();}
            if last_emit.elapsed() >= Duration::from_millis(100) {
                emit_download_progress(
                    &app,
                    &download_id,
                    "downloading",
                    start_received + chunk_received,
                    expected_total,
                );
                last_emit = std::time::Instant::now();
            }
        }

        tauri::async_runtime::spawn_blocking(move||file.sync_all().map_err(|error|error.to_string())).await.map_err(|_|"Download flush worker failed.")??;

        if download_cancelled || control.cancelled.load(Ordering::SeqCst) {
            cleanup_partial(&directory, &safe_name);
            return Err("Download cancelled".into());
        }

        let final_received = start_received + chunk_received;
        if interrupted || expected_total.is_some_and(|size|size!=final_received) {
            received = final_received;
            etag = response_etag;
            last_modified = response_last_modified;
            if etag.is_none() && last_modified.is_none() { received = 0; }
            save_partial_meta(&directory,&safe_name,&DownloadMeta{etag:etag.clone(),last_modified:last_modified.clone(),received,source_id:source_id.clone(),sha256:None})?;
            if attempt >= max_retries { return Err("Download interrupted after retry budget.".into()); }
            if download_control::budgeted_transfer(&control,tokio::time::sleep(backoff_delay(attempt))).await?.is_none(){cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
            continue;
        }
        while control.paused.load(Ordering::SeqCst) && !control.cancelled.load(Ordering::SeqCst) { tokio::time::sleep(Duration::from_millis(200)).await; }
        if control.cancelled.load(Ordering::SeqCst) { cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into()); }
        emit_download_progress(&app,&download_id,"verifying",final_received,expected_total);
        let (hash_path,hash_control)=(temporary.clone(),control.clone());
        let hashed=tauri::async_runtime::spawn_blocking(move||controlled_digest(&hash_path,Some(final_received),&hash_control)).await.map_err(|_|"Download verification worker failed.")?;
        if !transfer_ready(&control).await{cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
        control.check_budget()?;
        let review=hashed?;
        let sha256=review.digest.clone();

        let meta = DownloadMeta {
            etag: response_etag.clone(),
            last_modified: response_last_modified.clone(),
            received: final_received,
            source_id: source_id.clone(),
            sha256:Some(sha256.clone()),
        };
        if let Some(expected_sha256) = expected_sha256.as_deref() {
            if sha256 != expected_sha256 {
                cleanup_partial(&directory, &safe_name);
                return Err(format!(
                    "The downloaded file failed SHA-256 verification. Expected {expected_sha256}, got {sha256}."
                ));
            }
        }

        if !transfer_ready(&control).await { cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into()); }
        review.recheck(&temporary)?;
        cache_permissions::validate_directory(&directory)?;
        save_partial_meta(&directory,&safe_name,&meta)?;
        control.check_budget()?;
        if control.cancelled.load(Ordering::SeqCst){cleanup_partial(&directory,&safe_name);return Err("Download cancelled".into());}
        // From this point publication is a committed operation; finish the
        // sidecar and report its actual result even if the caller disconnects.
        external_store::replace_file(&temporary,&destination).map_err(|error|error.to_string())?;
        #[cfg(unix)]fs::File::open(&directory).and_then(|f|f.sync_all()).map_err(|error|error.to_string())?;
        save_download_meta(&directory, &safe_name, &meta)?;
        remove_partial_meta(&directory,&safe_name);

        #[cfg(unix)]
        if has_appimage_extension(&destination) {
            ensure_executable(&destination)?;
        }

        if !historical{
            if let Ok(config)=app.path().app_config_dir(){
                if let Ok(_transaction)=SETTINGS_TRANSACTION.try_lock(){
                    let allowed=|name:&str|storage::automatic_cleanup_allowed(&config,name);
                    if let Some(previous_path)=previous_path.as_deref(){cleanup_previous_installer_path(&directory,previous_path,&safe_name,source_id.as_deref(),&allowed);}
                    if let Some(id)=source_id.as_deref(){cleanup_previous_installers_for_source(&directory,&safe_name,id,&allowed);}
                }
            }
        }

        let path = destination
            .to_str()
            .map(str::to_owned)
            .ok_or_else(|| "The local installer path is not valid.".to_owned())?;
        return Ok(DownloadedAsset {
            path,
            sha256,
            verified: expected_sha256.is_some(),
        });
    }
}

fn partial_path(directory: &Path, safe_name: &str) -> std::path::PathBuf {
    directory.join(format!("{safe_name}.download"))
}

fn cleanup_partial(directory: &std::path::Path, safe_name: &str) {
    let path=partial_path(directory,safe_name);
    if check_regular_file(&path).is_ok(){let _=fs::remove_file(path);}
    if missing(&partial_path(directory,safe_name)){remove_partial_meta(directory,safe_name);}
    // The completed asset may predate a cancelled retry of the same key.
    // Never strip its source-bound evidence on cancellation.
    if matches!(fs::symlink_metadata(directory.join(safe_name)),Err(e) if e.kind()==std::io::ErrorKind::NotFound)&&
       matches!(fs::symlink_metadata(partial_path(directory,safe_name)),Err(e) if e.kind()==std::io::ErrorKind::NotFound){
        let meta=meta_path_for(directory,safe_name);
        if check_regular_file(&meta).is_ok(){let _=fs::remove_file(meta);}
    }
}

fn is_installer_sidecar(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some("meta") | Some("download") | Some("tmp")
    )
}

fn is_cached_installer(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if name.starts_with('.') {
        return false;
    }
    !is_installer_sidecar(path)
}

fn file_size(path: &Path) -> u64 {
    fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

struct RemovedInstaller {
    installer: bool,
    bytes: u64,
}

fn remove_cached_installer(directory: &Path, file_name: &str,source_id:&str,allowed:&impl Fn(&str)->bool) -> RemovedInstaller {
    if !storage::owned_cache_name(file_name){return RemovedInstaller{installer:false,bytes:0};}
    let installer_path = directory.join(file_name);
    if check_regular_file(&installer_path).is_err(){return RemovedInstaller{installer:false,bytes:0};}
    let installer_size = file_size(&installer_path);
    let Some(review)=storage::completed_sidecar_revision_for_source(directory,file_name,installer_size,Some(source_id))else{return RemovedInstaller{installer:false,bytes:0};};
    if !allowed(file_name)||storage::completed_sidecar_revision_for_source(directory,file_name,installer_size,Some(source_id)).as_deref()!=Some(review.as_str())||fs::remove_file(&installer_path).is_err(){return RemovedInstaller{installer:false,bytes:0};}
    let mut bytes=installer_size;
    let sidecar=meta_path_for(directory,file_name);
    if storage::completed_sidecar_revision_for_source(directory,file_name,installer_size,Some(source_id)).as_deref()==Some(review.as_str()){
        let size=file_size(&sidecar);
        if check_regular_file(&sidecar).is_ok()&&fs::remove_file(sidecar).is_ok(){bytes=bytes.saturating_add(size);}
    }
    RemovedInstaller { installer:true, bytes }
}

fn cleanup_previous_installer_path(
    directory: &Path,
    previous_path: &str,
    current_name: &str,
    source_id:Option<&str>,
    allowed:&impl Fn(&str)->bool,
) -> u64 {
    let Some(source_id)=source_id.filter(|id|crate::external::valid_id(id))else{return 0;};
    let previous = Path::new(previous_path);
    let Some(file_name) = previous.file_name().and_then(|name| name.to_str()) else {
        return 0;
    };
    if file_name == current_name||!storage::owned_cache_name(file_name) {
        return 0;
    }
    let Some(parent) = previous.parent() else {
        return 0;
    };
    let parent_is_cache = match (fs::canonicalize(parent), fs::canonicalize(directory)) {
        (Ok(parent), Ok(directory)) => parent == directory,
        _ => false,
    };
    if !parent_is_cache||load_download_meta(directory,file_name).and_then(|m|m.source_id).as_deref()!=Some(source_id) {
        return 0;
    }
    remove_cached_installer(directory, file_name,source_id,allowed).bytes
}

fn cleanup_previous_installers_for_source(
    directory: &Path,
    current_name: &str,
    source_id: &str,
    allowed:&impl Fn(&str)->bool,
) -> u64 {
    if source_id.is_empty() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(directory) else {
        return 0;
    };
    let mut freed_bytes=0u64;let mut reviewed=0usize;
    let deadline=std::time::Instant::now()+Duration::from_secs(5);
    for entry in entries.take(100_000).flatten() {
        if reviewed>=256||std::time::Instant::now()>=deadline{break;}
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(file_name) = name.strip_suffix(".meta") else {
            continue;
        };
        if file_name == current_name||!storage::owned_cache_name(file_name) {
            continue;
        }
        let Some(meta) = load_download_meta(directory,file_name) else {
            continue;
        };
        if meta.source_id.as_deref() != Some(source_id) {
            continue;
        }
        reviewed+=1;
        freed_bytes=freed_bytes.saturating_add(remove_cached_installer(directory,file_name,source_id,allowed).bytes);
    }
    freed_bytes
}

#[tauri::command]
async fn get_installer_cache_info(app:tauri::AppHandle)->Result<InstallerCacheInfo,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<DownloadsState>();let _guard=state.transfer.try_lock().map_err(|_|"Cache is busy.")?;
        let directory=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let mut installers=Vec::new();let mut total_size=0u64;
        if directory.is_dir(){
            for (index,entry) in fs::read_dir(&directory).map_err(|e|e.to_string())?.enumerate(){
                if index>=100_000{return Err("Cache inventory exceeds limit.".into());}
                let entry=entry.map_err(|e|e.to_string())?;let path=entry.path();
                let Some(name)=entry.file_name().to_str().map(str::to_owned)else{continue;};
                if !storage::owned_cache_name(&name)||check_regular_file(&path).is_err(){continue;}
                let size=fs::symlink_metadata(&path).map_err(|e|e.to_string())?.len();
                total_size=total_size.saturating_add(size);
                installers.push(CachedInstaller{file_name:name,path:path.to_string_lossy().into_owned(),size,source_id:None});
            }
        }
        installers.sort_by(|a,b|b.size.cmp(&a.size).then(a.file_name.cmp(&b.file_name)));
        Ok(InstallerCacheInfo{directory:directory.to_string_lossy().into_owned(),installers,total_size})
    }).await.map_err(|_|"Cache inventory worker failed.".to_owned())?
}

#[tauri::command]
async fn hash_file(path:String)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let deadline=std::time::Instant::now()+Duration::from_secs(120);
        reviewed_digest(Path::new(&path),None,Some(16*1024*1024*1024),||{
            if std::time::Instant::now()>=deadline{return Err("File verification timed out.".into());}
            Ok(())
        }).map(|review|review.digest)
    }).await.map_err(|_|"File verification worker failed.".to_owned())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_cancellation_preserves_completed_asset_binding(){
        let dir=std::env::temp_dir().join(format!("updainium-cache-cancel-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let name=verified_cache_name("https://example.com/app.zip","app.zip",&"a".repeat(64),Some("app")).unwrap();
        fs::write(dir.join(&name),b"finished").unwrap();
        fs::write(partial_path(&dir,&name),b"partial").unwrap();
        save_download_meta(&dir,&name,&DownloadMeta{etag:None,last_modified:None,received:8,source_id:Some("app".into()),sha256:Some("a".repeat(64))}).unwrap();
        save_partial_meta(&dir,&name,&DownloadMeta{etag:Some("\"etag\"".into()),last_modified:None,received:7,source_id:Some("app".into()),sha256:None}).unwrap();
        assert_eq!(load_partial_meta(&dir,&name,Some("app")).unwrap().received,7);
        assert!(load_partial_meta(&dir,&name,Some("different")).is_none());
        assert_eq!(load_download_meta(&dir,&name).unwrap().received,8);
        cleanup_partial(&dir,&name);
        assert!(dir.join(&name).is_file());assert!(load_download_meta(&dir,&name).is_some());
        assert!(!partial_path(&dir,&name).exists());assert!(!partial_meta_path(&dir,&name).exists());
        fs::remove_file(dir.join(&name)).unwrap();cleanup_partial(&dir,&name);
        assert!(load_download_meta(&dir,&name).is_none());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn legacy_partial_metadata_is_used_only_when_unambiguous(){
        let dir=temporary_cache_directory("legacy-partial");
        let name=verified_cache_name("https://example.com/app.zip","app.zip","unverified",Some("app")).unwrap();
        let meta=DownloadMeta{etag:Some("\"v1\"".into()),last_modified:None,received:4,source_id:Some("app".into()),sha256:None};
        fs::write(partial_path(&dir,&name),b"data").unwrap();
        save_download_meta(&dir,&name,&meta).unwrap();
        assert_eq!(load_partial_meta(&dir,&name,Some("app")).unwrap().received,4);
        fs::write(dir.join(&name),b"old").unwrap();
        assert!(load_partial_meta(&dir,&name,Some("app")).is_none());
        save_partial_meta(&dir,&name,&meta).unwrap();
        assert_eq!(load_partial_meta(&dir,&name,Some("app")).unwrap().received,4);
        fs::remove_file(dir.join(&name)).unwrap();
        fs::write(partial_meta_path(&dir,&name),b"invalid").unwrap();
        assert!(load_partial_meta(&dir,&name,Some("app")).is_none());
        // Old legacy metadata may still exist: an explicit restart journal
        // invalidates it before any bytes are overwritten.
        drop(restart_partial(&dir,&name,Some("app"),Some("\"v2\"".into()),None).unwrap());
        let next=load_partial_meta(&dir,&name,Some("app")).unwrap();
        assert_eq!(next.received,0);assert_eq!(next.etag.as_deref(),Some("\"v2\""));
        assert_eq!(fs::metadata(partial_path(&dir,&name)).unwrap().len(),0);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn prefetch_cache_review_has_a_fixed_deadline_and_asset_budget(){
        let dir=std::env::temp_dir().join(format!("updainium-prefetch-review-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let name=verified_cache_name("https://example.com/app.zip","app.zip",&"a".repeat(64),Some("app")).unwrap();
        let deadline=std::time::Instant::now()+Duration::from_secs(10);
        assert!(review_prefetch_cache(&dir,&name,&"a".repeat(64),std::time::Instant::now()).is_err());
        assert_eq!(review_prefetch_cache(&dir,&name,&"a".repeat(64),deadline).unwrap().1,PREFETCH_ASSET_LIMIT);
        fs::write(dir.join(&name),b"payload").unwrap();
        let digest=file_digest(&dir.join(&name)).unwrap();
        assert!(review_prefetch_cache(&dir,&name,&digest,deadline).unwrap().0.is_some());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn background_prefetch_requires_current_asset_scope_and_device_consent(){
        let now=version_semantics::timestamp_ms("2026-12-10T00:01:00Z").unwrap();
        let digest="a".repeat(64);
        let url="https://github.com/a/b/releases/download/v1/app.zip";
        let row=serde_json::json!({"id":"app","url":"https://github.com/a/b","version":"v1","assetName":"app.zip","assetUrl":url,"sha256":digest,"releaseCheckSucceeded":true,"checkedAt":"2026-12-10T00:00:00Z"});
        let root=serde_json::json!({"version":1,"sources":[row],"plugins":{"updateChecks":{"prefetch":true}}});
        let allowed=|value:&serde_json::Value|authorize_prefetch(value,"app",url,"app.zip",&digest,None,now).is_ok();
        assert!(allowed(&root));
        for (key,value) in [("trackingOnly",serde_json::json!(true)),("updateAuthority",serde_json::json!("vendor")),("packageIdentity",serde_json::json!({"manager":"winget"})),("checkedAt",serde_json::json!("2026-12-09T23:00:00Z")),("ignoreIndefinitely",serde_json::json!(true)),("ignoredUntil",serde_json::json!("invalid")),("pinnedVersion",serde_json::json!("v0")),("assetName",serde_json::json!("different.zip")),("privateProvider",serde_json::json!("github"))]{
            let mut denied=root.clone();denied["sources"][0][key]=value;assert!(!allowed(&denied),"{key}");
        }
        let mut denied=root.clone();denied["plugins"]["updateChecks"]["apps"]=serde_json::json!({"app":{"prefetch":false}});assert!(!allowed(&denied));
        let mut local=root.clone();local["plugins"]["updateChecks"]=serde_json::json!({"prefetch":false,"apps":{"app":{"prefetch":true}}});assert!(allowed(&local));
        for malformed in [serde_json::json!([]),serde_json::json!("invalid"),serde_json::json!({"app":false}),serde_json::json!({"app":[]}),serde_json::json!({"app":{"prefetch":"true"}})]{
            let mut denied=root.clone();denied["plugins"]["updateChecks"]["apps"]=malformed;assert!(!allowed(&denied));
        }
        for (key,value) in [("hashVerified",serde_json::json!(false)),("verificationStatus",serde_json::json!("failed"))]{
            let mut denied=root.clone();denied["sources"][0][key]=value;assert!(!allowed(&denied),"{key}");
        }
        assert!(authorize_prefetch(&root,"app","https://example.com/other.zip","app.zip",&digest,None,now).is_err());
        let access=private_provider::PrivateAccess{provider:private_provider::Provider::Github,repository_url:"https://github.com/a/b".into()};
        assert!(authorize_prefetch(&root,"app",url,"app.zip",&digest,Some(&access),now).is_err());
        let mut private=root.clone();private["sources"][0]["privateProvider"]=serde_json::json!("github");
        let private_url="https://api.github.com/repos/a/b/releases/assets/123";
        private["sources"][0]["assetUrl"]=serde_json::json!(private_url);
        assert!(authorize_prefetch(&private,"app",private_url,"app.zip",&digest,Some(&access),now).is_ok());
        let other=private_provider::PrivateAccess{provider:private_provider::Provider::Github,repository_url:"https://github.com/a/other".into()};
        assert!(authorize_prefetch(&private,"app",private_url,"app.zip",&digest,Some(&other),now).is_err());
    }

    #[test]
    fn calculates_sha256() {
        let mut hasher = Sha256::new();
        hasher.update(b"abc");
        assert_eq!(
            format!("{:x}", hasher.finalize()),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn rejects_non_https_urls() {
        assert!(parse_https_url("http://codeberg.org/api", "rejected").is_err());
        assert!(parse_https_url("not a url", "rejected").is_err());
        assert!(parse_https_url("https://codeberg.org/api", "rejected").is_ok());
    }

    #[test]
    fn normalizes_app_names_for_matching() {
        assert_eq!(normalized_app_name("Signal-Desktop"), "signaldesktop");
        assert_eq!(normalized_app_name("  VS Code  "), "vscode");
    }

    #[test]
    fn sanitizes_download_file_names() {
        assert_eq!(
            sanitize_download_file_name("app 1.2.3.msi").unwrap(),
            "app_1.2.3.msi"
        );
        assert_eq!(
            sanitize_download_file_name("a/b/c.AppImage").unwrap(),
            "a_b_c.AppImage"
        );
        assert!(sanitize_download_file_name("").is_err());
        assert!(sanitize_download_file_name(".hidden").is_err());
    }

    #[test]
    fn normalizes_expected_sha256() {
        assert_eq!(
            normalize_expected_sha256(Some("ABC".repeat(21) + "A"))
                .unwrap()
                .unwrap()
                .len(),
            64
        );
        assert!(
            normalize_expected_sha256(Some(format!("sha256:{}", "ABC".repeat(21) + "A"))).is_ok()
        );
        assert!(normalize_expected_sha256(Some("too-short".to_owned())).is_err());
        assert_eq!(normalize_expected_sha256(None).unwrap(), None);
    }

    #[test]
    fn github_api_token_is_only_sent_to_api_github_com() {
        let github_url =
            reqwest::Url::parse("https://api.github.com/repos/octocat/hello-world/releases/latest")
                .unwrap();
        assert_eq!(token_for_host(&github_url, Some("token")), Some("token"));
        let gitlab_url =
            reqwest::Url::parse("https://gitlab.com/api/v4/projects/a%2Fb/releases").unwrap();
        assert_eq!(token_for_host(&gitlab_url, Some("token")), None);
        let gitea_url =
            reqwest::Url::parse("https://codeberg.org/api/v1/repos/a/b/releases/latest").unwrap();
        assert_eq!(token_for_host(&gitea_url, Some("token")), None);
        assert_eq!(token_for_host(&github_url, None), None);
    }

    #[test]
    fn prefetch_cleanup_owns_only_its_created_partial(){
        let dir=temporary_cache_directory("prefetch-drop");
        let path=dir.join("partial");
        fs::write(&path,b"existing").unwrap();
        drop(PrefetchTemporary{path:path.clone(),owned:false});
        assert_eq!(fs::read(&path).unwrap(),b"existing");
        drop(PrefetchTemporary{path:path.clone(),owned:true});
        assert!(!path.exists());
        fs::remove_dir_all(dir).unwrap();
    }
    fn temporary_cache_directory(label: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("updainium-{label}-{}-{unique}", std::process::id()));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn write_download_meta(directory: &Path, file_name: &str, source_id: &str) {
        let meta = DownloadMeta {
            etag: None,
            last_modified: None,
            received: file_size(&directory.join(file_name)),
            source_id: Some(source_id.to_owned()),
            sha256:None,
        };
        fs::write(
            meta_path_for(directory, file_name),
            serde_json::to_string(&meta).unwrap(),
        )
        .unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn detects_executable_installers_only() {
        use std::os::unix::fs::PermissionsExt;

        let directory = temporary_cache_directory("executable");
        let executable = directory.join("app.AppImage");
        let document = directory.join("app.deb");
        fs::write(&executable, b"appimage").unwrap();
        fs::write(&document, b"deb").unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
        fs::set_permissions(&document, fs::Permissions::from_mode(0o644)).unwrap();

        assert!(is_executable(&executable));
        assert!(!is_executable(&document));
        assert!(!is_executable(&directory));
        assert!(!is_executable(&directory.join("missing.AppImage")));

        let legacy = directory.join("legacy.AppImage");
        fs::write(&legacy, b"old").unwrap();
        fs::set_permissions(&legacy, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(!is_executable(&legacy));
        ensure_executable(&legacy).unwrap();
        assert!(is_executable(&legacy));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn recognizes_the_appimage_extension_case_insensitively() {
        assert!(has_appimage_extension(Path::new("app.AppImage")));
        assert!(has_appimage_extension(Path::new("app.appimage")));
        assert!(!has_appimage_extension(Path::new("app.deb")));
        assert!(!has_appimage_extension(Path::new("appimage")));
    }

    #[test]
    fn verified_open_rejects_modified_and_outside_files() {
        let directory = temporary_cache_directory("verified-open");
        let path = directory.join("asset.exe");
        fs::write(&path,b"original").unwrap();
        let digest = file_digest(&path).unwrap();
        assert!(verify_cached_installer(&directory,&path,&digest).is_ok());
        fs::write(&path,b"changed").unwrap();
        assert!(verify_cached_installer(&directory,&path,&digest).is_err());
        let sub = directory.join("sub");
        fs::create_dir(&sub).unwrap();
        let nested = sub.join("asset.exe");
        fs::write(&nested,b"original").unwrap();
        assert!(verify_cached_installer(&directory,&nested,&digest).is_err());
        let partial = directory.join("asset.download");
        fs::write(&partial,b"original").unwrap();
        assert!(verify_cached_installer(&directory,&partial,&digest).is_err());
        fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn cache_metadata_is_bounded_and_verified_binding_can_be_restored(){
        let dir=std::env::temp_dir().join(format!("updainium-cache-meta-{}-{}",std::process::id(),external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        struct Cleanup(std::path::PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(dir.clone());
        let name=verified_cache_name("https://example.com/a","a.exe","unverified",Some("app")).unwrap();
        fs::write(dir.join(&name),b"fixture").unwrap();
        ensure_verified_cache_binding(&dir,&name,Some("app"),&"a".repeat(64)).unwrap();
        assert_eq!(load_download_meta(&dir,&name).unwrap().source_id.as_deref(),Some("app"));
        fs::write(meta_path_for(&dir,&name),vec![b'x';65537]).unwrap();
        assert!(load_download_meta(&dir,&name).is_none());
        ensure_verified_cache_binding(&dir,&name,Some("app"),&"a".repeat(64)).unwrap();
        assert_eq!(load_download_meta(&dir,&name).unwrap().received,7);
    }

    #[test]
    fn installer_identity_and_partial_names_do_not_collide() {
        assert_ne!(verified_cache_name("https://example.com/a","a.zip","unverified",Some("id")).unwrap(),verified_cache_name("https://example.com/a","a.exe","unverified",Some("id")).unwrap());
        assert_ne!(partial_path(Path::new("cache"),"a.exe"),partial_path(Path::new("cache"),"a.zip"));
        assert!(!is_strong_etag("W/\"weak\""));
        assert!(is_strong_etag("\"strong\""));
        assert!(verified_cache_name("https://example.com/a","a.meta","unverified",None).is_err());
    }

    #[test]
    fn identifies_installer_files_and_sidecars() {
        let directory = temporary_cache_directory("cache-filter");
        fs::write(directory.join("app.msi"), b"installer").unwrap();
        fs::write(directory.join("app.msi.meta"), b"{}").unwrap();
        fs::write(directory.join("app.download"), b"partial").unwrap();

        assert!(is_cached_installer(&directory.join("app.msi")));
        assert!(!is_cached_installer(&directory.join("app.msi.meta")));
        assert!(!is_cached_installer(&directory.join("app.download")));

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn reads_download_metadata_written_before_source_tracking() {
        let meta: DownloadMeta =
            serde_json::from_str(r#"{"etag":"abc","lastModified":null,"received":42}"#).unwrap();
        assert_eq!(meta.received, 42);
        assert_eq!(meta.source_id, None);
    }

    #[test]
    fn malformed_catalog_integrity_cannot_be_downgraded_to_unsigned_or_success(){
        use serde_json::json;
        let url="https://example.com/app.zip";
        let row=json!({"id":"app","version":"2","assetUrl":url,"assetName":"app.zip"});
        assert!(require_reviewed_release(&row,"2",url,"app.zip",None,None).is_ok());
        for malformed in [json!(false),json!(42),json!([]),json!({}),json!(""),json!("bad")]{
            let mut denied=row.clone();denied["sha256"]=malformed;
            assert!(stored_release_checksum(&denied).is_err());
            assert!(require_reviewed_release(&denied,"2",url,"app.zip",None,None).is_err());
        }
        for malformed in [json!(false),json!("true"),json!(1),json!({})]{
            let mut denied=row.clone();denied["releaseCheckSucceeded"]=malformed;
            assert!(!release_observation_allows_download(&denied));
            assert!(require_reviewed_release(&denied,"2",url,"app.zip",None,None).is_err());
        }
        for patch in [json!({"hashVerified":false}),json!({"hashVerified":"true"}),json!({"verificationStatus":"failed"}),json!({"verificationStatus":"unexpected"}),json!({"verificationStatus":true})]{
            let mut denied=row.clone();denied.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
            assert!(!release_integrity_allows_mutation(&denied));
            assert!(require_reviewed_release(&denied,"2",url,"app.zip",None,None).is_err());
        }
        let digest="a".repeat(64);
        let mut verified=row.clone();verified["sha256"]=json!(format!("sha256:{digest}"));
        verified["releaseCheckSucceeded"]=json!(true);verified["hashVerified"]=json!(true);verified["verificationStatus"]=json!("verified");
        assert!(require_reviewed_release(&verified,"2",url,"app.zip",Some(&digest),None).is_ok());
        // Retrying a failed verification is distinct from authorization to mutate.
        verified["hashVerified"]=json!(false);verified["verificationStatus"]=json!("failed");
        assert!(release_observation_allows_download(&verified));
        assert_eq!(stored_release_checksum(&verified).unwrap().as_deref(),Some(digest.as_str()));
        assert!(!release_integrity_allows_mutation(&verified));
    }
    #[test]
    fn current_and_historical_assets_require_current_version_policy_and_exact_cache_binding(){
        let digest="a".repeat(64);
        let row=serde_json::json!({"id":"source-1","url":"https://github.com/a/b","version":"2","assetUrl":"https://example.com/app.zip","assetName":"app.zip","sha256":digest,"releaseCheckSucceeded":true});
        let proof=release_native::prove_historical_payload(&row,&serde_json::json!({"tag_name":"1","assets":[{"name":"old.zip","browser_download_url":"https://example.com/old.zip"}]}),"1","https://example.com/old.zip","old.zip",None).unwrap();
        assert!(require_reviewed_release(&row,"2","https://example.com/app.zip","app.zip",Some(&digest),None).is_ok());
        assert!(require_reviewed_release(&row,"1","https://example.com/old.zip","old.zip",None,None).is_err());
        assert!(require_reviewed_release(&row,"1","https://example.com/old.zip","old.zip",None,Some(&proof)).is_ok());
        assert!(require_reviewed_release(&row,"2","https://example.com/other.zip","app.zip",Some(&digest),None).is_err());
        assert!(require_reviewed_release(&row,"2","https://example.com/app.zip","app.zip",None,None).is_err());
        assert!(require_reviewed_release(&row,"1","https://evil.example/old.zip","old.zip",None,Some(&proof)).is_err());
        for patch in [serde_json::json!({"pinnedVersion":"3"}),serde_json::json!({"skippedVersions":["1"]}),serde_json::json!({"skippedVersion":"v1.0"})]{
            let mut denied=row.clone();denied.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
            assert!(require_reviewed_release(&denied,"1","https://example.com/old.zip","old.zip",None,Some(&proof)).is_err());
        }
        let directory=temporary_cache_directory("binding");
        let name=verified_cache_name("https://example.com/app.zip","app.zip",&digest,Some("source-1")).unwrap();
        assert!(require_cached_asset_binding(&directory,&name,"source-1","https://example.com/app.zip","app.zip",Some(&digest),&digest).is_err());
        fs::write(directory.join(&name),b"fixture").unwrap();
        write_download_meta(&directory,&name,"source-1");
        assert!(require_cached_asset_binding(&directory,&name,"source-1","https://example.com/app.zip","app.zip",Some(&digest),&digest).is_ok());
        assert!(require_cached_asset_binding(&directory,&name,"source-2","https://example.com/app.zip","app.zip",Some(&digest),&digest).is_err());
        assert!(require_cached_asset_binding(&directory,&name,"source-1","https://example.com/app.zip","app.zip",Some(&digest),&"b".repeat(64)).is_err());
        save_download_meta(&directory,&name,&DownloadMeta{etag:None,last_modified:None,received:7,source_id:Some("source-1".into()),sha256:Some("b".repeat(64))}).unwrap();
        assert!(require_cached_asset_binding(&directory,&name,"source-1","https://example.com/app.zip","app.zip",Some(&digest),&digest).is_err());
        fs::remove_dir_all(directory).unwrap();
    }
    #[test]
    fn removes_the_previous_installer_of_the_same_source() {
        let directory = temporary_cache_directory("cache-source");
        let old=verified_cache_name("https://example.com/1","app.msi","unverified",Some("source-1")).unwrap();
        let current=verified_cache_name("https://example.com/2","app.msi","unverified",Some("source-1")).unwrap();
        let other=verified_cache_name("https://example.com/3","app.msi","unverified",Some("source-2")).unwrap();
        fs::write(directory.join(&old), b"old").unwrap();
        write_download_meta(&directory, &old, "source-1");
        fs::write(directory.join(&current), b"new").unwrap();
        write_download_meta(&directory, &current, "source-1");
        fs::write(directory.join(&other), b"other").unwrap();
        write_download_meta(&directory, &other, "source-2");

        assert_eq!(cleanup_previous_installer_path(&directory,directory.join(&other).to_str().unwrap(),&current,Some("source-1"),&|_|true),0);
        fs::write(directory.join("unrelated.txt"),b"keep").unwrap();
        write_download_meta(&directory,"unrelated.txt","source-1");
        let resumable=verified_cache_name("https://example.com/4","app.msi","unverified",Some("source-1")).unwrap();
        fs::write(directory.join(&resumable),b"old").unwrap();
        write_download_meta(&directory,&resumable,"source-1");
        fs::write(partial_path(&directory,&resumable),b"partial").unwrap();
        assert_eq!(cleanup_previous_installers_for_source(&directory,&current,"source-1",&|_|false),0);
        assert!(directory.join(&old).exists());
        let freed = cleanup_previous_installers_for_source(&directory, &current, "source-1",&|_|true);
        assert!(directory.join(&resumable).exists());
        assert!(partial_path(&directory,&resumable).exists());
        assert!(meta_path_for(&directory,&resumable).exists());

        assert!(freed >= 3);
        assert!(!directory.join(&old).exists());
        assert!(!directory.join(format!("{old}.meta")).exists());
        assert!(directory.join(&current).exists());
        assert!(directory.join(&other).exists());
        assert!(directory.join("unrelated.txt").exists());

        let _ = fs::remove_dir_all(&directory);
    }

    #[test]
    fn only_removes_previous_installers_inside_the_cache() {
        let directory = temporary_cache_directory("cache-outside");
        let outside = directory.parent().unwrap().join(format!(
            "{}.msi",
            directory.file_name().unwrap().to_string_lossy()
        ));
        fs::write(&outside, b"keep").unwrap();

        let freed =
            cleanup_previous_installer_path(&directory, outside.to_str().unwrap(), "app.msi",Some("source-1"),&|_|true);

        assert_eq!(freed, 0);
        assert!(outside.exists());

        let _ = fs::remove_file(&outside);
        let _ = fs::remove_dir_all(&directory);
    }
}
