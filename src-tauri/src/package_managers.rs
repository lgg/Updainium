//! Explicit local discovery, without executing a package manager or querying its catalog.
use serde::Serialize;
use tauri::Manager;
pub(crate) mod query;
pub(crate) mod process;
mod adapters;
#[cfg(target_os="linux")]
pub(crate) fn rpm_removal_protected(name:&str)->bool{adapters::rpm_protected(name)}
mod actions;
pub(crate) mod journal;
pub mod extension;
pub mod manual;
pub(crate) use journal::PendingReview;
pub(crate) fn require_native_idle(directory:&Path)->Result<(),String>{journal::require_idle(directory)}
pub(crate) fn native_action_active()->bool{actions::ACTION.try_lock().is_err()||crate::ordinary_process::active()}
pub(crate) fn guard_native_catalog_write(directory:&Path,next:&serde_json::Value)->Result<(),String>{journal::guard_catalog_write(directory,next)}
pub use actions::{NativeActionRequest,NativeActionResult};
pub use query::{query, ManagerQuery, QueryResult};
use std::{path::{Path, PathBuf}, ffi::OsString,collections::HashMap,sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,AtomicU64,Ordering}}};
static NEXT_QUERY:AtomicU64=AtomicU64::new(1);
struct ActiveQuery {manager:String,flag:Arc<AtomicBool>}
static QUERIES:OnceLock<Mutex<HashMap<String,ActiveQuery>>>=OnceLock::new();
fn queries()->&'static Mutex<HashMap<String,ActiveQuery>>{QUERIES.get_or_init(||Mutex::new(HashMap::new()))}
fn early_cancellations()->&'static Mutex<crate::request_registry::EarlyCancellation>{
    static EARLY:OnceLock<Mutex<crate::request_registry::EarlyCancellation>>=OnceLock::new();
    EARLY.get_or_init(Default::default)
}
struct QueryLease{id:String,flag:Arc<AtomicBool>}
impl Drop for QueryLease{
    fn drop(&mut self){
        if let Ok(mut active)=queries().lock(){
            if active.get(&self.id).is_some_and(|query|Arc::ptr_eq(&query.flag,&self.flag)){active.remove(&self.id);}
        }
    }
}

fn insert_active_query(active:&mut HashMap<String,ActiveQuery>,id:&str,manager:&str)->Result<Arc<AtomicBool>,String>{
    if id.is_empty()||id.len()>100||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid package query identifier.".into());}
    if active.len()>=4{return Err("Too many active package queries. Try again after a query completes.".into());}
    if active.contains_key(id){return Err("Package query identifier is already active.".into());}
    let flag=Arc::new(AtomicBool::new(false));
    active.insert(id.to_owned(),ActiveQuery{manager:manager.to_owned(),flag:flag.clone()});
    Ok(flag)
}
fn register_query(manager:&str,request_id:Option<String>)->Result<QueryLease,String>{
    let external=request_id.is_some();
    let id=request_id.unwrap_or_else(||format!("internal-{}",NEXT_QUERY.fetch_add(1,Ordering::Relaxed)));
    if external&&id.starts_with("internal-"){return Err("Reserved package query identifier.".into());}
    let flag={
        let mut active=queries().lock().map_err(|_|"Package query registry is unavailable.")?;
        if external{early_cancellations().lock().map_err(|_|"Cancellation registry unavailable.")?.check(&id)?;}
        insert_active_query(&mut active,&id,manager)?
    };
    Ok(QueryLease{id,flag})
}

fn cancel_disabled(active:&HashMap<String,ActiveQuery>,enabled:&[String]){
    for query in active.values(){
        if !enabled.iter().any(|id|id==&query.manager){query.flag.store(true,Ordering::Release);}
    }
}
pub(crate) fn cancel_disabled_queries(directory:&Path){
    // A settings read failure must not keep an integration running.
    let enabled=crate::external_store::enabled_managers(directory).unwrap_or_default();
    if let Ok(active)=queries().lock(){cancel_disabled(&active,&enabled);}
}

pub const CONTRACT_VERSION: u32 = 1;

pub(crate) fn is_manager_id(id:&str)->bool{adapters::contracts().contains_key(id)}
fn package_component(value:&str)->String{
    // Match encodeURIComponent for the ASCII native identity grammar.
    let mut result=String::new();
    for b in value.bytes(){
        if b.is_ascii_alphanumeric()||b"._-~".contains(&b){result.push(b as char);}
        else{use std::fmt::Write;let _=write!(result,"%{b:02X}");}
    }
    result
}
pub(crate) fn catalog_identity_key(identity:&serde_json::Value)->Option<String>{
    if !valid_package_identity(identity){return None;}
    let manager=identity["manager"].as_str()?;
    let insensitive=adapters::contracts().get(manager)?.identity.case_insensitive;
    let component=|key:&str|identity[key].as_str().map(|value|if insensitive{value.to_ascii_lowercase()}else{value.to_owned()});
    let id=component("id")?;let source=component("source")?;
    let mut key=format!("pkg://{manager}/{}?source={}&scope={}",package_component(&id),package_component(&source),package_component(identity["scope"].as_str()?));
    if let Some(variant)=identity["variant"].as_str(){key.push_str("&variant=");key.push_str(&package_component(variant));}
    Some(key)
}
/// Exact persisted package identity, independent of lifecycle authorization.
pub(crate) fn valid_catalog_binding(row:&serde_json::Value)->bool{
    let identity=&row["packageIdentity"];
    if !valid_package_identity(identity){return false;}
    let (Some(manager),Some(id),Some(source),Some(scope))=(identity["manager"].as_str(),identity["id"].as_str(),identity["source"].as_str(),identity["scope"].as_str())else{return false;};
    let mut expected=format!("pkg://{manager}/{}?source={}&scope={}",package_component(id),package_component(source),package_component(scope));
    if let Some(variant)=identity["variant"].as_str(){expected.push_str("&variant=");expected.push_str(&package_component(variant));}
    row["url"].as_str()==Some(expected.as_str())&&row["repo"].as_str()==Some(format!("{manager}/{id}").as_str())&&
        ["privateProvider","appIdentifier","portableDirectory","portableExecutable","installerDirectory","launchArguments","launchEnvironment","downloadPath","sha256","assetExtension","assetPattern","assetArchitecture","assetPatternMode"].iter().all(|key|row[*key].is_null())&&
        ["assetUrl","assetName"].iter().all(|key|row[*key].is_null()||row[*key].as_str()==Some(""))&&
        matches!(row.get("trackingOnly"),None|Some(serde_json::Value::Null)|Some(serde_json::Value::Bool(false)))
}
#[cfg(test)]
mod catalog_binding_tests{
    use super::*;
    use serde_json::json;
    #[test]fn exact_package_binding_is_required_for_native_checks_and_mutations(){
        let row=json!({"repo":"flatpak/org.example.App","url":"pkg://flatpak/org.example.App?source=flathub&scope=user&variant=x86_64%2Fstable","packageIdentity":{"manager":"flatpak","id":"org.example.App","source":"flathub","scope":"user","variant":"x86_64/stable"}});
        assert!(valid_catalog_binding(&row));
        for (key,value) in [("url",json!("pkg://flatpak/org.example.App?source=other&scope=user&variant=x86_64%2Fstable")),("repo",json!("other/app")),("assetUrl",json!("https://example.com/app")),("trackingOnly",json!(true)),("portableDirectory",json!("/apps")),("privateProvider",json!("github"))]{
            let mut bad=row.clone();bad[key]=value;assert!(!valid_catalog_binding(&bad),"{key}");
        }
        let mut delegated=row.clone();delegated["updateAuthority"]=json!("vendor");assert!(valid_catalog_binding(&delegated));assert!(crate::tracked_authority::native(&delegated).is_err());
    }
}

pub(crate) fn valid_package_identity(value:&serde_json::Value)->bool{
    if value.get("variant").is_some_and(|variant|!variant.is_string()){return false;}
    serde_json::from_value::<actions::Identity>(value.clone()).is_ok_and(|id|adapters::valid_identity(&id))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discovery {
    pub id: String,
    pub platform: String,
    pub platform_supported: bool,
    pub executable_found: bool,
    pub executable_name: Option<String>,
    pub capabilities: Vec<String>,
    pub operations: std::collections::BTreeMap<String,Vec<String>>,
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
    adapters::contracts().iter().map(|(id,manager)| {
        let supported = manager.platform == platform;
        let found = if supported {
            manager.executables.iter().find(|name| dirs.iter().any(|dir| dir.is_absolute() && check(&dir.join(name)))).cloned()
        } else { None };
        let capabilities=found.as_deref().map(|name|adapters::capabilities(id,name)).unwrap_or_default();
        let mut operations=if found.is_some(){manager.operations.clone()}else{Default::default()};
        if id=="scoop"&&found.as_deref()!=Some("scoop.ps1"){for kinds in operations.values_mut(){kinds.retain(|kind|kind!="update");}}
        Discovery { id:id.clone(), platform: manager.platform.clone(), platform_supported: supported, executable_found: found.is_some(), executable_name: found, capabilities, operations }
    }).collect()
}

pub fn require_enabled(directory:&Path,manager:&str)->Result<(),String>{
    if !is_manager_id(manager)||!crate::external_store::enabled_managers(directory)?.iter().any(|id|id==manager){return Err("Package manager is disabled on this device.".into());}
    Ok(())
}

pub(crate) fn duplicate_identity(left:&serde_json::Value,right:&serde_json::Value)->bool{
    let (Ok(a),Ok(b))=(serde_json::from_value::<actions::Identity>(left.clone()),serde_json::from_value::<actions::Identity>(right.clone()))else{return false;};
    actions::same_identity(&a,&b)
}
#[derive(Default)]
pub(crate) struct NativePackageObservation{
    pub(crate) version:Option<String>,
    pub(crate) revision:Option<String>,
}
#[derive(Default)]
pub(crate) struct NativeCheckBatch {
    inventories: HashMap<(String,bool),Result<QueryResult,String>>,
}
impl NativeCheckBatch {
    fn observe(&mut self,identity:&actions::Identity,updates:bool,deadline:std::time::Instant,repository:Option<&str>)->Result<NativePackageObservation,String>{
        if std::time::Instant::now()>=deadline{return Err("Check deadline exceeded.".into());}
        let contract=adapters::contracts().get(&identity.manager).ok_or("Unknown manager.")?;
        if !contract.queries.iter().any(|q|q==if updates{"updates"}else{"installed"}){return Err("Manager query unsupported.".into());}
        let key=(identity.manager.clone(),updates);
        let result=self.inventories.entry(key).or_insert_with(||query::query_until(&identity.manager,if updates{ManagerQuery::Updates}else{ManagerQuery::Installed},None,deadline));
        match result {
            Ok(inventory)=>{
                if let Some(repo)=repository{return Ok(NativePackageObservation{version:actions::observed(&query::rpm_repository_observation(inventory,&identity.id,repo,updates)?,identity)?,revision:None});}
                if contract.exact_query&&actions::needs_exact_observation(inventory,identity)?{
                    if std::time::Instant::now()>=deadline{return Err("Check deadline exceeded.".into());}
                    let exact=query::query_until(&identity.manager,ManagerQuery::Exact{id:identity.id.clone(),scope:identity.scope.clone(),updates},None,deadline)?;
                    Ok(NativePackageObservation{version:actions::observed_after_exact(inventory,&exact,identity)?,revision:actions::observed_revision(&exact,identity)?})
                }else{Ok(NativePackageObservation{version:actions::observed(inventory,identity)?,revision:actions::observed_revision(inventory,identity)?})}
            },
            Err(error)=>Err(error.clone()),
        }
    }
    pub(crate) fn check(&mut self,directory:&Path,value:&serde_json::Value,deadline:std::time::Instant,repository:Option<&str>)->Result<(NativePackageObservation,NativePackageObservation),String>{
        let identity=serde_json::from_value::<actions::Identity>(value.clone()).map_err(|_|"Invalid package identity.")?;
        if !adapters::valid_identity(&identity){return Err("Invalid package identity.".into());}
        require_enabled(directory,&identity.manager)?;
        let installed=self.observe(&identity,false,deadline,repository)?;
        let available=if installed.version.is_some(){self.observe(&identity,true,deadline,repository)?}else{NativePackageObservation::default()};
        require_enabled(directory,&identity.manager)?;
        if std::time::Instant::now()>=deadline{return Err("Check deadline exceeded.".into());}
        Ok((installed,available))
    }
}

pub fn discover() -> Vec<Discovery> {
    let platform = std::env::consts::OS;
    let dirs = directories(std::env::var_os("PATH"), platform);
    discover_with(platform, &dirs, is_candidate)
}

#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct AurReview {pub program:String,pub arguments:Vec<String>,pub candidate:String,pub installed:Option<String>}
fn aur_review_arguments(program:&str,id:&str)->Result<Vec<String>,String>{
    // Restrict the displayed command to a literal shell-safe package name.
    if id.is_empty()||id.len()>128||!id.as_bytes()[0].is_ascii_alphanumeric()||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b)){
        return Err("Invalid AUR package name.".into());
    }
    let flags:&[&str]=match program{
        "yay"=>&["-S","--aur","--diffmenu","--editmenu","--noanswerdiff","--noansweredit","--confirm"],
        "paru"=>&["-S","--aur","--review","--nouseask","--confirm"],
        _=>return Err("Unsupported AUR helper.".into()),
    };
    Ok(flags.iter().copied().chain(["--",id]).map(str::to_owned).collect())
}
fn aur_review_row(result:&QueryResult,id:&str,source:&str)->Result<Option<String>,String>{
    if result.truncated{return Err("AUR evidence is incomplete.".into());}
    let mut matching=result.packages.iter().filter(|row|row.id==id&&row.source.as_deref()==Some(source));
    let value=match matching.next(){Some(row)=>Some(row.version.clone().ok_or("Unknown package version.")?),None=>None};
    if matching.next().is_some(){return Err("AUR package identity is ambiguous.".into());}
    Ok(value)
}
fn aur_local_version(output:&str,id:&str)->Result<Option<String>,String>{
    let mut found=None;
    let mut seen=std::collections::HashSet::new();
    for line in output.lines().filter(|line|!line.trim().is_empty()){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.len()!=2||!fields[0].as_bytes().first().is_some_and(|b|b.is_ascii_alphanumeric())||!fields[0].bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@-".contains(&b))||fields[1].len()>256||fields[1].chars().any(char::is_control)||!seen.insert(fields[0]){
            return Err("Ambiguous Pacman local inventory.".into());
        }
        if seen.len()>10_000{return Err("Pacman local inventory exceeds the safety limit.".into());}
        if fields[0]==id{found=Some(fields[1].to_owned());}
    }
    Ok(found)
}
#[tauri::command]
pub async fn review_aur_package(app:tauri::AppHandle,id:String,request_id:Option<String>)->Result<AurReview,String>{
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    let lease=register_query("aur",request_id)?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=crate::request_registry::CancelOnDrop(flag.clone());
    tauri::async_runtime::spawn_blocking(move||{
        let _lease=lease;
        require_enabled(&directory,"aur")?;
        if std::env::consts::OS!="linux"{return Err("AUR review is supported on Linux only.".into());}
        let dirs=directories(std::env::var_os("PATH"),"linux");
        let program=["paru","yay"].into_iter().find(|name|query::find_executable(name,&dirs).is_ok()).ok_or("AUR helper is unavailable.")?;
        let arguments=aur_review_arguments(program,&id)?;
        let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
        let result=query::query_until("aur",ManagerQuery::Search{query:id.clone()},Some(&flag),deadline)?;
        let candidate=aur_review_row(&result,&id,"aur")?.ok_or("Exact AUR candidate is unavailable.")?;
        let installed=query::query_until("aur",ManagerQuery::Installed,Some(&flag),deadline)?;
        let installed=aur_review_row(&installed,&id,"foreign")?;
        // An official repository package in the local database must not be
        // offered as a fresh AUR installation just because it is not foreign.
        let pacman=query::find_executable("pacman",&dirs)?;
        let local=query::run(&pacman,&["-Q".into()],deadline,false,Some(&flag))?;
        let local_version=aur_local_version(&local,&id)?;
        if local_version!=installed{return Err("The installed package is not an unambiguous foreign package; review source ownership in Pacman.".into());}
        // Never start the helper or infer that a foreign package came from AUR.
        require_enabled(&directory,"aur")?;
        if flag.load(Ordering::Acquire){return Err("Package query cancelled.".into());}
        if std::time::Instant::now()>=deadline{return Err("Package query deadline exceeded.".into());}
        Ok(AurReview{program:program.into(),arguments,candidate,installed})
    }).await.map_err(|_|"AUR review failed.".to_owned())?
}
#[tauri::command]
pub async fn discover_package_managers() -> Result<Vec<Discovery>, String> {
    tauri::async_runtime::spawn_blocking(discover).await.map_err(|_| "Package manager discovery failed.".to_owned())
}

#[tauri::command]
pub async fn query_package_manager(app:tauri::AppHandle,manager: String, request: ManagerQuery, request_id:Option<String>) -> Result<QueryResult, String> {
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    // The blocking worker owns its registration until it actually settles,
    // even if the awaiting IPC request is dropped or the worker unwinds.
    let lease=register_query(&manager,request_id)?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=crate::request_registry::CancelOnDrop(flag.clone());
    tauri::async_runtime::spawn_blocking(move || {
        let _lease=lease;
        require_enabled(&directory,&manager)?;
        let result=query::query_with_cancel(&manager,request,Some(&flag))?;
        require_enabled(&directory,&manager)?;
        if flag.load(Ordering::Acquire){return Err("Package query cancelled.".into());}
        Ok(result)
    }).await.map_err(|_|"Package manager query failed.".to_owned())?
}
#[tauri::command]
pub async fn execute_package_action(app:tauri::AppHandle,request:NativeActionRequest,attempt_id:String)->Result<NativeActionResult,String>{
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let state=app.state::<crate::DownloadsState>();
        let transfer=state.transfer.try_lock().map_err(|_|"Another installer or cache operation is active.")?;
        actions::execute(&directory,request,&attempt_id,move||drop(transfer))
    });
    // Dropping the join handle does not stop the blocking worker or release its
    // mutation lock; it continues observing the original native process.
    match tokio::time::timeout(std::time::Duration::from_secs(120),worker).await{
        Ok(result)=>result.map_err(|_|"Native package operation worker failed.".to_owned())?,
        Err(_)=>Err("Native operation is still being supervised. Do not retry until the original manager and any installer have stopped; refresh recovery status.".into())
    }
}
#[tauri::command]
pub async fn pending_package_action(app:tauri::AppHandle)->Result<Option<PendingReview>,String>{
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    tauri::async_runtime::spawn_blocking(move||journal::read(&directory)).await.map_err(|_|"Native journal worker failed.".to_owned())?
}
#[tauri::command]
pub async fn acknowledge_package_action(app:tauri::AppHandle,token:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
    let state=app.state::<crate::DownloadsState>();
    let _transfer=state.transfer.try_lock().map_err(|_|"An installer is still active.")?;
    let _guard=actions::ACTION.try_lock().map_err(|_|"A native package operation is still active.")?;
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    let _settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
    // Explicit acknowledgment is not installation success. The next action
    // must independently refresh inventory and obtain a new review.
    journal::clear(&directory,&token)
    }).await.map_err(|_|"Native journal acknowledgement worker failed.".to_owned())?
}
#[tauri::command]
pub async fn finish_verified_package_action(app:tauri::AppHandle,token:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        // Completion changes history/journal only; it does not consume cache
        // or installer resources and must not wait on independent transfers.
        let _guard=actions::ACTION.try_lock().map_err(|_|"A native package operation is still active.")?;
        let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
        let _settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        journal::clear_verified(&directory,&token)
    }).await.map_err(|_|"Native completion worker failed.".to_owned())?
}
#[tauri::command]
pub fn cancel_package_query(request_id:String)->Result<bool,String>{
    if request_id.starts_with("internal-"){return Err("Reserved package query identifier.".into());}
    let active=queries().lock().map_err(|_|"Package query registry is unavailable.")?;
    early_cancellations().lock().map_err(|_|"Cancellation registry unavailable.")?.remember(&request_id)?;
    if let Some(query)=active.get(&request_id){query.flag.store(true,Ordering::Release);}
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aur_review_is_literal_and_never_uses_noninteractive_install(){
        for helper in ["paru","yay"]{
            let args=aur_review_arguments(helper,"foo-git").unwrap();
            assert!(args.contains(&"--confirm".to_string()));
            assert!(!args.contains(&"--noconfirm".to_string()));
            assert_eq!(args.last().map(String::as_str),Some("foo-git"));
        }
        for id in ["--force","foo;echo","foo bar","foo\nbar","$(id)","foo/bar"]{assert!(aur_review_arguments("yay",id).is_err());}
        assert!(aur_review_arguments("unknown","foo").is_err());
        assert_eq!(aur_local_version("foo 1:2.0-1\nbar 3-1","foo").unwrap(),Some("1:2.0-1".into()));
        assert_eq!(aur_local_version("bar 3-1","foo").unwrap(),None);
        assert!(aur_local_version("foo 1\nfoo 2","foo").is_err());
        assert!(aur_local_version("unexpected diagnostic here","foo").is_err());
    }
    #[test]
    fn shared_query_registration_bounds_aur_reviews_and_preserves_existing_owners(){
        let mut active=HashMap::new();
        let aur=insert_active_query(&mut active,"review-1","aur").unwrap();
        let winget=insert_active_query(&mut active,"query-2","winget").unwrap();
        assert!(insert_active_query(&mut active,"review-1","winget").is_err());
        assert!(Arc::ptr_eq(&aur,&active["review-1"].flag));
        assert!(insert_active_query(&mut active,"bad id","aur").is_err());
        insert_active_query(&mut active,"review-3","aur").unwrap();
        insert_active_query(&mut active,"query-4","apt").unwrap();
        assert!(insert_active_query(&mut active,"review-5","aur").is_err());
        cancel_disabled(&active,&["winget".into(),"apt".into()]);
        assert!(aur.load(Ordering::Acquire));
        assert!(active["review-3"].flag.load(Ordering::Acquire));
        assert!(!winget.load(Ordering::Acquire));
        // Cancellation does not release a worker's slot prematurely.
        assert!(insert_active_query(&mut active,"review-5","aur").is_err());
        active.remove("review-1");
        assert!(insert_active_query(&mut active,"review-5","aur").is_ok());
    }
    #[test]
    fn disabling_one_manager_cancels_only_its_active_queries(){
        let one=Arc::new(AtomicBool::new(false));
        let two=Arc::new(AtomicBool::new(false));
        let active=HashMap::from([("one".into(),ActiveQuery{manager:"winget".into(),flag:one.clone()}),("two".into(),ActiveQuery{manager:"scoop".into(),flag:two.clone()})]);
        cancel_disabled(&active,&["scoop".into()]);
        assert!(one.load(Ordering::Acquire));assert!(!two.load(Ordering::Acquire));
        cancel_disabled(&active,&[]);
        assert!(two.load(Ordering::Acquire));
    }
    #[test]
    fn query_registration_is_released_only_by_its_worker(){
        let id="fixture-query-lease".to_owned();
        let original=Arc::new(AtomicBool::new(false));
        let replacement=Arc::new(AtomicBool::new(false));
        queries().lock().unwrap().insert(id.clone(),ActiveQuery{manager:"winget".into(),flag:replacement.clone()});
        drop(QueryLease{id:id.clone(),flag:original});
        assert!(queries().lock().unwrap().contains_key(&id));
        drop(QueryLease{id:id.clone(),flag:replacement});
        assert!(!queries().lock().unwrap().contains_key(&id));
    }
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
        assert_eq!(rows.iter().find(|row| row.id == "dnf").unwrap().executable_name.as_deref(), Some("dnf5"));
        assert_eq!(rows.iter().find(|row| row.id == "aur").unwrap().executable_name.as_deref(), Some("yay"));
    }
}
