use super::*;
use std::sync::Mutex;
use std::time::Instant;
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Plan{pub identity:PackageIdentity,pub action:String,pub from:Option<String>,pub command:Vec<String>,pub token:String}
struct StoredPlan{plan:Plan,created:Instant}
#[derive(Default)]
pub struct PackageOperations{plan:Mutex<Option<StoredPlan>>,operation:Mutex<()>}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ResultState{pub outcome:&'static str,pub installed_version:Option<String>,pub message:&'static str}
fn operation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    match p.manager.as_str(){"flatpak"=>flatpak::mutation_args(p,action),"winget"=>winget::mutation_args(p,action),_=>Err("Native changes are unavailable for this adapter.".into())}
}
fn checked_source(dir:&Path,identity:&PackageIdentity,action:&str)->Result<(),String>{
    let text=crate::external_store::read_settings(dir)?.ok_or("Library unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&text).map_err(|_|"Invalid library.")?;
    let source=root["sources"].as_array().and_then(|sources|sources.iter().find(|s|
        serde_json::from_value::<PackageIdentity>(s["package"].clone()).ok().as_ref()==Some(identity)
    )).ok_or("Package is not tracked.")?;
    if action!="uninstall"&&(source["pinnedVersion"].as_str().is_some_and(|s|!s.is_empty())||
        source["skippedVersion"].as_str().is_some_and(|s|!s.is_empty())||source["skippedVersions"].as_array().is_some_and(|a|!a.is_empty())){
        return Err("Clear the package version policy explicitly before native changes.".into());
    }
    // A previous external installer must be reconciled before using another manager.
    if let Some(history)=root["operationHistory"].as_array(){
        let mut seen=std::collections::HashSet::new();
        if history.iter().rev().any(|entry|entry["operation"].as_str()!=Some("predownload")&&
            entry["sourceId"].as_str().is_some_and(|id|seen.insert(id))&&entry["outcome"].as_str()==Some("installer-opened")){
            return Err("Reconcile the unfinished external installer first.".into());
        }
    }
    Ok(())
}
fn observed(identity:&PackageIdentity,enabled:&[String])->Result<Option<String>,String>{
    if !enabled.iter().any(|id|id==&identity.manager){return Err("Package manager is disabled on this device.".into());}
    if identity.manager=="flatpak"&&std::env::consts::OS=="linux"{let exe=runner::find(&["flatpak"]).ok_or("Flatpak unavailable.")?;return flatpak::observed(&exe,identity);}
    Ok(inventory(&identity.manager,enabled)?.into_iter().find(|row|row.identity==*identity).map(|row|row.version))
}
fn plan_for(dir:&Path,identity:PackageIdentity,action:String)->Result<Plan,String>{
    checked_source(dir,&identity,&action)?;
    let command=operation_args(&identity,&action)?;
    let enabled=enabled_from_settings(dir)?;
    let from=observed(&identity,&enabled)?;
    if (action=="install"&&from.is_some())||(action!="install"&&from.is_none()){return Err("Package installation state does not match the requested action.".into());}
    if action=="install"{
        // WinGet export is partial; absence does not prove that installing won't affect an existing app.
        if identity.manager!="flatpak"{return Err("New WinGet installations require stronger installed identity detection.".into());}
        let exe=runner::find(&["flatpak"]).ok_or("Flatpak unavailable.")?;
        if !flatpak::search(&exe,&identity.id.to_ascii_lowercase())?.iter().any(|row|row.identity==identity){return Err("Exact package not found in the selected remote and scope.".into());}
    }
    // The token is an in-process one-time plan identifier, not a credential.
    let token=format!("{}-{}-{}",std::process::id(),crate::external_store::now_ms(),PLAN_SEQUENCE.fetch_add(1,std::sync::atomic::Ordering::Relaxed));
    Ok(Plan{identity,action,from,command,token})
}
static PLAN_SEQUENCE:std::sync::atomic::AtomicU64=std::sync::atomic::AtomicU64::new(1);
#[tauri::command]
pub async fn package_manager_plan(app:tauri::AppHandle,identity:PackageIdentity,action:String)->Result<Plan,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<PackageOperations>();
        let _guard=state.operation.try_lock().map_err(|_|"Another native package operation is active.")?;
        let plan=plan_for(&dir,identity,action)?;
        *state.plan.lock().map_err(|_|"Cannot store package plan.")?=Some(StoredPlan{plan:plan.clone(),created:Instant::now()});
        Ok(plan)
    }).await.map_err(|_|"Could not prepare package operation.")?
}
#[tauri::command]
pub async fn package_manager_apply(app:tauri::AppHandle,token:String)->Result<ResultState,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    tauri::async_runtime::spawn_blocking(move||{
        let state=app.state::<PackageOperations>();
        let _guard=state.operation.try_lock().map_err(|_|"Another native package operation is active.")?;
        let stored=state.plan.lock().map_err(|_|"Cannot read package plan.")?.take().ok_or("No pending native plan.")?;
        if stored.plan.token!=token||stored.created.elapsed()>Duration::from_secs(120){return Err("The native operation plan has expired or changed.".into());}
        let p=stored.plan;
        checked_source(&dir,&p.identity,&p.action)?;
        let enabled=enabled_from_settings(&dir)?;
        let from=observed(&p.identity,&enabled)?;
        if from!=p.from{return Err("Installed version changed. Review a new plan.".into());}
        let exe=match p.identity.manager.as_str(){"flatpak"=>runner::find(&["flatpak"]),"winget"=>runner::find(&["winget.exe"]),_=>None}.ok_or("Package manager executable is unavailable.")?;
        let args=operation_args(&p.identity,&p.action)?;
        // Failures after starting a mutating process are ambiguous until its installed state can be checked.
        let success=runner::mutate(&exe,&args);
        let after=observed(&p.identity,&enabled);
        match (success,after){
            (Ok(true),Ok(after))=>{
                let verified=match p.action.as_str(){
                    "install"=>after.is_some(),
                    "update"=>after.is_some()&&after!=from,
                    "uninstall"=>p.identity.manager=="flatpak"&&after.is_none(),
                    _=>false
                };
                Ok(ResultState{outcome:if verified{"completed"}else{"reconciliation-required"},installed_version:after,message:if verified{"Native operation verified."}else{"Native process exited, but the expected package state was not verified."}})
            }
            (_,after)=>Ok(ResultState{outcome:"reconciliation-required",installed_version:after.ok().flatten(),message:"Native operation did not return a verified result. Review installed state before retrying."})
        }
    }).await.map_err(|_|"Package operation task failed; inspect native state before retrying.")?
}
