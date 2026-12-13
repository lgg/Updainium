use std::{path::{Path,PathBuf}, process::{Command,Stdio,ExitCode}};
use updainium_lib::{external::{self,Cli}, external_store, package_managers, headless_check, automation_runner};

const HELP: &str = "Updainium CLI\n  list|updates|status [--json]\n  history [--id ID] [--json]\n  local-inventory [--json]\n  check --all|--favorites|--id ID [--json] (built-in direct and native sources, GUI closed)\n  automation-tick [--json] (owned scheduler only)\n  capabilities [--json]\n  managers [--json]\n  manager-version MANAGER\n  manager-installed MANAGER\n  manager-updates MANAGER\n  manager-search MANAGER QUERY\n  manager-search-many MANAGER[,MANAGER...] QUERY [--json]\n  manager-check-update MANAGER SOURCE SCOPE ID [--variant VARIANT] [--repository REPO] [--json]\n  manager-resolve MANAGER SOURCE ID\n  open|library|settings|queue-review\n  queue-pause|queue-resume|queue-cancel\n  queue-skip|migration-review --id ID\n  add|install [HTTPS_REPO]\n  catalog|subscribe-catalog HTTPS_JSON_URL (review in GUI)\n  search [QUERY]\n  refresh|review [--all|--id ID]\n  launch|remove|update|rollback|open-folder --id ID\n  install-tracked|uninstall|repair --id ID\n  release-history --id ID\n  release-review --id ID --tag TAG\n  pin|skip|unskip --id ID --version VERSION\n  unpin --id ID\n  native-track PACKAGE_IDENTITY_JSON\n  native-install|native-update|native-uninstall --id ID\n  protocol-status [--json] | register-protocol (Windows)\n  --licenses | --version | --help\nEnvironment: UPDAINIUM_CONFIG_DIR (read-only config override), UPDAINIUM_GUI (absolute GUI executable override).";

fn distinct_gui(path: &Path, current: &Path) -> bool {
    if !path.is_absolute() || !path.is_file() { return false; }
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        // A symlink or hard link to this CLI must not recursively dispatch itself.
        let (Ok(candidate),Ok(ours))=(path.metadata(),current.metadata()) else {return false;};
        use std::os::unix::fs::PermissionsExt;
        candidate.permissions().mode() & 0o111 != 0 && (candidate.dev(),candidate.ino()) != (ours.dev(),ours.ino())
    }
    #[cfg(windows)] {
        use std::{fs::File,os::windows::io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
        fn identity(path:&Path)->Option<(u32,u32,u32)>{
            let file=File::open(path).ok()?;
            let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
            if unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0{return None;}
            Some((info.dwVolumeSerialNumber,info.nFileIndexHigh,info.nFileIndexLow))
        }
        let (Some(candidate),Some(ours))=(identity(path),identity(current))else{return false;};
        candidate!=ours
    }
    #[cfg(not(any(unix,windows)))] { path != current }
}
fn gui_path(current: &Path) -> Result<PathBuf,String> {
    if let Some(override_path) = std::env::var_os("UPDAINIUM_GUI") {
        let path = PathBuf::from(override_path);
        if distinct_gui(&path,current) { return Ok(path); }
        return Err("UPDAINIUM_GUI must point to an existing absolute GUI executable.".into());
    }
    let parent = current.parent().ok_or("Cannot locate CLI directory.")?;
    #[cfg(windows)]
    let names = ["updainium.exe","Updainium.exe"];
    #[cfg(not(windows))]
    let names = ["updainium","Updainium"];
    names.iter().map(|name|parent.join(name)).find(|path|distinct_gui(path,current))
        .ok_or_else(|| "Updainium GUI not found beside CLI. Set UPDAINIUM_GUI to its executable.".into())
}
fn dispatch(action: external::Action) -> Result<&'static str,String> {
    let current = std::env::current_exe().map_err(|_|"Cannot locate CLI executable.")?;
    let gui = gui_path(&current)?;
    let mut cmd = Command::new(gui);
    let uri=action.to_uri();
    let receipt=if std::env::var_os("UPDAINIUM_GUI").is_some(){None}else{Some(updainium_lib::cli_delivery::begin(&uri)?)};
    if let Some(request)=&receipt{cmd.arg("--internal-cli-delivery").arg(request.id()).arg(format!("receipt-{uri}"));}else{cmd.arg(&uri);}
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    if cmd.spawn().is_err(){if let Some(request)=&receipt{request.abandon();}return Err("Could not start Updainium.".into());}
    match receipt{Some(request)=>request.await_status(),None=>Ok("dispatched-unconfirmed")}
}
#[cfg(windows)]
fn protocol_status(gui: &Path) -> Result<&'static str,String> {
    use windows_registry::CLASSES_ROOT;
    let key = match CLASSES_ROOT.open("updainium") {
        Ok(key) => key,
        Err(e) if e.code().0 as u32 == 0x80070002 => return Ok("missing"),
        Err(_) => return Err("Cannot inspect the protocol registration.".into()),
    };
    let expected = format!("\"{}\" \"%1\"", gui.to_str().ok_or("GUI path is not valid Unicode.")?);
    let command = key.open(r"shell\open\command").and_then(|k|k.get_string(""));
    if command.as_ref().is_ok_and(|value|value.eq_ignore_ascii_case(&expected)) && key.get_string("URL Protocol").is_ok() {
        return Ok("registered");
    }
    let marker = key.get_string("UpdainiumManagedCommand").ok();
    if marker.is_some() && command.ok() == marker { return Ok("repairable"); }
    Ok("conflict")
}

#[cfg(windows)]
fn register_protocol(gui: &Path) -> Result<(),String> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE, Transaction};
    let filename = gui.file_name().and_then(|p|p.to_str()).ok_or("Invalid GUI path.")?;
    if !filename.eq_ignore_ascii_case("updainium.exe") { return Err("Registration requires Updainium.exe.".into()); }
    let state = protocol_status(gui)?;
    if state == "registered" { return Ok(()); }
    if state == "conflict" { return Err("Existing protocol association is not owned by this CLI. It was left unchanged.".into()); }
    let tx = Transaction::new().map_err(|e|e.to_string())?;
    let path = r"Software\Classes\updainium";
    let missing = |code: u32| code == 0x80070002;
    // Do not shadow a machine-wide registration. Re-check the per-user key
    // inside the write transaction before creating or repairing it.
    match LOCAL_MACHINE.open(path) {
        Ok(_) => return Err("A machine-wide protocol association already exists.".into()),
        Err(e) if missing(e.code().0 as u32) => {},
        Err(_) => return Err("Cannot inspect machine-wide protocol registration.".into()),
    }
    match CURRENT_USER.options().read().transaction(&tx).open(path) {
        Ok(key) => {
            if state != "repairable" { return Err("Protocol registration changed; try again.".into()); }
            let marker = key.get_string("UpdainiumManagedCommand").map_err(|_|"Registration ownership changed.")?;
            let current = CURRENT_USER.options().read().transaction(&tx).open(format!(r"{path}\shell\open\command"))
                .and_then(|k|k.get_string("")).map_err(|_|"Registration ownership changed.")?;
            if marker != current { return Err("Registration ownership changed.".into()); }
        }
        Err(e) if missing(e.code().0 as u32) && state == "missing" => {},
        Err(_) => return Err("Cannot safely create or repair the protocol registration.".into()),
    }
    let command = format!("\"{}\" \"%1\"",gui.to_str().ok_or("GUI path is not valid Unicode.")?);
    let key = CURRENT_USER.options().read().write().create().transaction(&tx).open(path).map_err(|e|e.to_string())?;
    key.set_string("", "URL:Updainium Protocol").map_err(|e|e.to_string())?;
    key.set_string("URL Protocol", "").map_err(|e|e.to_string())?;
    key.set_string("UpdainiumManagedCommand", &command).map_err(|e|e.to_string())?;
    let handler = CURRENT_USER.options().read().write().create().transaction(&tx).open(format!(r"{path}\shell\open\command")).map_err(|e|e.to_string())?;
    handler.set_string("", &command).map_err(|e|e.to_string())?;
    drop(handler);
    drop(key);
    tx.commit().map_err(|e|e.to_string())
}

fn protocol_command(register: bool) -> Result<serde_json::Value,String> {
    #[cfg(windows)] {
        let gui = gui_path(&std::env::current_exe().map_err(|_|"Cannot locate CLI.")?)?;
        if register { register_protocol(&gui)?; }
        Ok(serde_json::json!({"apiVersion":external::API_VERSION,"state":protocol_status(&gui)?}))
    }
    #[cfg(not(windows))] {
        if register { return Err("Protocol registration is managed by the platform installer.".into()); }
        Ok(serde_json::json!({"apiVersion":external::API_VERSION,"state":"unsupported"}))
    }
}

fn live_manager_directory()->Result<PathBuf,String>{
    // An override is a read-only catalog snapshot, never device-local execution consent.
    if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some() {
        return Err("UPDAINIUM_CONFIG_DIR is read-only; native live queries require the actual device catalog.".into());
    }
    external_store::config_dir()
}
fn manager_query_result(result:package_managers::QueryResult)->(u8,serde_json::Value){
    let code=if result.truncated{5}else{0};
    (code,serde_json::json!({"apiVersion":external::API_VERSION,"result":result}))
}
fn manager_query(manager:&str,request:package_managers::ManagerQuery)->ExitCode{
    match live_manager_directory().and_then(|directory|package_managers::manual::query_one(&directory,manager,request)){
        Ok(result)=>{let (code,data)=manager_query_result(result);println!("{data}");ExitCode::from(code)}
        Err(error)=>{eprintln!("{error}");ExitCode::from(4)}
    }
}

#[cfg(windows)]
#[path="../binary_identity.rs"]
mod binary_identity;
#[cfg(windows)]
binary_identity::embed_identity!("cli");

fn main() -> ExitCode {
    #[cfg(windows)]
    std::hint::black_box(&BINARY_IDENTITY);
    let args: Result<Vec<_>,_> = std::env::args_os().skip(1).map(|a|a.into_string()).collect();
    let Ok(args) = args else { eprintln!("Arguments must be valid Unicode."); return ExitCode::from(2); };
    if args.len()==1 && args[0]=="--licenses" { print!("{}",updainium_lib::license_notices());return ExitCode::SUCCESS; }
    let command = match external::parse_cli(&args) {
        Ok(cmd) => cmd,
        Err(err) => { eprintln!("{err}"); return ExitCode::from(2); }
    };
    match command {
        Cli::Help => println!("{HELP}"),
        Cli::Version => println!("{}",env!("CARGO_PKG_VERSION")),
        Cli::Capabilities => println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"appVersion":env!("CARGO_PKG_VERSION"),
            "scheme":"updainium","readOnly":["licenses","list","updates","status","history","local-inventory","managers","manager-version","manager-installed","manager-updates","manager-search","manager-search-many","manager-check-update","manager-resolve"],"interactive":["open","library","queue-review","queue-pause","queue-resume","queue-cancel","queue-skip","migration-review","catalog","subscribe-catalog","add","search","refresh","review","launch","remove","update","rollback","open-folder","release-history","release-review","pin","unpin","skip","unskip","install-tracked","uninstall","repair","settings","native-track","native-install","native-update","native-uninstall"],
            "liveCheck":{"command":"check","scopes":["all","favorites","id"],"sources":["native","builtin-direct"],"requiresClosedGui":true,"installs":false},"automationTick":{"command":"automation-tick","requiresOwnedScheduler":true},"portable":cfg!(any(windows,target_os="linux",target_os="macos")),"portableFormats":if cfg!(windows){vec!["zip","standalone-exe"]}else if cfg!(target_os="linux"){vec!["appimage","zip","tar.gz"]}else if cfg!(target_os="macos"){vec!["zip-app","dmg-app"]}else{vec![]},"protocolRegistration":cfg!(windows),"requiresConfirmation":["queue-pause","queue-resume","queue-cancel","queue-skip","pin","unpin","skip","unskip","launch","remove","update","rollback","open-folder","install-tracked","uninstall","repair","native-track","native-install","native-update","native-uninstall"],"directExecutable":true})),
        Cli::ProtocolStatus | Cli::RegisterProtocol => {
            match protocol_command(matches!(command,Cli::RegisterProtocol)) {
                Ok(data) => println!("{data}"),
                Err(err) => { eprintln!("{err}"); return ExitCode::from(3); }
            }
        }
        Cli::Managers => {
            match external_store::config_dir().and_then(|dir|{
                let enabled=external_store::enabled_managers(&dir)?;
                let external=if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some(){vec![]}else{package_managers::extension::public_discovery(&dir)?};
                Ok((enabled,external))
            }){
                Ok((enabled,external))=>{let mut managers=serde_json::to_value(package_managers::discover()).expect("serializable manager discovery");if let Some(rows)=managers.as_array_mut(){for row in rows.iter_mut(){row["enabled"]=serde_json::json!(row["id"].as_str().is_some_and(|id|enabled.iter().any(|value|value==id)));}rows.extend(external);}
                    println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"managerContractVersion":package_managers::CONTRACT_VERSION,"managers":managers}));},
                Err(error)=>{eprintln!("{error}");return ExitCode::from(4);}
            }
        },
        Cli::ManagerVersion(manager) => return manager_query(&manager,package_managers::ManagerQuery::Version),
        Cli::ManagerInstalled(manager) => return manager_query(&manager,package_managers::ManagerQuery::Installed),
        Cli::ManagerUpdates(manager) => return manager_query(&manager,package_managers::ManagerQuery::Updates),
        Cli::ManagerResolve(manager,source,id) => return manager_query(&manager,package_managers::ManagerQuery::Resolve{id,source}),
        Cli::ManagerSearch(manager,query) => return manager_query(&manager,package_managers::ManagerQuery::Search{query}),
        Cli::ManagerSearchMany(managers,term) => {
            match live_manager_directory().and_then(|directory|package_managers::manual::search_many(&directory,&managers,&term)){
                Ok(results)=>{let partial=results.iter().any(|row|row.incomplete());println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"state":if partial{"partial"}else{"ok"},"results":results}));if partial{return ExitCode::from(5);}},
                Err(error)=>{eprintln!("{error}");return ExitCode::from(4);}
            }
        },
        Cli::ManagerCheckUpdate(request) => {
            match live_manager_directory().and_then(|directory|package_managers::manual::check_update(&directory,&request)){
                Ok(update)=>{let unknown=update["state"]=="unknown";println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"update":update}));if unknown{return ExitCode::from(5);}},
                Err(error)=>{eprintln!("{error}");return ExitCode::from(4);}
            }
        },
        Cli::AutomationTick => {let (code,data)=automation_runner::tick();println!("{data}");return ExitCode::from(code);}
        Cli::Check(scope) => {
            let (code,data)=headless_check::run(scope);
            println!("{data}");
            return ExitCode::from(code);
        }
        Cli::LocalInventory => {
            match external_store::config_dir().and_then(|dir|external_store::local_inventory(&dir)) {
                Ok(data)=>println!("{data}"),
                Err(err)=>{println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"state":"error","entries":[]}));eprintln!("{err}");return ExitCode::from(4);}
            }
        }
        Cli::History(id) => {
            match external_store::config_dir().and_then(|dir|external_store::history(&dir,id.as_deref())) {
                Ok(data) => println!("{data}"),
                Err(err) => {
                    println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"state":"error","limit":200,"history":[]}));
                    eprintln!("{err}"); return ExitCode::from(4);
                }
            }
        }
        Cli::Read(verb) => {
            match external_store::config_dir().and_then(|dir|external_store::query(&dir,verb,external_store::now_ms())) {
                Ok(data) => println!("{data}"),
                Err(err) => {
                    println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"state":"error","apps":[]}));
                    eprintln!("{err}"); return ExitCode::from(4);
                }
            }
        }
        Cli::Interactive(action) => match dispatch(action){
            Ok(status)=>{
                println!("{}",serde_json::json!({"delivery":status,"operationCompleted":false}));
                match status{"accepted"=>(),"rejected"=>return ExitCode::from(6),_=>return ExitCode::from(5)}
            },
            Err(err)=>{eprintln!("{err}");return ExitCode::from(3);}
        },
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod manager_query_exit_tests {
    use super::*;
    #[test]
    fn complete_and_truncated_results_keep_the_same_json_contract(){
        for manager in ["winget","ext-fixture"] {
            for truncated in [false,true] {
                let result=package_managers::QueryResult{manager:manager.into(),version:None,packages:vec![],truncated};
                let (code,data)=manager_query_result(result);
                assert_eq!(code,if truncated{5}else{0});
                assert_eq!(data["apiVersion"],external::API_VERSION);
                assert_eq!(data["result"]["manager"],manager);
                assert_eq!(data["result"]["truncated"],truncated);
                assert_eq!(data["result"]["packages"],serde_json::json!([]));
            }
        }
    }
}
