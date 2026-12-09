use super::*;
use std::sync::Mutex;
use std::{time::Instant,fs,io::{Read,Write}};
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Plan{pub identity:PackageIdentity,pub action:String,pub from:Option<String>,pub candidate:Option<String>,pub program:String,pub command:Vec<String>,pub token:String}
struct StoredPlan{plan:Plan,created:Instant,executable:std::path::PathBuf,commit:Option<String>}
#[derive(Default)]
pub struct PackageOperations{plan:Mutex<Option<StoredPlan>>,operation:Mutex<()>,exclusive:std::sync::Arc<std::sync::atomic::AtomicBool>}

pub(crate) struct MutationPermit(std::sync::Arc<std::sync::atomic::AtomicBool>);
impl Drop for MutationPermit{
    fn drop(&mut self){self.0.store(false,std::sync::atomic::Ordering::Release);}
}
fn acquire_exclusive(flag:&std::sync::Arc<std::sync::atomic::AtomicBool>)->Result<MutationPermit,String>{
    use std::sync::atomic::Ordering;
    flag.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map_err(|_|"Another installation or removal is active.")?;
    Ok(MutationPermit(flag.clone()))
}
fn mutation_permit(app:&tauri::AppHandle)->Result<MutationPermit,String>{
    acquire_exclusive(&app.state::<PackageOperations>().exclusive)
}
pub(crate) fn direct_mutation_permit(app:&tauri::AppHandle)->Result<MutationPermit,String>{
    let permit=mutation_permit(app)?;
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    if read_pending(&dir)?.is_some(){return Err("Reconcile the unfinished native package operation first.".into());}
    Ok(permit)
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ResultState{pub outcome:&'static str,pub installed_version:Option<String>,pub message:&'static str}
// Device-local interlock. It is intentionally not part of portable settings or backups.
const PENDING_FILE:&str="native-package-pending.json";
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
pub struct PendingNative{
    pub identity:PackageIdentity,
    pub action:String,
    pub from:Option<String>,
    pub token:String,
}
impl PendingNative{
    fn from_plan(p:&Plan)->Self{Self{identity:p.identity.clone(),action:p.action.clone(),from:p.from.clone(),token:p.token.clone()}}
    fn valid(&self)->bool{valid_identity(&self.identity)&&matches!(self.action.as_str(),"install"|"update"|"uninstall")&&
        !self.token.is_empty()&&self.token.len()<=128&&self.token.bytes().all(|b|b.is_ascii_digit()||b==b'-')&&
        self.from.as_ref().is_none_or(|v|!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control))}
}
pub(super) fn read_pending(dir:&Path)->Result<Option<PendingNative>,String>{
    let path=dir.join(PENDING_FILE);
    let meta=match fs::symlink_metadata(&path){Ok(meta)=>meta,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Cannot inspect the pending native operation.".into())};
    if !meta.file_type().is_file()||meta.len()>16*1024{return Err("Invalid pending native operation file. Inspect local recovery state.".into());}
    let mut bytes=vec![];
    fs::File::open(&path).map_err(|_|"Cannot read the pending native operation.")?.take(16*1024+1).read_to_end(&mut bytes).map_err(|_|"Cannot read the pending native operation.")?;
    if bytes.len()>16*1024{return Err("Pending native operation exceeds its size limit.".into());}
    let record:PendingNative=serde_json::from_slice(&bytes).map_err(|_|"Pending native operation is damaged. Inspect local recovery state.")?;
    if !record.valid(){return Err("Pending native operation is invalid. Inspect local recovery state.".into());}
    Ok(Some(record))
}
fn sync_directory(dir:&Path)->Result<(),String>{
    #[cfg(unix)] {fs::File::open(dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot persist the native operation journal.")?;}
    #[cfg(not(unix))] {let _=dir;}
    Ok(())
}
fn begin_pending(dir:&Path,record:&PendingNative)->Result<(),String>{
    if !record.valid(){return Err("Invalid native operation journal entry.".into());}
    let data=serde_json::to_vec(record).map_err(|_|"Cannot encode the native operation journal.")?;
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(dir.join(PENDING_FILE)).map_err(|_|"Cannot create the native operation journal; reconcile any pending operation first.")?;
    file.write_all(&data).and_then(|_|file.sync_all()).map_err(|_|"Cannot persist the native operation journal.")?;
    drop(file);
    sync_directory(dir)
}
fn clear_pending(dir:&Path,token:&str)->Result<(),String>{
    let pending=read_pending(dir)?.ok_or("No pending native operation.")?;
    if pending.token!=token{return Err("Pending native operation changed. Review it again.".into());}
    fs::remove_file(dir.join(PENDING_FILE)).map_err(|_|"Cannot clear the native operation journal.")?;
    sync_directory(dir)
}
#[tauri::command]
pub fn package_manager_pending(app:tauri::AppHandle)->Result<Option<PendingNative>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    read_pending(&dir)
}
#[tauri::command]
pub fn package_manager_acknowledge(app:tauri::AppHandle,token:String)->Result<(),String>{
    let _permit=mutation_permit(&app)?;
        let state=app.state::<PackageOperations>();
    let _guard=state.operation.try_lock().map_err(|_|"A native package operation is still active.")?;
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    // The UI obtains explicit confirmation that the external process has stopped.
    // Acknowledgment only removes the interlock; it is not evidence of success.
    clear_pending(&dir,&token)
}
#[derive(Clone,Debug,Default,Deserialize,PartialEq,Eq)]
#[serde(deny_unknown_fields)]
struct PackageOptions{architecture:Option<String>,version:Option<String>,location:Option<String>}
#[derive(Debug)]
struct SourcePolicy{options:PackageOptions,pinned:bool,skipped:Vec<String>}
impl SourcePolicy{
    fn validate(&self,identity:&PackageIdentity,action:&str,candidate:Option<&str>)->Result<(),String>{
        if action=="uninstall"{return Ok(());}
        if self.pinned{return Err("Unpin the installed package before changing its version.".into());}
        if self.skipped.is_empty(){return Ok(());}
        let version=candidate.ok_or("The native candidate is unknown; skipped versions cannot be excluded safely.")?;
        if self.skipped.iter().any(|v|v==version){return Err("This exact native version is skipped.".into());}
        if !exact_version_target(identity){return Err("This adapter cannot lock a native candidate against changes. Clear skipped versions explicitly before the operation.".into());}
        Ok(())
    }
}
fn exact_version_target(p:&PackageIdentity)->bool{matches!(p.manager.as_str(),"winget"|"apt"|"dnf"|"chocolatey")}
fn valid_option_version(v:&str)->bool{
    !v.is_empty()&&v.len()<=128&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+:-~".contains(&b))
}
fn valid_location(v:&str)->bool{
    let b=v.as_bytes();
    b.len()>=4&&b.len()<=512&&b[0].is_ascii_alphabetic()&&b[1]==b':'&&b[2]==b'\\'&&
        !v.chars().any(|c|c.is_control()||matches!(c,'"'|'<'|'>'|'|'|'?'|'*'|'/'))&&
        v[3..].split('\\').all(|part|!part.is_empty()&&part!="."&&part!=".."&&!part.ends_with('.')&&!part.ends_with(' ')&&!part.contains(':'))
}
fn options_from(source:&serde_json::Value,p:&PackageIdentity)->Result<PackageOptions,String>{
    let value=&source["packageOptions"];
    if value.is_null(){return Ok(PackageOptions::default());}
    if p.manager!="winget"||p.source!="winget"||p.scope=="unknown"{return Err("Installer options are unsupported for this identity.".into());}
    let options:PackageOptions=serde_json::from_value(value.clone()).map_err(|_|"Invalid package options.")?;
    if options.architecture.as_deref().is_some_and(|a|!matches!(a,"x86"|"x64"|"arm64"))||
        options.version.as_deref().is_some_and(|v|!valid_option_version(v))||
        options.location.as_deref().is_some_and(|v|!valid_location(v)){
        return Err("Invalid package architecture, version or local installation path.".into());
    }
    Ok(options)
}
fn operation_args(p:&PackageIdentity,action:&str,options:&PackageOptions,from:Option<&str>,candidate:Option<&str>)->Result<Vec<String>,String>{
    let a=adapter(&p.manager)?;
    let mutation=a.mutation.ok_or("Native changes are unavailable for this adapter.")?;
    let mut result=mutation(p,action)?;
    if action!="uninstall"&&p.manager=="winget"{
        if let Some(architecture)=&options.architecture{result.extend(["--architecture".into(),architecture.clone()]);}
        if let Some(version)=candidate{
            if !valid_option_version(version){return Err("WinGet candidate version cannot be safely passed as an exact argument.".into());}
            result.extend(["--version".into(),version.into()]);
        }
        if action=="install"{if let Some(location)=&options.location{result.extend(["--location".into(),location.clone()]);}}
    }
    if p.manager=="apt"&&action!="uninstall"{
        let version=candidate.filter(|v|valid_option_version(v)).ok_or("An exact APT candidate is required.")?;
        *result.last_mut().ok_or("Missing APT target.")?=format!("{}={version}",p.id);
    }
    if p.manager=="dnf"&&matches!(action,"install"|"update"|"uninstall"){
        let version=if action=="uninstall"{from}else{candidate}.ok_or("An exact RPM version is required.")?;
        *result.last_mut().ok_or("Missing RPM target.")?=dnf::version_target(p,version)?;
    }
    if p.manager=="macports"&&action=="uninstall"{
        let version=from.filter(|v|macports::version_base(v).is_some()).ok_or("Exact MacPorts installed version is required.")?;
        result.push(format!("@{version}"));
    }
    if p.manager=="chocolatey"&&matches!(action,"install"|"update"|"uninstall"){
        let version=(if action=="uninstall"{from}else{candidate}).filter(|v|valid_option_version(v)).ok_or("An exact Chocolatey version is required.")?;
        result.extend(["--version".into(),version.into()]);
    }
    Ok(result)
}
#[cfg(target_os="linux")]
fn privileged_program(path:&str)->Result<std::path::PathBuf,String>{
    runner::protected_system_program(path)
}
pub(super) fn mutation_environment_available(p:&PackageIdentity)->bool{
    if !matches!(p.manager.as_str(),"apt"|"pacman"|"dnf"){return true;}
    #[cfg(target_os="linux")]{
        privileged_program("/usr/bin/pkexec").is_ok()&&match p.manager.as_str(){
            "apt"=>privileged_program("/usr/bin/apt-get").is_ok()&&privileged_program("/usr/bin/dpkg").is_ok(),
            "pacman"=>privileged_program("/usr/bin/pacman").is_ok(),
            "dnf"=>privileged_program("/usr/bin/rpm").is_ok()&&(privileged_program("/usr/bin/dnf5").is_ok()||privileged_program("/usr/bin/dnf").is_ok()),
            _=>false,
        }
    }
    #[cfg(not(target_os="linux"))]{false}
}
fn execution(exe:&Path,p:&PackageIdentity,action:&str,mut command:Vec<String>,candidate:Option<&str>)->Result<(std::path::PathBuf,Vec<String>),String>{
    if matches!(p.manager.as_str(),"apt"|"pacman"|"dnf"){
        #[cfg(target_os="linux")]{
            let native=match p.manager.as_str(){
                "dnf" if action=="uninstall"=>{
                    let rpm=privileged_program("/usr/bin/rpm")?;
                    rpm
                },
                "dnf"=>{
                    let detected=std::fs::canonicalize(exe).map_err(|_|"Cannot resolve DNF executable.")?;
                    let native=["/usr/bin/dnf5","/usr/bin/dnf"].iter().filter_map(|path|privileged_program(path).ok()).find(|path|*path==detected).ok_or("DNF must resolve to a protected system executable.")?;
                    let repo=dnf::mutation_repository(&native,p,action,candidate.ok_or("Missing exact RPM candidate.")?)?;
                    command.insert(0,format!("--repo={repo}"));
                    native
                },
                "pacman"=>privileged_program("/usr/bin/pacman")?,
                _=>privileged_program(if action=="uninstall"{"/usr/bin/dpkg"}else{"/usr/bin/apt-get"})?,
            };
            let pkexec=privileged_program("/usr/bin/pkexec")?;
            command.insert(0,native.to_str().ok_or("Unsupported system executable path.")?.to_owned());
            return Ok((pkexec,command));
        }
        #[cfg(not(target_os="linux"))]{return Err("System mutation is unavailable on this platform.".into());}
    }
    #[cfg(windows)]
    if p.manager=="scoop"&&p.scope=="system"{
        let status=runner::powershell_query(r#"$ErrorActionPreference='Stop'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
$principal=[Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if ($principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)) { 'authorized' } else { 'not-authorized' }
"#,&[])?;
        if status.trim()!="authorized"{return Err("Global Scoop operations need an already authorized administrator process. Use Scoop's native administrator workflow if unavailable.".into());}
    }
    #[cfg(target_os="macos")]
    if p.manager=="macports"{
        use std::os::unix::fs::MetadataExt;
        let native=std::fs::canonicalize(exe).map_err(|_|"Cannot resolve MacPorts executable.")?;
        let meta=std::fs::metadata(&native).map_err(|_|"Cannot inspect MacPorts executable.")?;
        if meta.uid()==0{
            let native_standard=runner::protected_system_program("/opt/local/bin/port")?;
            if native!=native_standard{return Err("Root-owned MacPorts operations require the standard protected MacPorts executable.".into());}
            let native=native_standard;
            let sudo=runner::protected_system_program("/usr/bin/sudo")?;
            let path=native.to_str().ok_or("Unsupported MacPorts executable path.")?;
            let mut probe=args(&["-n","-l","--",path]);probe.extend(command.iter().cloned());
            runner::run(&sudo,&probe,Duration::from_secs(10)).map_err(|_|"MacPorts requires existing administrator authorization. Use the native terminal workflow if authorization is not available.")?;
            command.insert(0,path.to_owned());command.insert(0,"--".into());command.insert(0,"-n".into());
            return Ok((sudo,command));
        }
        return Ok((native,command));
    }
    if action=="update"&&p.manager=="flatpak"{
        let version=candidate.ok_or("Flatpak update version is unknown.")?;
        let commit=flatpak::reviewed_update_commit(exe,p,version)?;
        command.push(format!("--commit={commit}"));
    }
    if action=="update"&&p.manager=="snap"{
        let version=candidate.ok_or("Snap update version is unknown.")?;
        let revision=snap::reviewed_update_revision(exe,p,version)?;
        command.push(format!("--revision={revision}"));
    }
    Ok((exe.to_owned(),command))
}
fn checked_source(dir:&Path,identity:&PackageIdentity,_action:&str)->Result<SourcePolicy,String>{
    if read_pending(dir)?.is_some(){return Err("Reconcile the unfinished native package operation first.".into());}
    let text=crate::external_store::read_settings(dir)?.ok_or("Library unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&text).map_err(|_|"Invalid library.")?;
    let sources=root["sources"].as_array().ok_or("Invalid library sources.")?;
    let mut tracked=sources.iter().filter(|s|serde_json::from_value::<PackageIdentity>(s["package"].clone()).ok().is_some_and(|p|same_identity(&p,identity)));
    let source=tracked.next().ok_or("Package is not tracked.")?;
    if tracked.next().is_some(){return Err("Multiple tracked records have the same native package identity.".into());}
    if sources.iter().filter(|s|serde_json::from_value::<PackageIdentity>(s["package"].clone()).ok().is_some_and(|p|same_installation_slot(&p,identity))).count()!=1{
        return Err("Multiple tracked sources share this installation slot. Review duplicate records before changing packages.".into());
    }
    if serde_json::from_value::<PackageIdentity>(source["package"].clone()).ok().as_ref()!=Some(identity){return Err("Use the exact tracked package identity.".into());}
    let pinned=source["pinnedVersion"].as_str().is_some_and(|s|!s.is_empty());
    let mut skipped:Vec<String>=source["skippedVersions"].as_array().into_iter().flatten().map(|v|v.as_str().map(str::to_owned).ok_or("Invalid skipped native version.")).collect::<Result<_,_>>()?;
    if let Some(version)=source["skippedVersion"].as_str(){if !version.is_empty(){skipped.push(version.to_owned());}}
    if skipped.len()>1001||skipped.iter().any(|v|v.is_empty()||v.len()>1024||v.chars().any(char::is_control)){return Err("Invalid native version policy.".into());}
    // A previous external installer must be reconciled before using another manager.
    if let Some(history)=root["operationHistory"].as_array(){
        let mut seen=std::collections::HashSet::new();
        if history.iter().rev().any(|entry|entry["operation"].as_str()!=Some("predownload")&&
            entry["sourceId"].as_str().is_some_and(|id|seen.insert(id))&&matches!(entry["outcome"].as_str(),Some("installer-starting"|"installer-opened"))){
            return Err("Reconcile the unfinished external installer first.".into());
        }
    }
    Ok(SourcePolicy{options:options_from(source,identity)?,pinned,skipped})
}
pub(super) fn observed(identity:&PackageIdentity,enabled:&[String])->Result<Option<String>,String>{
    let (a,exe)=active_adapter(&identity.manager,enabled)?;
    if let Some(observe)=a.observe{return observe(&exe,identity);}
    inventory(&identity.manager,enabled)?.into_iter().find(|row|row.identity==*identity).map(|row|Some(row.version))
        .ok_or_else(||"Package identity was not found in the partial inventory; installed state is unknown.".into())
}
fn lookup_term(identity:&PackageIdentity)->String{
    if identity.manager=="brew"{identity.id.rsplit('/').next().unwrap_or(&identity.id).to_ascii_lowercase()}else{identity.id.to_ascii_lowercase()}
}
fn remote_matches(candidate:&PackageIdentity,requested:&PackageIdentity)->bool{
    if same_identity(candidate,requested){return true;}
    if requested.manager=="scoop"&&candidate.manager=="scoop"&&candidate.source.eq_ignore_ascii_case(&requested.source)&&candidate.id.eq_ignore_ascii_case(&requested.id)&&candidate.scope=="user"&&requested.scope=="system"{return true;}
    // A remote WinGet catalog does not declare the installed scope. The requested scope
    // is explicit, and the native installer must accept it; the source and exact ID cannot change.
    matches!(requested.manager.as_str(),"winget"|"msstore")&&candidate.manager==requested.manager&&candidate.source==requested.source&&
        candidate.id.eq_ignore_ascii_case(&requested.id)&&candidate.scope=="unknown"&&matches!(requested.scope.as_str(),"user"|"system")
}
fn candidate_for(a:&Adapter,exe:&Path,identity:&PackageIdentity,action:&str,from:&Option<String>)->Result<Option<String>,String>{
    match action{
        "install"=>{
            if a.observe.is_none(){return Err("New installations require exact installed identity detection.".into());}
            if identity.manager=="apt"{
                let version=apt::exact_candidate(identity)?.ok_or("Exact APT candidate is unavailable.")?;
                apt::validate_new_install(identity,&version)?;
                return Ok(Some(version));
            }
            if identity.manager=="chocolatey"{return Ok(Some(chocolatey::exact_install_candidate(exe,identity)?));}
            if identity.manager=="dnf"{return Ok(Some(dnf::install_candidate(exe,identity)?));}
            if identity.manager=="macports"{return Ok(Some(macports::exact_candidate(exe,identity)?));}
            if matches!(identity.manager.as_str(),"winget"|"msstore"){return Ok(Some(winget::exact_candidate(identity)?));}
            let search=a.search.ok_or("Installation requires exact remote lookup.")?;
            let rows=search(exe,&lookup_term(identity))?;
            let mut rows=rows.iter().filter(|row|remote_matches(&row.identity,identity));
            let row=rows.next().ok_or("Exact package not found in the selected remote and scope.")?;
            if rows.any(|r|r.version!=row.version){return Err("Remote package version is ambiguous.".into());}
            Ok(Some(row.version.clone()))
        },
        "update"=>{
            let check=a.update_check.ok_or("This manager cannot establish update availability.")?;
            let result=check(exe,identity)?;
            if result.state!="available"||result.installed_version!=*from{return Err("No verified native update is available. Refresh installed state.".into());}
            Ok(result.candidate_version)
        },
        "uninstall"=>{
            if identity.manager=="apt"{apt::protect_remove(exe,identity)?;}
            if identity.manager=="macports"{macports::removal_allowed(exe,identity)?;}
            Ok(None)
        },
        _=>Err("Unsupported native action.".into())
    }
}
fn review_candidate(a:&Adapter,exe:&Path,identity:&PackageIdentity,action:&str,from:&Option<String>,options:&PackageOptions)->Result<Option<String>,String>{
    let candidate=candidate_for(a,exe,identity,action,from)?;
    if action!="uninstall"{
        if let Some(version)=&options.version{
            // Selecting a non-latest release is explicit; WinGet must resolve that exact manifest.
            runner::run(exe,&args(&["show","--id",&identity.id,"--exact","--source","winget","--version",version,"--disable-interactivity"]),Duration::from_secs(60))?;
            if action=="update"{winget::validate_upgrade_version(identity,from.as_deref().ok_or("Installed WinGet version is unknown.")?,version)?;}
            return Ok(Some(version.clone()));
        }
    }
    if action=="update"&&identity.manager=="winget"{
        let target=candidate.as_deref().ok_or("Exact WinGet upgrade candidate is required.")?;
        winget::validate_upgrade_version(identity,from.as_deref().ok_or("Installed WinGet version is unknown.")?,target)?;
    }
    Ok(candidate)
}
fn candidate_matches(identity:&PackageIdentity,candidate:Option<&str>,after:Option<&str>)->bool{
    match (candidate,after){
        (Some(expected),Some(actual)) if !expected.eq_ignore_ascii_case("unknown")=>{
            if identity.manager=="macports"{macports::version_base(actual)==Some(expected)}else{actual==expected}
        },
        _=>false,
    }
}
fn revision_marker(exe:&Path,identity:&PackageIdentity)->Result<Option<String>,String>{
    match identity.manager.as_str(){
        "flatpak"=>Ok(Some(flatpak::installed_commit(exe,identity)?)),
        "snap"=>Ok(Some(snap::installed_revision(exe,identity)?)),
        _=>Ok(None)
    }
}
fn plan_for(dir:&Path,identity:PackageIdentity,action:String)->Result<Plan,String>{
    if !valid_identity(&identity){return Err("Invalid package identity.".into());}
    let policy=checked_source(dir,&identity,&action)?;
     let enabled=enabled_from_settings(dir)?;
    let from=observed(&identity,&enabled)?;
    if (action=="install"&&from.is_some())||(action!="install"&&from.is_none()){return Err("Package installation state does not match the requested action.".into());}
    let (a,exe)=active_adapter(&identity.manager,&enabled)?;
    let candidate=review_candidate(&a,&exe,&identity,&action,&from,&policy.options)?;
    policy.validate(&identity,&action,candidate.as_deref())?;
    let (program,command)=execution(&exe,&identity,&action,operation_args(&identity,&action,&policy.options,from.as_deref(),candidate.as_deref())?,candidate.as_deref())?;
    let program=program.to_str().ok_or("Unsupported native executable path.")?.to_owned();
    // The token is an in-process one-time plan identifier, not a credential.
    let token=format!("{}-{}-{}",std::process::id(),crate::external_store::now_ms(),PLAN_SEQUENCE.fetch_add(1,std::sync::atomic::Ordering::Relaxed));
    Ok(Plan{identity,action,from,candidate,program,command,token})
}
static PLAN_SEQUENCE:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
#[tauri::command]
pub async fn package_manager_plan(app:tauri::AppHandle,identity:PackageIdentity,action:String)->Result<Plan,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        let _permit=mutation_permit(&app)?;
        let state=app.state::<PackageOperations>();
        let _guard=state.operation.try_lock().map_err(|_|"Another native package operation is active.")?;
        let enabled=enabled_from_settings(&dir)?;
        let (_,executable)=active_adapter(&identity.manager,&enabled)?;
        let plan=plan_for(&dir,identity,action)?;
        let commit=if plan.action=="update"{revision_marker(&executable,&plan.identity)?}else{None};
        *state.plan.lock().map_err(|_|"Cannot store package plan.")?=Some(StoredPlan{plan:plan.clone(),created:Instant::now(),executable,commit});
        Ok(plan)
    }).await.map_err(|_|"Could not prepare package operation.")?
}
#[tauri::command]
pub async fn package_manager_apply(app:tauri::AppHandle,token:String)->Result<ResultState,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        let _permit=mutation_permit(&app)?;
        let state=app.state::<PackageOperations>();
        let _guard=state.operation.try_lock().map_err(|_|"Another native package operation is active.")?;
        let stored={
            let mut slot=state.plan.lock().map_err(|_|"Cannot read package plan.")?;
            let pending=slot.as_ref().ok_or("No pending native plan.")?;
            if pending.plan.token!=token||pending.created.elapsed()>Duration::from_secs(120){return Err("The native operation plan has expired or changed.".into());}
            slot.take().ok_or("No pending native plan.")?
        };
        let p=stored.plan;
        let policy=checked_source(&dir,&p.identity,&p.action)?;
        let enabled=enabled_from_settings(&dir)?;
        let from=observed(&p.identity,&enabled)?;
        if from!=p.from{return Err("Installed version changed. Review a new plan.".into());}
        let (a,exe)=active_adapter(&p.identity.manager,&enabled)?;
        let candidate=review_candidate(&a,&exe,&p.identity,&p.action,&from,&policy.options)?;
        policy.validate(&p.identity,&p.action,candidate.as_deref())?;
        if candidate!=p.candidate{return Err("The native candidate changed. Review a new plan.".into());}
        let (program,args)=execution(&exe,&p.identity,&p.action,operation_args(&p.identity,&p.action,&policy.options,from.as_deref(),candidate.as_deref())?,candidate.as_deref())?;
        if exe!=stored.executable||program.to_str()!=Some(p.program.as_str())||args!=p.command{return Err("The native executable or command changed. Review a new plan.".into());}
        if let Some(commit)=&stored.commit{
            if revision_marker(&exe,&p.identity)?.as_ref()!=Some(commit){return Err("Installed native revision changed. Review a new plan.".into());}
        }
        // Failures after starting a mutating process are ambiguous until its installed state can be checked.
        begin_pending(&dir,&PendingNative::from_plan(&p))?;
        let success=runner::mutate(&program,&args);
        let after=observed(&p.identity,&enabled);
        match (success,after){
            (Ok(true),Ok(after))=>{
                let revision_target=args.iter().find_map(|arg|arg.strip_prefix("--commit=").or_else(||arg.strip_prefix("--revision=")));
                let revision_matches=revision_target.is_none_or(|target|revision_marker(&exe,&p.identity).is_ok_and(|actual|actual.as_deref()==Some(target)));
                let version_matches=candidate_matches(&p.identity,candidate.as_deref(),after.as_deref())&&revision_matches;
                let verified=match p.action.as_str(){
                    "install"=>after.is_some()&&version_matches,
                    "update"=>after.is_some()&&version_matches&&(after!=from||stored.commit.as_ref().is_some_and(|before|revision_marker(&exe,&p.identity).is_ok_and(|after|after.is_some_and(|v|v!=*before)))),
                    "uninstall"=>a.observe.is_some()&&after.is_none(),
                    _=>false
                };
                if verified{clear_pending(&dir,&p.token)?;}
                Ok(ResultState{outcome:if verified{"completed"}else{"reconciliation-required"},installed_version:after,message:if verified{"Native operation verified."}else{"Native process exited, but the expected package state was not verified."}})
            }
            (_,after)=>Ok(ResultState{outcome:"reconciliation-required",installed_version:after.ok().flatten(),message:"Native operation did not return a verified result. Review installed state before retrying."})
        }
    }).await.map_err(|_|"Package operation task failed; inspect native state before retrying.")?
}

#[cfg(test)]
mod journal_tests{
    #[test]
    fn installation_permit_excludes_other_operations_and_releases_on_drop(){
        let flag=std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let first=super::acquire_exclusive(&flag).unwrap();
        assert!(super::acquire_exclusive(&flag).is_err());
        drop(first);
        assert!(super::acquire_exclusive(&flag).is_ok());
    }
    use super::*;
    #[test]fn pending_survives_restart_and_requires_exact_acknowledgment(){
        let dir=runner::TempDir::new().unwrap();
        let p=PendingNative{identity:package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity,action:"update".into(),from:Some("1".into()),token:"1-2-3".into()};
        assert_eq!(read_pending(dir.path()).unwrap(),None);
        begin_pending(dir.path(),&p).unwrap();
        assert_eq!(read_pending(dir.path()).unwrap(),Some(p.clone()));
        assert!(begin_pending(dir.path(),&p).is_err());
        assert!(clear_pending(dir.path(),"1-2-4").is_err());
        assert!(checked_source(dir.path(),&p.identity,"update").unwrap_err().contains("Reconcile"));
        clear_pending(dir.path(),&p.token).unwrap();
        assert_eq!(read_pending(dir.path()).unwrap(),None);
    }
    #[test]fn installer_options_reject_argument_and_path_injection(){
        assert!(valid_location(r"C:\Program Files\Example"));assert!(!valid_location(r"C:\..\Example"));assert!(!valid_location(r"\\server\share"));
        assert!(valid_option_version("1.2.3-beta"));assert!(!valid_option_version("--force"));
    }
    #[test]fn skipped_version_does_not_block_new_exact_candidate(){
        let p=package("winget","winget","user","Vendor.App","1").unwrap().identity;
        let mut policy=SourcePolicy{options:PackageOptions::default(),pinned:false,skipped:vec!["2".into()]};
        assert!(policy.validate(&p,"update",Some("2")).is_err());
        assert!(policy.validate(&p,"update",None).is_err());
        assert!(policy.validate(&p,"update",Some("3")).is_ok());
        let brew=package("brew","formula:homebrew/core","unknown","foo","1").unwrap().identity;
        assert!(policy.validate(&brew,"update",Some("3")).is_err());
        policy.pinned=true;assert!(policy.validate(&p,"update",Some("3")).is_err());
        assert!(policy.validate(&p,"uninstall",None).is_ok());
    }
    #[test]fn corrupt_journal_fails_closed(){
        let dir=runner::TempDir::new().unwrap();
        fs::write(dir.path().join(PENDING_FILE),b"{incomplete").unwrap();
        assert!(read_pending(dir.path()).is_err());
        assert!(clear_pending(dir.path(),"1").is_err());
    }
}

#[cfg(test)]mod verified_candidates_tests{
    use super::*;
    #[test]fn completion_requires_reviewed_target(){
        let p=package("flatpak","flathub","user","app/org.example.App/x86_64/stable","1").unwrap().identity;
        assert!(candidate_matches(&p,Some("2"),Some("2")));
        assert!(!candidate_matches(&p,Some("2"),Some("3")));
        assert!(!candidate_matches(&p,None,Some("2")));
        assert!(!candidate_matches(&p,Some("Unknown"),Some("2")));
    }
}
