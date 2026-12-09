pub(crate) mod runner;
pub mod operations;
pub mod extension;
mod winget;
mod scoop;
mod chocolatey;
mod brew;
mod flatpak;
mod snap;
mod apt;
mod dnf;
mod pacman;
mod aur;
pub use aur::ReviewCommand as AurReviewCommand;
mod macports;
use serde::{Deserialize,Serialize};
use std::{path::Path,time::Duration};
use tauri::Manager;

pub const CONTRACT_VERSION:u32=1;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq,Hash)]
#[serde(deny_unknown_fields)]
pub struct PackageIdentity{pub manager:String,pub source:String,pub scope:String,pub id:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct InstalledPackage{pub identity:PackageIdentity,pub version:String}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct ManagerInfo{pub id:String,pub name:String,pub available:bool,pub enabled:bool,pub inventory:bool,pub search:bool,pub update_check:bool,pub contract_version:u32,pub external:bool}
type InventoryFn=fn(&Path)->Result<Vec<InstalledPackage>,String>;
type SearchFn=fn(&Path,&str)->Result<Vec<InstalledPackage>,String>;
type ObserveFn=fn(&Path,&PackageIdentity)->Result<Option<String>,String>;
type UpdateFn=fn(&Path,&PackageIdentity)->Result<UpdateCheck,String>;
#[derive(Clone,Debug,Serialize,PartialEq,Eq)]
#[serde(rename_all="camelCase")]
pub struct UpdateCheck{pub state:&'static str,pub installed_version:Option<String>,pub candidate_version:Option<String>}
type MutationFn=fn(&PackageIdentity,&str)->Result<Vec<String>,String>;
pub struct Adapter{pub id:&'static str,pub name:&'static str,pub os:&'static str,pub executables:&'static [&'static str],pub inventory:Option<InventoryFn>,pub search:Option<SearchFn>,pub observe:Option<ObserveFn>,pub update_check:Option<UpdateFn>,pub mutation:Option<MutationFn>}
fn adapters()->Vec<Adapter>{vec![winget::ADAPTER,winget::STORE,scoop::ADAPTER,chocolatey::ADAPTER,brew::ADAPTER,flatpak::ADAPTER,snap::ADAPTER,apt::ADAPTER,dnf::ADAPTER,pacman::ADAPTER,aur::ADAPTER,macports::ADAPTER]}
fn adapter(manager:&str)->Result<Adapter,String>{
    adapters().into_iter().find(|a|a.id==manager&&a.os==std::env::consts::OS).ok_or_else(||"Package manager is not supported on this platform.".into())
}
fn active_adapter(manager:&str,enabled:&[String])->Result<(Adapter,std::path::PathBuf),String>{
    if !enabled.iter().any(|id|id==manager){return Err("Enable the package manager on this device first.".into());}
    let a=adapter(manager)?;
    let exe=runner::find(a.executables).ok_or("Package manager executable is unavailable.")?;
    Ok((a,exe))
}
fn validate_term(term:&str)->Result<String,String>{
    if runner::cancelled(){return Err("Package query cancelled.".into());}
    let term=term.trim().to_ascii_lowercase();
    if term.len()<2||term.len()>128||term.starts_with('-')||term.chars().any(char::is_control){return Err("Enter a search term of 2–128 bytes.".into());}
    Ok(term)
}
fn identity_key(p:&PackageIdentity)->(String,String,String,String){
    let windows=matches!(p.manager.as_str(),"winget"|"msstore"|"scoop"|"chocolatey");
    (p.manager.clone(),if windows{p.source.to_ascii_lowercase()}else{p.source.clone()},p.scope.clone(),if windows{p.id.to_ascii_lowercase()}else{p.id.clone()})
}
fn same_identity(a:&PackageIdentity,b:&PackageIdentity)->bool{identity_key(a)==identity_key(b)}
fn same_installation_slot(a:&PackageIdentity,b:&PackageIdentity)->bool{
    same_identity(a,b)||
        (a.manager==b.manager&&a.scope==b.scope&&matches!(a.manager.as_str(),"dnf"|"flatpak"|"snap")&&a.id==b.id)||
        (a.manager==b.manager&&a.scope==b.scope&&matches!(a.manager.as_str(),"chocolatey"|"scoop")&&a.id.eq_ignore_ascii_case(&b.id))||
        (matches!(a.manager.as_str(),"pacman"|"aur")&&matches!(b.manager.as_str(),"pacman"|"aur")&&a.scope=="system"&&b.scope=="system"&&a.id==b.id)||
        (matches!(a.manager.as_str(),"winget"|"msstore")&&a.manager==b.manager&&a.source==b.source&&a.id.eq_ignore_ascii_case(&b.id)&&(a.scope=="unknown"||b.scope=="unknown"))
}
fn normalize_rows(mut rows:Vec<InstalledPackage>,manager:&str,limit:usize)->Result<Vec<InstalledPackage>,String>{
    if rows.len()>limit{return Err("Package results exceed the limit; narrow the query.".into());}
    if rows.iter().any(|row|row.identity.manager!=manager||!valid_identity(&row.identity)||row.version.is_empty()||row.version.len()>256||row.version.chars().any(char::is_control)){return Err("Adapter returned an invalid package identity or version.".into());}
    rows.sort_by_cached_key(|row|identity_key(&row.identity));
    if rows.windows(2).any(|p|same_identity(&p[0].identity,&p[1].identity)&&p[0].version!=p[1].version){return Err("Package results contain conflicting versions.".into());}
    rows.dedup_by(|a,b|same_identity(&a.identity,&b.identity));
    Ok(rows)
}
pub fn search(manager:&str,enabled:&[String],term:&str)->Result<Vec<InstalledPackage>,String>{
    let term=validate_term(term)?;
    let (a,exe)=active_adapter(manager,enabled)?;
    let search=a.search.ok_or("Search is not available for this adapter.")?;
    normalize_rows(search(&exe,&term)?,manager,500)
}
pub fn search_at(dir:&Path,manager:&str,enabled:&[String],term:&str)->Result<Vec<InstalledPackage>,String>{
    if extension::valid_id(manager){extension::search(dir,enabled,manager,term)}else{search(manager,enabled,term)}
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct SearchResult{pub manager:String,pub items:Vec<InstalledPackage>,pub error:Option<String>}
const SEARCH_PARALLELISM:usize=3;
fn search_many_with(managers:&[String],enabled:&[String],query:impl Fn(&str)->Result<Vec<InstalledPackage>,String>+Sync)->Result<Vec<SearchResult>,String>{
    if managers.is_empty()||managers.len()>28{return Err("Select between one and twenty-eight package sources.".into());}
    let mut seen=std::collections::HashSet::new();
    if managers.iter().any(|id|!seen.insert(id)||!enabled.contains(id)){return Err("Search sources must be unique and enabled on this device.".into());}
    let flag=runner::cancel_flag().unwrap_or_else(||Arc::new(AtomicBool::new(false)));
    let mut results=Vec::with_capacity(managers.len());
    for batch in managers.chunks(SEARCH_PARALLELISM){
        std::thread::scope(|scope|{
            let workers:Vec<_>=batch.iter().map(|manager|{
                let query=&query;let flag=flag.clone();
                let worker=scope.spawn(move||runner::with_cancel(flag,||{
                    if runner::cancelled(){return Err("Package query cancelled.".into());}
                    query(manager)
                }));
                (manager,worker)
            }).collect();
            for (manager,worker) in workers{
                let outcome=worker.join().unwrap_or_else(|_|Err("Package source query failed.".into()));
                results.push(match outcome{
                    Ok(items)=>SearchResult{manager:manager.clone(),items,error:None},
                    Err(error)=>SearchResult{manager:manager.clone(),items:vec![],error:Some(error)}
                });
            }
        });
    }
    Ok(results)
}
pub fn search_many(managers:&[String],enabled:&[String],term:&str)->Result<Vec<SearchResult>,String>{
    search_many_with(managers,enabled,|manager|search(manager,enabled,term))
}
pub fn search_many_at(dir:&Path,managers:&[String],enabled:&[String],term:&str)->Result<Vec<SearchResult>,String>{
    search_many_with(managers,enabled,|manager|search_at(dir,manager,enabled,term))
}
#[tauri::command]
pub async fn package_manager_search_many(app:tauri::AppHandle,managers:Vec<String>,query:String,request_id:Option<String>)->Result<Vec<SearchResult>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    let ticket=match request_id{Some(id)=>Some(app.state::<SearchState>().begin(id)?),None=>None};
    tauri::async_runtime::spawn_blocking(move||{
        if let Some(ticket)=ticket{
            runner::with_cancel(ticket.flag.clone(),||search_many_at(&dir,&managers,&enabled,&query))
        }else{search_many_at(&dir,&managers,&enabled,&query)}
    }).await.map_err(|_|"Package search task failed.")?
}
use std::sync::{Arc,Mutex,atomic::{AtomicBool,Ordering}};
type SearchJobs=Arc<Mutex<std::collections::HashMap<String,Arc<AtomicBool>>>>;
#[derive(Default)]
pub struct SearchState(SearchJobs);
struct SearchTicket{jobs:SearchJobs,id:String,flag:Arc<AtomicBool>}
impl Drop for SearchTicket{
    fn drop(&mut self){if let Ok(mut jobs)=self.jobs.lock(){jobs.remove(&self.id);}}
}
impl SearchState{
    fn begin(&self,id:String)->Result<SearchTicket,String>{
        if id.len()!=36||!id.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'){return Err("Invalid search request identity.".into());}
        let mut jobs=self.0.lock().map_err(|_|"Cannot reserve package search.")?;
        if jobs.len()>=4||jobs.contains_key(&id){return Err("Another search with this ID is active, or the search limit was reached.".into());}
        let flag=Arc::new(AtomicBool::new(false));jobs.insert(id.clone(),flag.clone());
        Ok(SearchTicket{jobs:self.0.clone(),id,flag})
    }
    fn cancel(&self,id:&str)->Result<bool,String>{
        let jobs=self.0.lock().map_err(|_|"Cannot cancel package search.")?;
        if let Some(flag)=jobs.get(id){flag.store(true,Ordering::Release);Ok(true)}else{Ok(false)}
    }
}
#[tauri::command]
pub fn package_manager_search_cancel(request_id:String,state:tauri::State<'_,SearchState>)->Result<bool,String>{
    state.cancel(&request_id)
}
pub fn check_update(identity:&PackageIdentity,enabled:&[String])->Result<UpdateCheck,String>{
    if !valid_identity(identity){return Err("Invalid package identity.".into());}
    let (a,exe)=active_adapter(&identity.manager,enabled)?;
    let check=a.update_check.ok_or("Reliable update detection is unavailable for this adapter.")?;
    check(&exe,identity)
}
pub fn check_update_at(dir:&Path,identity:&PackageIdentity,enabled:&[String])->Result<UpdateCheck,String>{
    if extension::valid_id(&identity.manager){extension::check_update(dir,enabled,identity)}else{check_update(identity,enabled)}
}
#[tauri::command]
pub async fn package_manager_check_update(app:tauri::AppHandle,identity:PackageIdentity)->Result<UpdateCheck,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||check_update_at(&dir,&identity,&enabled)).await.map_err(|_|"Package update query failed.")?
}
#[tauri::command]
pub fn package_manager_actions(app:tauri::AppHandle,identity:PackageIdentity)->Result<Vec<String>,String>{
    if !valid_identity(&identity){return Err("Invalid package identity.".into());}
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    if operations::read_pending(&dir)?.is_some(){return Ok(vec![]);}
    let enabled=enabled_from_settings(&dir)?;
    if extension::valid_id(&identity.manager){return extension::actions(&dir,&enabled,&identity);}
    let Ok((a,_))=active_adapter(&identity.manager,&enabled) else{return Ok(vec![])};
    let mut actions=vec![];
    if a.update_check.is_some()&&(identity.manager!="aur"||identity.source=="foreign"){actions.push("check-update".to_owned());}
    if identity.manager=="aur"&&matches!(identity.source.as_str(),"aur"|"foreign"){actions.push("review-manual".to_owned());}
    if let Some(mutation)=a.mutation.filter(|_|operations::mutation_environment_available(&identity)){
        actions.extend(["install","update","uninstall"].into_iter().filter(|action|mutation(&identity,action).is_ok()&&(*action!="install"||a.search.is_some()&&a.observe.is_some())).map(str::to_owned));
    }
    Ok(actions)
}
fn atom(s:&str)->bool{!s.is_empty()&&s.len()<=256&&s.as_bytes()[0].is_ascii_alphanumeric()&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+:/@".contains(&b))&&!s.contains("..")&&!s.contains("://")}
pub fn valid_identity(p:&PackageIdentity)->bool{
    (adapters().iter().any(|a|a.id==p.manager)||extension::valid_id(&p.manager))&&atom(&p.source)&&atom(&p.id)&&matches!(p.scope.as_str(),"user"|"system"|"unknown")
}
pub fn package(manager:&str,source:&str,scope:&str,id:&str,version:&str)->Option<InstalledPackage>{
    let identity=PackageIdentity{manager:manager.into(),source:source.into(),scope:scope.into(),id:id.into()};
    if !valid_identity(&identity)||version.is_empty()||version.len()>256||version.chars().any(char::is_control){return None;}
    Some(InstalledPackage{identity,version:version.into()})
}
fn args(items:&[&str])->Vec<String>{items.iter().map(|s|s.to_string()).collect()}
fn query(exe:&Path,items:&[&str])->Result<String,String>{runner::run(exe,&args(items),Duration::from_secs(60))}
pub fn enabled_from_settings(dir:&Path)->Result<Vec<String>,String>{
    let Some(text)=crate::external_store::read_settings(dir)? else{return Ok(vec![])};
    let root:serde_json::Value=serde_json::from_str(&text).map_err(|_|"Invalid settings.")?;
    Ok(root["plugins"]["packageManagers"]["enabled"].as_array().into_iter().flatten().filter_map(|v|v.as_str().map(str::to_owned)).collect())
}
pub fn discover(enabled:&[String])->Vec<ManagerInfo>{
    adapters().into_iter().filter(|a|a.os==std::env::consts::OS).map(|a|ManagerInfo{id:a.id.into(),name:a.name.into(),available:runner::find(a.executables).is_some(),enabled:enabled.iter().any(|id|id==a.id),inventory:a.inventory.is_some(),search:a.search.is_some(),update_check:a.update_check.is_some(),contract_version:CONTRACT_VERSION,external:false}).collect()
}
pub fn discover_at(dir:&Path,enabled:&[String])->Result<Vec<ManagerInfo>,String>{
    let mut managers=discover(enabled);managers.extend(extension::discover(dir,enabled)?);Ok(managers)
}
pub fn inventory(manager:&str,enabled:&[String])->Result<Vec<InstalledPackage>,String>{
    let (adapter,exe)=active_adapter(manager,enabled)?;
    let list=adapter.inventory.ok_or("Reliable inventory is not implemented for this manager.")?;
    normalize_rows(list(&exe)?,manager,20_000)
}
pub fn inventory_at(dir:&Path,manager:&str,enabled:&[String])->Result<Vec<InstalledPackage>,String>{
    if extension::valid_id(manager){extension::inventory(dir,enabled,manager)}else{inventory(manager,enabled)}
}
pub fn observed_at(dir:&Path,p:&PackageIdentity,enabled:&[String])->Result<Option<String>,String>{
    if !valid_identity(p){return Err("Invalid package identity.".into());}
    if extension::valid_id(&p.manager){
        return extension::inventory(dir,enabled,&p.manager)?.into_iter().find(|row|row.identity==*p).map(|row|Some(row.version)).ok_or("Installed state is unknown in the external inventory.".into());
    }
    operations::observed(p,enabled)
}
pub fn manager_version(manager:&str,enabled:&[String])->Result<String,String>{
    let (_,exe)=active_adapter(manager,enabled)?;
    let argument=if matches!(manager,"snap"|"macports"){"version"}else{"--version"};
    let output=runner::run(&exe,&args(&[argument]),Duration::from_secs(15))?;
    parse_manager_version(&output)
}
pub fn manager_version_at(dir:&Path,manager:&str,enabled:&[String])->Result<String,String>{
    if extension::valid_id(manager){extension::version(dir,enabled,manager)}else{manager_version(manager,enabled)}
}
fn parse_manager_version(output:&str)->Result<String,String>{
    // Return only a bounded version token, not environment paths or arbitrary diagnostics.
    for token in output.lines().take(6).flat_map(|line|line.split_whitespace()){
        let token=token.trim_matches(|c:char|matches!(c,'('|')'|'['|']'|','|';'));
        let number=token.strip_prefix('v').unwrap_or(token);
        if number.len()<=80&&number.as_bytes().first().is_some_and(u8::is_ascii_digit)&&number.contains('.')&&
            number.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b)){
            return Ok(token.to_owned());
        }
    }
    Err("Manager version could not be established.".into())
}
#[tauri::command]
pub async fn package_manager_version(app:tauri::AppHandle,manager:String)->Result<String,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||manager_version_at(&dir,&manager,&enabled)).await.map_err(|_|"Manager version query failed.")?
}
#[tauri::command]
pub fn package_manager_discover(app:tauri::AppHandle)->Result<Vec<ManagerInfo>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    discover_at(&dir,&enabled_from_settings(&dir)?)
}
#[tauri::command]
pub async fn package_manager_inventory(app:tauri::AppHandle,manager:String)->Result<Vec<InstalledPackage>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||inventory_at(&dir,&manager,&enabled)).await.map_err(|_|"Package inventory task failed.")?
}
#[tauri::command]
pub async fn package_manager_installed(app:tauri::AppHandle,identity:PackageIdentity)->Result<Option<String>,String>{
    if !valid_identity(&identity){return Err("Invalid package identity.".into());}
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||observed_at(&dir,&identity,&enabled)).await.map_err(|_|"Package observation failed.")?
}
fn compatible_native_migration(old:&PackageIdentity,target:&PackageIdentity)->bool{
    if !valid_identity(old)||!valid_identity(target)||same_identity(old,target){return false;}
    if matches!(old.manager.as_str(),"winget"|"msstore"){
        return old.manager==target.manager&&old.source==target.source&&old.id.eq_ignore_ascii_case(&target.id)&&old.scope=="unknown"&&matches!(target.scope.as_str(),"user"|"system");
    }
    old.manager=="dnf"&&target.manager=="dnf"&&old.scope=="system"&&target.scope=="system"&&old.id==target.id&&
        ((old.source=="rpmdb"&&target.source.starts_with("repo:"))||(target.source=="rpmdb"&&old.source.starts_with("repo:")))
}
#[tauri::command]
pub async fn package_manager_aur_review(app:tauri::AppHandle,identity:PackageIdentity)->Result<AurReviewCommand,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        if !valid_identity(&identity)||identity.manager!="aur"{return Err("Invalid AUR review request.".into());}
        if operations::read_pending(&dir)?.is_some(){return Err("Resolve the pending native operation before reviewing an external command.".into());}
        let enabled=enabled_from_settings(&dir)?;
        let (_,exe)=active_adapter("aur",&enabled)?;
        aur::review(&exe,&identity)
    }).await.map_err(|_|"AUR review query failed.")?
}
#[tauri::command]
pub async fn package_manager_resolve_scope(app:tauri::AppHandle,identity:PackageIdentity)->Result<Option<String>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        if !valid_identity(&identity)||!matches!(identity.manager.as_str(),"winget"|"msstore"){return Err("Invalid scope resolution request.".into());}
        let enabled=enabled_from_settings(&dir)?;
        let (_,exe)=active_adapter(&identity.manager,&enabled)?;
        winget::verified_scope(&exe,&identity)
    }).await.map_err(|_|"Native scope resolution failed.")?
}
#[tauri::command]
pub async fn package_manager_migration_preview(app:tauri::AppHandle,source_id:String,identity:PackageIdentity)->Result<Option<String>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        if !valid_identity(&identity){return Ok(None);}
        if operations::read_pending(&dir)?.is_some(){return Err("Resolve the pending native operation before changing tracking.".into());}
        let text=crate::external_store::read_settings(&dir)?.ok_or("Library unavailable.")?;
        let root:serde_json::Value=serde_json::from_str(&text).map_err(|_|"Invalid library.")?;
        let sources=root["sources"].as_array().ok_or("Invalid library sources.")?;
        let mut matches=sources.iter().filter(|source|source["id"].as_str()==Some(source_id.as_str()));
        let source=matches.next().ok_or("Source no longer exists.")?;
        if matches.next().is_some(){return Err("Ambiguous source identity.".into());}
        if let Ok(old)=serde_json::from_value::<PackageIdentity>(source["package"].clone()){
            if !compatible_native_migration(&old,&identity){return Ok(None);}
            if sources.iter().any(|other|other["id"].as_str()!=Some(source_id.as_str())&&serde_json::from_value::<PackageIdentity>(other["package"].clone()).ok().is_some_and(|p|same_installation_slot(&p,&identity))){return Ok(None);}
            let enabled=enabled_from_settings(&dir)?;
            if matches!(old.manager.as_str(),"winget"|"msstore"){
                let (_,exe)=active_adapter(&old.manager,&enabled)?;
                if winget::verified_scope(&exe,&old)?.as_deref()!=Some(identity.scope.as_str()){return Ok(None);}
            }
            let old_version=observed_at(&dir,&old,&enabled)?;
            let target_version=observed_at(&dir,&identity,&enabled)?;
            return Ok(target_version.filter(|v|old_version.as_ref()==Some(v)));
        }
        if std::env::consts::OS!="linux"||identity.scope!="system"||!source["package"].is_null()||!source["privateProvider"].is_null()||!source["portableDirectory"].is_null()||source["managedPortable"].as_bool()==Some(true)||source["installedVersionSource"].as_str()==Some("manual")||
            ["launchArguments","launchEnvironment","pinnedVersion","skippedVersion"].iter().any(|key|source[*key].as_str().is_some_and(|s|!s.is_empty()))||
            source["skippedVersions"].as_array().is_some_and(|a|!a.is_empty()){return Ok(None);}
        if sources.iter().any(|source|serde_json::from_value::<PackageIdentity>(source["package"].clone()).ok().is_some_and(|p|same_identity(&p,&identity))){return Ok(None);}
        let Some(identifier)=source["appIdentifier"].as_str() else{return Ok(None);};
        let enabled=enabled_from_settings(&dir)?;
        let _=active_adapter(&identity.manager,&enabled)?;
        match (identity.manager.as_str(),identity.source.as_str()){
            ("apt","dpkg") if identifier==identity.id=>{
                let native=observed_at(&dir,&identity,&enabled)?;
                let direct=crate::get_installed_app_version(identifier.to_owned())?;
                Ok(native.filter(|v|direct.as_ref()==Some(v)))
            }
            ("dnf","rpmdb")=>dnf::migration_version(&identity,identifier),
            _=>Ok(None)
        }
    }).await.map_err(|_|"Migration observation failed.")?
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn search_request_cancellation_is_scoped(){
        let state=SearchState::default();let a="00000000-0000-0000-0000-000000000001".to_owned();let b="00000000-0000-0000-0000-000000000002".to_owned();
        let first=state.begin(a.clone()).unwrap();let second=state.begin(b.clone()).unwrap();
        assert!(state.begin(a.clone()).is_err());assert!(state.cancel(&a).unwrap());
        assert!(runner::with_cancel(first.flag.clone(),runner::cancelled));
        assert!(!runner::with_cancel(second.flag.clone(),runner::cancelled));
        assert!(!runner::cancelled());drop(first);assert!(!state.cancel(&a).unwrap());
    }
    #[test]fn multi_source_queries_preserve_success_and_do_not_query_disabled_sources(){
        let selected=vec!["apt".to_owned(),"dnf".to_owned()];
        let called=Mutex::new(Vec::new());
        let results=search_many_with(&selected,&selected,|id|{
            called.lock().unwrap().push(id.to_owned());
            if id=="dnf"{return Err("fixture unavailable".into());}
            Ok(vec![package("apt","dpkg","system","example","1").unwrap()])
        }).unwrap();
        let mut called=called.into_inner().unwrap();called.sort();
        assert_eq!(called,selected);
        assert_eq!(results[0].items.len(),1);
        assert_eq!(results[1].error.as_deref(),Some("fixture unavailable"));
        assert!(search_many_with(&selected,&selected[..1],|_|panic!("disabled source executed")).is_err());
    }
    #[test]fn selected_search_is_bounded_and_preserves_input_order(){
        let ids=(0..8).map(|i|format!("source-{i}")).collect::<Vec<_>>();
        let active=std::sync::atomic::AtomicUsize::new(0);
        let peak=std::sync::atomic::AtomicUsize::new(0);
        let result=search_many_with(&ids,&ids,|_|{
            let count=active.fetch_add(1,Ordering::SeqCst)+1;
            peak.fetch_max(count,Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(10));
            active.fetch_sub(1,Ordering::SeqCst);
            Ok(vec![])
        }).unwrap();
        assert!(peak.load(Ordering::SeqCst)<=SEARCH_PARALLELISM);
        assert_eq!(result.into_iter().map(|row|row.manager).collect::<Vec<_>>(),ids);
        let cancelled=runner::with_cancel(Arc::new(AtomicBool::new(true)),||search_many_with(&ids,&ids,|_|panic!("cancelled source executed"))).unwrap();
        assert!(cancelled.iter().all(|row|row.error.as_deref()==Some("Package query cancelled.")));
    }
    #[test]fn case_insensitive_windows_identity_preserves_scope(){
        let a=package("winget","winget","user","Vendor.App","1").unwrap();
        let b=package("winget","winget","user","vendor.app","1").unwrap();
        assert_eq!(normalize_rows(vec![a.clone(),b.clone()],"winget",10).unwrap().len(),1);
        assert!(normalize_rows(vec![a.clone(),InstalledPackage{version:"2".into(),..b.clone()}],"winget",10).is_err());
        assert_ne!(identity_key(&a.identity),identity_key(&PackageIdentity{scope:"system".into(),..b.identity}));
    }
    #[test]fn only_verified_native_alias_transitions_are_eligible(){
        let old=package("winget","winget","unknown","Vendor.App","1").unwrap().identity;
        let scoped=PackageIdentity{scope:"user".into(),..old.clone()};
        assert!(compatible_native_migration(&old,&scoped));
        assert!(!compatible_native_migration(&scoped,&old));
        assert!(!compatible_native_migration(&old,&PackageIdentity{source:"other".into(),..scoped}));
        let local=package("dnf","rpmdb","system","foo.x86_64","0:1-1").unwrap().identity;
        let repo=PackageIdentity{source:"repo:updates".into(),..local.clone()};
        assert!(compatible_native_migration(&local,&repo));
        assert!(!compatible_native_migration(&repo,&PackageIdentity{source:"repo:other".into(),..repo.clone()}));
    }
    #[test]fn registry_is_unique(){let a=adapters();let ids:std::collections::HashSet<_>=a.iter().map(|a|a.id).collect();assert_eq!(ids.len(),12);assert_eq!(a.len(),12);}
    #[test]fn identifiers_reject_command_arguments_and_urls(){for id in ["-x","foo bar","x;cmd","https://u@h/x?token=secret","../foo"]{assert!(package("apt","dpkg","system",id,"1").is_none());}assert!(package("apt","dpkg","system","libc6:amd64","2:1.0").is_some());}
    #[test]fn local_manager_version_is_bounded_and_does_not_expose_diagnostics(){
        assert_eq!(parse_manager_version("Homebrew 4.5.0\nhttps://private").unwrap(),"4.5.0");
        assert!(parse_manager_version("C:\\private\\app\nunknown").is_err());
        assert!(manager_version("apt",&[]).is_err());
    }
    #[test]fn disabled_inventory_does_not_execute(){assert!(inventory("apt",&[]).unwrap_err().contains("Enable"));}
    #[test]fn multi_search_rejects_disabled_or_duplicate_sources(){
        assert!(search_many(&["apt".into()],&[],"foo").is_err());
        assert!(search_many(&["apt".into(),"apt".into()],&["apt".into()],"foo").is_err());
        let rows=search_many(&["apt".into(),"brew".into()],&["apt".into(),"brew".into()],"--help").unwrap();
        assert_eq!(rows.len(),2);assert!(rows.iter().all(|r|r.items.is_empty()&&r.error.is_some()));
    }
}

pub use operations::PackageOperations;
#[tauri::command]
pub async fn package_manager_search(app:tauri::AppHandle,manager:String,query:String)->Result<Vec<InstalledPackage>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||search_at(&dir,&manager,&enabled,&query)).await.map_err(|_|"Package search task failed.")?
}

#[cfg(test)]
mod installation_slot_regressions {
    use super::*;
    #[test]
    fn conflicting_source_aliases_do_not_bypass_operation_policy() {
        for (manager,first,second,id,scope) in [
            ("dnf","rpmdb","repo:updates","demo.x86_64","system"),
            ("flatpak","flathub","other","org.demo.App","user"),
            ("snap","stable","edge","demo","system"),
            ("scoop","main","extras","Demo","user"),
            ("chocolatey","local","community","Demo","system"),
        ] {
            let a=PackageIdentity{manager:manager.into(),source:first.into(),id:id.into(),scope:scope.into()};
            let b=PackageIdentity{source:second.into(),..a.clone()};
            assert!(same_installation_slot(&a,&b));
            assert!(!same_installation_slot(&a,&PackageIdentity{scope:if scope=="user"{"system".into()}else{"user".into()},..b}));
        }
    }
}
