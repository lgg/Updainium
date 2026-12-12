//! Device-local scheduler authorization. No imported settings can grant this binding.
use serde::{Deserialize,Serialize};
use std::{fs,io::Write,path::{Path,PathBuf},time::{Duration,Instant}};
use sha2::{Digest,Sha256};
use tauri::Manager;
#[derive(Serialize,Deserialize,Clone,Debug)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Binding{pub schema:u32,pub enabled:bool,pub backend:String,pub executable:PathBuf,pub cache:PathBuf,pub config:PathBuf}
pub(crate) const FILE:&str="os-scheduler.json";
pub(crate) fn load(config:&Path)->Result<Option<Binding>,String>{
    let path=config.join(FILE);
    match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Cannot inspect scheduler binding.".into()),Ok(m) if !m.is_file()||m.len()>16*1024=>return Err("Invalid scheduler binding.".into()),_=>{}}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        for dir in [config,&path]{
            let meta=fs::symlink_metadata(dir).map_err(|_|"Scheduler consent ownership unavailable.")?;
            if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0||meta.file_type().is_symlink()||dir==path.as_path()&&meta.nlink()!=1{return Err("Scheduler consent is not safely user-owned.".into());}
        }
    }
    use std::io::Read;
    let mut raw=String::new();
    crate::open_regular_file(&path)?.take(16*1024+1).read_to_string(&mut raw).map_err(|_|"Cannot read scheduler binding.")?;
    if raw.len()>16*1024{return Err("Scheduler binding exceeds its limit.".into());}
    let binding:Binding=serde_json::from_str(&raw).map_err(|_|"Invalid scheduler binding.")?;
    if binding.schema!=1||!binding.cache.is_absolute()||!binding.executable.is_absolute()||!binding.config.is_absolute(){return Err("Invalid scheduler binding.".into());}
    Ok(Some(binding))
}
pub(crate) fn authorized_cache(config:&Path)->Result<Option<PathBuf>,String>{
    let Some(binding)=load(config)?else{return Ok(None)};
    if !binding.enabled{return Ok(None);}
    if binding.backend!=backend()||backend()=="unsupported"{return Err("Scheduler backend does not match this platform.".into());}
    let current=std::env::current_exe().and_then(fs::canonicalize).map_err(|_|"Cannot verify scheduler executable.")?;
    if current!=binding.executable||fs::canonicalize(config).ok().as_ref()!=Some(&binding.config)||fs::canonicalize(&binding.cache).ok().as_ref()!=Some(&binding.cache){return Err("Scheduler registration binding changed.".into());}
    crate::cache_permissions::validate_directory(&binding.cache)?;
    Ok(Some(binding.cache))
}

#[derive(Serialize,Debug)]
#[serde(rename_all="camelCase")]
pub(crate) struct Status{backend:String,state:String,enabled:bool,available:bool,has_binding:bool,detail:String}
pub(crate) fn require_registration(config:&Path,expected_cache:&Path)->Result<(),String>{
    if authorized_cache(config)?.as_deref()!=Some(expected_cache){return Err("OS scheduling is no longer authorized for this cache.".into());}
    let binding=load(config)?.filter(|b|b.enabled&&b.backend==backend()&&b.cache==expected_cache).ok_or("OS scheduling is no longer authorized.")?;
    let current=std::env::current_exe().and_then(fs::canonicalize).map_err(|_|"Cannot verify scheduler executable.")?;
    if binding.executable!=current||native::inspect(&binding)?!=Registration::Registered{return Err("Native scheduler registration is missing, inactive or changed.".into());}
    if !load(config)?.is_some_and(|latest|latest.enabled&&same_binding(&latest,&binding)){return Err("Scheduler registration changed during review.".into());}
    #[cfg(unix)]crate::cache_permissions::tighten_private_directory(expected_cache)?;
    Ok(())
}
fn backend()->&'static str{
    if cfg!(windows){"task-scheduler"}else if cfg!(target_os="macos"){"launchd"}else if cfg!(target_os="linux"){"systemd-user"}else{"unsupported"}
}
fn key(binding:&Binding)->String{
    let hash=format!("{:x}",Sha256::digest(binding.config.to_string_lossy().as_bytes()));
    format!("updainium-scheduler-{}",&hash[..20])
}
fn text_path(path:&Path)->Result<&str,String>{
    path.to_str().filter(|s|!s.is_empty()&&!s.chars().any(char::is_control)&&s.len()<=4096).ok_or("Unsupported scheduler path.".into())
}
fn fresh(app:&tauri::AppHandle)->Result<Binding,String>{
    if backend()=="unsupported"{return Err("No native scheduler backend on this platform.".into());}
    let config=fs::canonicalize(app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?).map_err(|_|"Configuration unavailable.")?;
    let gui=std::env::current_exe().and_then(fs::canonicalize).map_err(|_|"Cannot locate GUI executable.")?;
    let parent=gui.parent().ok_or("Missing GUI directory.")?;
    #[cfg(windows)]let filename="updainium-cli.exe";
    #[cfg(not(windows))]let filename="updainium-cli";
    let executable=parent.join(filename);crate::check_regular_file(&executable)?;
    let executable=fs::canonicalize(executable).map_err(|_|"Cannot locate installed Updainium CLI.")?;
    #[cfg(unix)]{
        use std::os::unix::fs::PermissionsExt;
        if std::env::var_os("APPIMAGE").is_some()||executable.starts_with("/tmp")||executable.starts_with("/var/tmp")||executable.starts_with("/run")||fs::metadata(&executable).map_err(|_|"CLI unavailable.")?.permissions().mode()&0o111==0{
            return Err("OS scheduling requires a stable installed CLI, not an AppImage mount or temporary build.".into());
        }
    }
    text_path(&executable)?;text_path(&config)?;
    let cache=fs::canonicalize(crate::cache_directory(app)?).map_err(|_|"Cache unavailable.")?;
    Ok(Binding{schema:1,enabled:false,backend:backend().into(),executable,cache,config})
}
fn write_binding(config:&Path,binding:&Binding)->Result<(),String>{
    let path=config.join(FILE);
    if path.exists(){crate::check_regular_file(&path)?;}
    let temporary=config.join(format!(".scheduler-{}-{}.tmp",std::process::id(),crate::external_store::now_ms()));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temporary).map_err(|_|"Cannot create scheduler journal.")?;
    let outcome=(||->Result<(),String>{
        file.write_all(&serde_json::to_vec(binding).map_err(|_|"Invalid scheduler journal.")?).and_then(|_|file.sync_all()).map_err(|_|"Cannot persist scheduler journal.")?;
        drop(file);crate::external_store::replace_file(&temporary,&path).map_err(|_|"Cannot publish scheduler journal.")?;
        #[cfg(unix)]fs::File::open(config).and_then(|f|f.sync_all()).map_err(|_|"Cannot sync scheduler journal.")?;
        Ok(())
    })();
    if outcome.is_err(){let _=fs::remove_file(temporary);}outcome
}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]enum Registration{Missing,Registered,Inactive,Conflict}
impl Registration{fn text(self)->&'static str{match self{Self::Missing=>"missing",Self::Registered=>"registered",Self::Inactive=>"inactive",Self::Conflict=>"conflict"}}}

#[cfg(unix)]
mod unix_files{
    use super::*;
    use std::os::unix::fs::{MetadataExt,OpenOptionsExt};
    pub(super) fn owned_directory(root:&Path,create:bool)->Result<PathBuf,String>{
        if !root.is_absolute(){return Err("Scheduler directory must be absolute.".into());}
        let mut current=root;let mut suffix=Vec::new();
        loop{
            match fs::symlink_metadata(current){
                Ok(meta)=>{
                    if !meta.is_dir()||meta.file_type().is_symlink()||meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0{return Err("Scheduler directory is not safely user-owned.".into());}
                    break;
                }
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{suffix.push(current.file_name().ok_or("Invalid scheduler directory.")?.to_owned());current=current.parent().ok_or("Invalid scheduler directory.")?;}
                Err(_)=>return Err("Cannot inspect scheduler directory.".into()),
            }
        }
        let mut path=fs::canonicalize(current).map_err(|_|"Cannot resolve scheduler directory.")?;
        for part in suffix.into_iter().rev(){path.push(part);if create{
            fs::create_dir(&path).map_err(|_|"Cannot create scheduler directory.")?;
            let m=fs::symlink_metadata(&path).map_err(|_|"Cannot inspect scheduler directory.")?;
            if !m.is_dir()||m.file_type().is_symlink()||m.uid()!=unsafe{libc::geteuid()}||m.mode()&0o022!=0{return Err("Scheduler directory ownership changed.".into());}
        }}
        Ok(path)
    }
    pub(super) fn matches(path:&Path,content:&str)->Result<Option<bool>,String>{
        let meta=match fs::symlink_metadata(path){Ok(m)=>m,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Cannot inspect scheduler file.".into())};
        if !meta.is_file()||meta.file_type().is_symlink()||meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0||meta.len()>16*1024{return Ok(Some(false));}
        Ok(Some(fs::read(path).map_err(|_|"Cannot read scheduler file.")?==content.as_bytes()))
    }
    pub(super) fn create(path:&Path,content:&str)->Result<(),String>{
        match matches(path,content)?{Some(true)=>return Ok(()),Some(false)=>return Err("Existing scheduler file differs; left unchanged.".into()),None=>{}}
        let mut file=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path).map_err(|_|"Cannot create scheduler file.")?;
        file.write_all(content.as_bytes()).and_then(|_|file.sync_all()).map_err(|_|"Cannot write scheduler file.".into())
    }
    pub(super) fn remove(path:&Path,content:&str)->Result<(),String>{
        match matches(path,content)?{Some(true)=>fs::remove_file(path).map_err(|_|"Cannot remove owned scheduler file.".into()),Some(false)=>Err("Scheduler file changed; left unchanged.".into()),None=>Ok(())}
    }
}
#[cfg(target_os="linux")]
mod native{
    use super::*;
    fn ctl(args:&[&str])->Result<(Option<i32>,String,String),String>{
        let executable=["/usr/bin/systemctl","/bin/systemctl"].iter().map(Path::new).find(|p|p.is_file()).ok_or("systemd is unavailable.")?;
        let mut command=vec!["--user".to_owned(),"--no-pager".to_owned()];command.extend(args.iter().map(|s|s.to_string()));
        crate::package_managers::process::run_raw(executable,&command,Instant::now()+Duration::from_secs(12))
    }
    fn checked(args:&[&str])->Result<String,String>{let (code,out,_)=ctl(args)?;if code==Some(0){Ok(out)}else{Err("systemd user scheduler command failed.".into())}}
    pub(super) fn available()->Result<(),String>{checked(&["show-environment"]).map(|_|())}
    fn root(create:bool)->Result<PathBuf,String>{
        let base=std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p|p.is_absolute()).or_else(||std::env::var_os("HOME").map(|p|PathBuf::from(p).join(".config"))).ok_or("User config directory unavailable.")?;
        unix_files::owned_directory(&base.join("systemd/user"),create)
    }
    fn quote(path:&Path)->Result<String,String>{Ok(format!("\"{}\"",text_path(path)?.replace('\\',"\\\\").replace('"',"\\\"").replace('%',"%%").replace('$',"$$")))}
    fn definitions(b:&Binding,create:bool)->Result<[(PathBuf,String);2],String>{
        let dir=root(create)?;let id=key(b);
        let service=format!("[Unit]\nDescription=Updainium owned scheduled check {id}\n[Service]\nType=oneshot\nExecStart={} automation-tick --json\nTimeoutStartSec=15min\n",quote(&b.executable)?);
        let timer=format!("[Unit]\nDescription=Updainium owned schedule {id}\n[Timer]\nOnCalendar=*-*-* *:*:00\nAccuracySec=15s\nPersistent=true\nUnit={id}.service\n[Install]\nWantedBy=timers.target\n");
        Ok([(dir.join(format!("{id}.service")),service),(dir.join(format!("{id}.timer")),timer)])
    }
    fn props(name:&str)->Result<std::collections::BTreeMap<String,String>,String>{
        let (code,out,_)=ctl(&["show",name,"-p","LoadState","-p","FragmentPath","-p","DropInPaths","-p","ActiveState","-p","UnitFileState"])?;
        let map:std::collections::BTreeMap<_,_>=out.lines().filter_map(|line|line.split_once('=').map(|(k,v)|(k.to_owned(),v.to_owned()))).collect();
        if map.get("LoadState").map(String::as_str)==Some("not-found"){return Ok(map);}
        if code!=Some(0)||map.get("LoadState").is_none(){return Err("Cannot inspect systemd scheduler registration.".into());}Ok(map)
    }
    pub(super) fn inspect(b:&Binding)->Result<Registration,String>{
        let defs=definitions(b,false)?;let mut found=0;let mut active=false;
        for (path,content) in defs{
            let name=text_path(Path::new(path.file_name().ok_or("Missing unit name.")?))?;
            let file=unix_files::matches(&path,&content)?;
            let prop=props(name)?;
            let loaded=prop.get("LoadState").map(String::as_str)!=Some("not-found");
            if file==Some(false)||loaded&&(prop.get("FragmentPath").map(String::as_str)!=Some(text_path(&path)?)||prop.get("DropInPaths").is_none_or(|v|!v.is_empty())){return Ok(Registration::Conflict);}
            if file.is_none()&&loaded{return Ok(Registration::Conflict);}
            if file==Some(true){found+=1;}
            if name.ends_with(".timer"){active=prop.get("ActiveState").map(String::as_str)==Some("active")&&prop.get("UnitFileState").map(String::as_str)==Some("enabled");}
        }
        Ok(if found==0{Registration::Missing}else if found==2&&active{Registration::Registered}else{Registration::Inactive})
    }
    pub(super) fn enable(b:&Binding)->Result<(),String>{
        if inspect(b)?==Registration::Conflict{return Err("Existing systemd registration conflicts.".into());}
        let defs=definitions(b,true)?;for (path,content) in &defs{unix_files::create(path,content)?;}
        checked(&["daemon-reload"])?;
        if inspect(b)?==Registration::Conflict{return Err("Systemd loaded an unexpected unit or override.".into());}
        let timer=format!("{}.timer",key(b));checked(&["enable","--now",&timer])?;
        if inspect(b)?!=Registration::Registered{return Err("Systemd timer registration was not verified.".into());}Ok(())
    }
    pub(super) fn disable(b:&Binding)->Result<(),String>{
        let status=inspect(b)?;if status==Registration::Missing{return Ok(());}if status==Registration::Conflict{return Err("Systemd registration changed; left unchanged.".into());}
        let timer=format!("{}.timer",key(b));let defs=definitions(b,false)?;
        if unix_files::matches(&defs[1].0,&defs[1].1)?==Some(true){checked(&["disable","--now",&timer])?;}
        for (path,content) in &defs{unix_files::remove(path,content)?;}checked(&["daemon-reload"])?;
        if inspect(b)?!=Registration::Missing{return Err("Systemd registration removal was not verified.".into());}Ok(())
    }
}
#[cfg(target_os="macos")]
mod native{
    use super::*;
    fn launch(args:&[&str])->Result<(Option<i32>,String,String),String>{crate::package_managers::process::run_raw(Path::new("/bin/launchctl"),&args.iter().map(|v|v.to_string()).collect::<Vec<_>>(),Instant::now()+Duration::from_secs(12))}
    fn checked(args:&[&str])->Result<String,String>{let (code,out,_)=launch(args)?;if code==Some(0){Ok(out)}else{Err("launchd user scheduler command failed.".into())}}
    fn domain()->String{format!("gui/{}",unsafe{libc::geteuid()})}
    pub(super) fn available()->Result<(),String>{checked(&["print",&domain()]).map(|_|())}
    fn label(b:&Binding)->String{format!("com.livrasand.{}",key(b))}
    fn xml(s:&str)->String{s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&apos;")}
    fn definition(b:&Binding,create:bool)->Result<(PathBuf,String),String>{
        let home=std::env::var_os("HOME").map(PathBuf::from).ok_or("User home unavailable.")?;
        let dir=unix_files::owned_directory(&home.join("Library/LaunchAgents"),create)?;
        let label=label(b);let exe=xml(text_path(&b.executable)?);
        let content=format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\"><dict><key>Label</key><string>{label}</string><key>ProgramArguments</key><array><string>{exe}</string><string>automation-tick</string><string>--json</string></array><key>StartInterval</key><integer>60</integer><key>ProcessType</key><string>Background</string><key>RunAtLoad</key><false/></dict></plist>\n");
        Ok((dir.join(format!("{label}.plist")),content))
    }
    pub(super) fn inspect(b:&Binding)->Result<Registration,String>{
        let (path,content)=definition(b,false)?;let file=unix_files::matches(&path,&content)?;
        if file==Some(false){return Ok(Registration::Conflict);}
        let target=format!("{}/{}",domain(),label(b));let (code,out,err)=launch(&["print",&target])?;
        if code!=Some(0){
            if code==Some(113)||err.contains("Could not find service"){return Ok(if file.is_some(){Registration::Inactive}else{Registration::Missing});}
            return Err("Cannot inspect launchd registration.".into());
        }
        if file!=Some(true){return Ok(Registration::Conflict);}
        let lines:Vec<_>=out.lines().map(str::trim).collect();
        let program=text_path(&b.executable)?;let expected_path=format!("path = {}",text_path(&path)?);let expected_program=format!("program = {program}");
        let Some(start)=lines.iter().position(|line|*line=="arguments = {")else{return Ok(Registration::Conflict)};
        let args=lines.get(start+1..start+5).unwrap_or(&[]);
        if !lines.contains(&expected_path.as_str())||!lines.contains(&expected_program.as_str())||args!=[program,"automation-tick","--json","}"]{return Ok(Registration::Conflict);}
        Ok(Registration::Registered)
    }
    pub(super) fn enable(b:&Binding)->Result<(),String>{
        match inspect(b)?{Registration::Registered=>return Ok(()),Registration::Conflict=>return Err("Existing launchd registration conflicts.".into()),_=>{}}
        let (path,content)=definition(b,true)?;unix_files::create(&path,&content)?;
        checked(&["bootstrap",&domain(),text_path(&path)?])?;
        if inspect(b)?!=Registration::Registered{return Err("LaunchAgent registration was not verified.".into());}Ok(())
    }
    pub(super) fn disable(b:&Binding)->Result<(),String>{
        match inspect(b)?{Registration::Missing=>return Ok(()),Registration::Conflict=>return Err("LaunchAgent changed; left unchanged.".into()),Registration::Registered=>{checked(&["bootout",&format!("{}/{}",domain(),label(b))])?;},Registration::Inactive=>{}}
        let (path,content)=definition(b,false)?;unix_files::remove(&path,&content)?;
        if inspect(b)?!=Registration::Missing{return Err("LaunchAgent removal was not verified.".into());}Ok(())
    }
}
#[cfg(windows)]
mod native{
    use super::*;
    use std::os::windows::process::CommandExt;
    fn call(action:&str,b:Option<&Binding>)->Result<String,String>{
        let system=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory unavailable.")?;
        let executable=system.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if !executable.is_file(){return Err("Windows PowerShell unavailable.".into());}
        let mut command=std::process::Command::new(executable);
        command.args(["-NoLogo","-NoProfile","-NonInteractive","-Command",include_str!("os_scheduler/windows.ps1")]).env("UPDAINIUM_SCHEDULER_ACTION",action).creation_flags(0x08000000);
        if let Some(b)=b{
            let exe=text_path(&b.executable)?;
            let exe=exe.strip_prefix(r"\\?\").filter(|p|p.as_bytes().get(1)==Some(&b':')).ok_or("Task Scheduler requires a local drive executable.")?;
            command.env("UPDAINIUM_SCHEDULER_NAME",key(b)).env("UPDAINIUM_SCHEDULER_EXE",exe);
        }
        let (code,out,_)=crate::package_managers::process::run_raw_command(command,Instant::now()+Duration::from_secs(30))?;
        if code!=Some(0){return Err("Windows Task Scheduler command failed; registration requires review.".into());}
        Ok(out.trim().to_owned())
    }
    pub(super) fn available()->Result<(),String>{if call("available",None)?=="available"{Ok(())}else{Err("Windows Task Scheduler unavailable.".into())}}
    pub(super) fn inspect(b:&Binding)->Result<Registration,String>{
        match call("inspect",Some(b))?.as_str(){"missing"=>Ok(Registration::Missing),"registered"=>Ok(Registration::Registered),"inactive"=>Ok(Registration::Inactive),"conflict"=>Ok(Registration::Conflict),_=>Err("Unknown Task Scheduler state.".into())}
    }
    pub(super) fn enable(b:&Binding)->Result<(),String>{
        if call("enable",Some(b))?=="registered"&&inspect(b)?==Registration::Registered{Ok(())}else{Err("Task Scheduler registration was not verified.".into())}
    }
    pub(super) fn disable(b:&Binding)->Result<(),String>{
        if call("disable",Some(b))?=="missing"&&inspect(b)?==Registration::Missing{Ok(())}else{Err("Task Scheduler removal was not verified.".into())}
    }
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
mod native{
    use super::*;
    pub(super) fn available()->Result<(),String>{Err("Unsupported OS scheduler.".into())}
    pub(super) fn inspect(_: &Binding)->Result<Registration,String>{Err("Unsupported OS scheduler.".into())}
    pub(super) fn enable(_: &Binding)->Result<(),String>{Err("Unsupported OS scheduler.".into())}
    pub(super) fn disable(_: &Binding)->Result<(),String>{Err("Unsupported OS scheduler.".into())}
}
fn same_binding(a:&Binding,b:&Binding)->bool{a.config==b.config&&a.cache==b.cache&&a.executable==b.executable&&a.backend==b.backend}
fn status(app:&tauri::AppHandle)->Status{
    let backend=backend().to_owned();
    let mut result=Status{backend,state:"unavailable".into(),enabled:false,available:false,has_binding:false,detail:String::new()};
    let run=(||->Result<(),String>{
        let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
        let stored=load(&config)?;result.has_binding=stored.is_some();result.enabled=stored.as_ref().is_some_and(|b|b.enabled);
        native::available()?;
        let fresh=fresh(app);
        result.available=fresh.is_ok();
        let binding=match stored.as_ref(){Some(value)=>value,None=>fresh.as_ref().map_err(Clone::clone)?};
        if binding.backend!=result.backend||fs::canonicalize(&config).ok().as_ref()!=Some(&binding.config){return Err("Scheduler binding no longer identifies this device catalog.".into());}
        let registration=native::inspect(binding)?;
        result.state=if registration==Registration::Conflict||stored.is_none()&&registration!=Registration::Missing{"conflict"}
            else if result.enabled&&fresh.as_ref().is_ok_and(|v|same_binding(v,binding))&&registration==Registration::Registered{"registered"}
            else if stored.is_some(){"inactive"}else{"missing"}.into();
        if result.state=="inactive"{result.detail="Registration is incomplete, disabled or points to a different installation. Remove the owned registration before enabling again.".into();}
        if result.state=="conflict"{result.detail="An unexpected native registration exists. No unrelated task was modified.".into();}
        Ok(())
    })();
    if let Err(error)=run{result.detail=error;}
    result
}
fn revoke_registration(config:&Path,binding:&mut Binding,remove:impl FnOnce(&Binding)->Result<(),String>)->Result<(),String>{
    binding.enabled=false;
    write_binding(config,binding)?;
    remove(binding)
}
static MUTATION:std::sync::Mutex<()>=std::sync::Mutex::new(());
#[tauri::command]
pub(crate) async fn os_scheduler_status(app:tauri::AppHandle)->Result<Status,String>{
    tauri::async_runtime::spawn_blocking(move||{let _guard=MUTATION.lock().map_err(|_|"Scheduler state unavailable.")?;Ok(status(&app))}).await.map_err(|_|"Scheduler status worker failed.".to_owned())?
}
#[tauri::command]
pub(crate) async fn os_scheduler_set(app:tauri::AppHandle,enabled:bool)->Result<Status,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _guard=MUTATION.try_lock().map_err(|_|"Scheduler registration is busy.")?;
        let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
        let previous=load(&config)?;
        if enabled{
            native::available()?;
            let mut binding=fresh(&app)?;
            if let Some(old)=previous.as_ref(){
                if !same_binding(old,&binding){return Err("Remove the old scheduler registration before enabling this installation.".into());}
                if native::inspect(old)?==Registration::Conflict{return Err("Scheduler registration changed; left unchanged.".into());}
            }else if native::inspect(&binding)?!=Registration::Missing{return Err("Existing scheduler registration has no local ownership journal.".into());}
            // A crash during registration leaves execution disabled until explicit repair.
            write_binding(&config,&binding)?;
            native::enable(&binding)?;
            binding.enabled=true;write_binding(&config,&binding)?;
        }else if let Some(mut binding)=previous{
            if binding.backend!=backend()||fs::canonicalize(&config).ok().as_ref()!=Some(&binding.config){return Err("Scheduler binding does not identify this installation.".into());}
            revoke_registration(&config,&mut binding,|binding|{native::available()?;native::disable(binding)})?;
            fs::remove_file(config.join(FILE)).map_err(|_|"Scheduler removed, but local journal cleanup failed.")?;
        }
        Ok(status(&app))
    }).await.map_err(|_|"Scheduler registration worker failed.".to_owned())?
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn disable_revokes_durable_permission_even_when_native_removal_fails(){
        let dir=std::env::temp_dir().join(format!("updainium-scheduler-revoke-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::create_dir(&dir).unwrap();
        let dir=fs::canonicalize(dir).unwrap();
        let mut binding=Binding{schema:1,enabled:true,backend:backend().into(),executable:dir.join("cli"),cache:dir.clone(),config:dir.clone()};
        write_binding(&dir,&binding).unwrap();
        let result=revoke_registration(&dir,&mut binding,|_|{
            assert!(!load(&dir).unwrap().unwrap().enabled);
            Err("Native scheduler unavailable".into())
        });
        assert!(result.is_err());assert!(!load(&dir).unwrap().unwrap().enabled);
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn stable_id_depends_on_catalog_not_app_names(){
        let mut b=Binding{schema:1,enabled:false,backend:"systemd-user".into(),executable:PathBuf::from("/app/updainium-cli"),cache:PathBuf::from("/cache"),config:PathBuf::from("/config")};
        let id=key(&b);b.executable=PathBuf::from("/app-new/updainium-cli");assert_eq!(key(&b),id);
        b.config=PathBuf::from("/config-other");assert_ne!(key(&b),id);
    }
}
