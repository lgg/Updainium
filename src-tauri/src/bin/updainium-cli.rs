use std::{path::{Path,PathBuf}, process::{Command,Stdio,ExitCode}};
use updainium_lib::{external::{self,Cli}, external_store};

const HELP: &str = "Updainium CLI\n  list|updates|status [--json]\n  capabilities [--json]\n  managers [--json]\n  manager-version MANAGER [--json]\n  packages MANAGER [--json]\n  package-search MANAGER QUERY [--json]\n  package-search-many MANAGER[,MANAGER...] QUERY [--json]\n  package-update MANAGER SOURCE SCOPE ID [--json]\n  open|library|settings\n  add|install [HTTPS_REPO]\n  search [QUERY]\n  refresh|review [--all|--id ID]\n  launch|remove --id ID\n  package-install|package-upgrade|package-uninstall --id ID\n  protocol-status [--json] | register-protocol (Windows)\n  --version | --help\nEnvironment: UPDAINIUM_CONFIG_DIR (read-only config override), UPDAINIUM_GUI (absolute GUI executable override).";

fn gui_path(current: &Path) -> Result<PathBuf,String> {
    if let Some(override_path) = std::env::var_os("UPDAINIUM_GUI") {
        let path = PathBuf::from(override_path);
        if path.is_absolute() && path.is_file() && path != current { return Ok(path); }
        return Err("UPDAINIUM_GUI must point to an existing absolute GUI executable.".into());
    }
    let parent = current.parent().ok_or("Cannot locate CLI directory.")?;
    #[cfg(windows)]
    let names = ["updainium.exe","Updainium.exe"];
    #[cfg(not(windows))]
    let names = ["updainium","Updainium"];
    names.iter().map(|name|parent.join(name)).find(|path|path.is_file())
        .ok_or_else(|| "Updainium GUI not found beside CLI. Set UPDAINIUM_GUI to its executable.".into())
}
fn dispatch(action: external::Action) -> Result<(),String> {
    let current = std::env::current_exe().map_err(|_|"Cannot locate CLI executable.")?;
    let gui = gui_path(&current)?;
    let mut cmd = Command::new(gui);
    cmd.arg(action.to_uri()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)] { use std::os::windows::process::CommandExt; cmd.creation_flags(0x08000000); }
    cmd.spawn().map_err(|_| "Could not start Updainium.".to_owned())?;
    Ok(())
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

fn main() -> ExitCode {
    let args: Result<Vec<_>,_> = std::env::args_os().skip(1).map(|a|a.into_string()).collect();
    let Ok(args) = args else { eprintln!("Arguments must be valid Unicode."); return ExitCode::from(2); };
    if args==["managers"]||args==["managers","--json"]{
        match external_store::config_dir().and_then(|dir|{let enabled=updainium_lib::package_managers::enabled_from_settings(&dir)?;updainium_lib::package_managers::discover_at(&dir,&enabled)}){
            Ok(managers)=>{println!("{}",serde_json::json!({"apiVersion":1,"managers":managers}));return ExitCode::SUCCESS;}
            Err(e)=>{eprintln!("{e}");return ExitCode::from(1);}
        }
    }
    if args.first().is_some_and(|verb|verb=="manager-version"){
        let manager=match args.as_slice(){[_,manager]=>manager,[_,manager,flag] if flag=="--json"=>manager,_=>{eprintln!("Invalid manager version query.");return ExitCode::from(2);}};
        use updainium_lib::package_managers as pm;
        match external_store::config_dir().and_then(|dir|{let enabled=pm::enabled_from_settings(&dir)?;pm::manager_version_at(&dir,manager,&enabled)}){
            Ok(version)=>{println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"manager":manager,"version":version}));return ExitCode::SUCCESS;}
            Err(e)=>{eprintln!("{e}");return ExitCode::from(1);}
        }
    }
    if args.first().is_some_and(|verb|verb=="package-update"){
        let fields=if args.last().is_some_and(|v|v=="--json"){&args[..args.len()-1]}else{&args[..]};
        let [_,manager,source,scope,id]=fields else{eprintln!("Invalid package update query. See --help.");return ExitCode::from(2);};
        use updainium_lib::package_managers as pm;
        let identity=pm::PackageIdentity{manager:manager.clone(),source:source.clone(),scope:scope.clone(),id:id.clone()};
        match external_store::config_dir().and_then(|dir|{let enabled=pm::enabled_from_settings(&dir)?;pm::check_update_at(&dir,&identity,&enabled)}){
            Ok(result)=>{println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"update":result}));return ExitCode::SUCCESS;}
            Err(e)=>{eprintln!("{e}");return ExitCode::from(1);}
        }
    }
    if args.first().is_some_and(|verb|verb=="package-search-many"){
        let (managers,term)=match args.as_slice(){
            [_,managers,term]=> (managers,term),
            [_,managers,term,flag] if flag=="--json"=>(managers,term),
            _=>{eprintln!("Invalid multi-source query. See --help.");return ExitCode::from(2);}
        };
        let managers:Vec<_>=managers.split(',').map(str::to_owned).collect();
        use updainium_lib::package_managers as pm;
        match external_store::config_dir().and_then(|dir|{let enabled=pm::enabled_from_settings(&dir)?;pm::search_many_at(&dir,&managers,&enabled,term)}){
            Ok(results)=>{println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"results":results}));return ExitCode::SUCCESS;}
            Err(e)=>{eprintln!("{e}");return ExitCode::from(1);}
        }
    }
    if matches!(args.first().map(String::as_str),Some("packages"|"package-search")){
        let data=match args.as_slice(){
            [verb,manager] if verb=="packages"=>Some((manager.as_str(),None)),
            [verb,manager,flag] if verb=="packages"&&flag=="--json"=>Some((manager.as_str(),None)),
            [verb,manager,term] if verb=="package-search"=>Some((manager.as_str(),Some(term.as_str()))),
            [verb,manager,term,flag] if verb=="package-search"&&flag=="--json"=>Some((manager.as_str(),Some(term.as_str()))),
            _=>None,
        };
        let Some((manager,term))=data else{eprintln!("Invalid package query. See --help.");return ExitCode::from(2);};
        use updainium_lib::package_managers as pm;
        match external_store::config_dir().and_then(|dir|{let enabled=pm::enabled_from_settings(&dir)?;match term{Some(term)=>pm::search_at(&dir,manager,&enabled,term),None=>pm::inventory_at(&dir,manager,&enabled)}}){
            Ok(items)=>{println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"packages":items}));return ExitCode::SUCCESS;}
            Err(e)=>{eprintln!("{e}");return ExitCode::from(1);}
        }
    }
    let command = match external::parse_cli(&args) {
        Ok(cmd) => cmd,
        Err(err) => { eprintln!("{err}"); return ExitCode::from(2); }
    };
    match command {
        Cli::Help => println!("{HELP}"),
        Cli::Version => println!("{}",env!("CARGO_PKG_VERSION")),
        Cli::Capabilities => println!("{}",serde_json::json!({"apiVersion":external::API_VERSION,"appVersion":env!("CARGO_PKG_VERSION"),
            "scheme":"updainium","readOnly":["list","updates","status","managers","manager-version","packages","package-search","package-search-many","package-update"],"interactive":["open","library","add","search","refresh","review","launch","remove","settings","package-install","package-upgrade","package-uninstall"],
            "portable":cfg!(windows),"protocolRegistration":cfg!(windows),"requiresConfirmation":["launch","remove","package-install","package-upgrade","package-uninstall"],"directExecutable":true})),
        Cli::ProtocolStatus | Cli::RegisterProtocol => {
            match protocol_command(matches!(command,Cli::RegisterProtocol)) {
                Ok(data) => println!("{data}"),
                Err(err) => { eprintln!("{err}"); return ExitCode::from(3); }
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
        Cli::Interactive(action) => if let Err(err) = dispatch(action) { eprintln!("{err}"); return ExitCode::from(3); },
    }
    ExitCode::SUCCESS
}
