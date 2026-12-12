//! Explicit, device-local startup inventory and verified mutations.
use serde::{Deserialize,Serialize};
use std::{path::{Path,PathBuf},sync::{OnceLock,atomic::{AtomicBool,Ordering}},time::{Instant,Duration}};
mod xdg;
pub(crate) fn xdg_user_root(create:bool)->Result<PathBuf,String>{xdg::writable_user_root(create)}
pub(crate) fn xdg_owned_file(path:&Path)->bool{xdg::user_owned(path)}
mod systemd;
mod openrc;
mod windows;
mod windows_services;
mod macos;
pub(crate) mod history;
const CONTRACT_VERSION:u32=1;
const MAX_ROWS:usize=4096;
const TIMEOUT:Duration=Duration::from_secs(30);
#[derive(Debug,Clone,PartialEq,Eq,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct Entry {
    pub adapter:String,pub id:String,pub name:String,pub scope:String,pub kind:String,pub trigger:String,
    pub configured:String,pub runtime:String,pub target:Option<String>,pub revision:Option<String>,
    pub can_toggle:bool,pub can_review:bool,pub limitation:Option<String>,
    #[serde(default)] pub runtime_actions:Vec<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub tracked_source_id:Option<String>,
    #[serde(default,skip_serializing_if="Option::is_none")] pub tracked_source_name:Option<String>,
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct AdapterResult {pub adapter:String,pub entries:Vec<Entry>,pub complete:bool,pub error:Option<String>}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Inventory {pub contract_version:u32,pub adapters:Vec<AdapterResult>,pub cancelled:bool}
pub struct Context<'a>{deadline:Instant,cancel:&'a AtomicBool,dispatch:Option<&'a dyn Fn()->Result<(),String>>}
impl Context<'_>{
    fn check(&self)->Result<(),String>{
        if self.cancel.load(Ordering::Acquire){return Err("Inventory cancelled.".into());}
        if Instant::now()>=self.deadline{return Err("Inventory time budget exceeded.".into());}
        Ok(())
    }
    fn mutation_boundary(&self)->Result<(),String>{
        self.check()?;
        self.dispatch.ok_or("Mutation journal is unavailable.")?()
    }
    fn command(&self,executable:&Path,args:&[&str])->Result<String,String>{
        self.check()?;
        if !executable.is_absolute()||!executable.is_file(){return Err("Native executable unavailable.".into());}
        crate::package_managers::query::run(executable,&args.iter().map(|s|s.to_string()).collect::<Vec<_>>(),self.deadline,false,Some(self.cancel))
    }
}
type Scan=fn(&Context<'_>)->Result<(Vec<Entry>,bool),String>;
type Toggle=fn(&Context<'_>,&str,&str,bool)->Result<Entry,String>;
type Review=fn(&Context<'_>,&str)->Result<Entry,String>;
type RuntimeAction=fn(&Context<'_>,&str,&str,&str,&str)->Result<Entry,String>;
struct Adapter {id:&'static str,platform:&'static str,scan:Scan,toggle:Option<Toggle>,review:Option<Review>,runtime:Option<RuntimeAction>,diagnostic:bool,association_prefix:Option<&'static str>}
const ADAPTERS:&[Adapter]=&[
    Adapter{id:"xdg",platform:"linux",scan:xdg::scan,toggle:Some(xdg::toggle),review:None,runtime:None,diagnostic:false,association_prefix:Some("Updainium-")},
    Adapter{id:"systemd-user",platform:"linux",scan:systemd::user,toggle:Some(systemd::toggle),review:Some(systemd::review),runtime:Some(systemd::runtime_action),diagnostic:false,association_prefix:None},
    Adapter{id:"systemd-system",platform:"linux",scan:systemd::system,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"openrc",platform:"linux",scan:openrc::scan,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"windows-startup-folder",platform:"windows",scan:windows::folders,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:Some("user/Updainium-")},
    Adapter{id:"windows-registry",platform:"windows",scan:windows::registry,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"windows-tasks",platform:"windows",scan:windows::tasks,toggle:Some(windows::toggle_task),review:Some(windows::review_task),runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"windows-services",platform:"windows",scan:windows_services::scan,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"macos-launchagents",platform:"macos",scan:macos::agents,toggle:Some(macos::toggle_agent),review:Some(macos::review_agent),runtime:None,diagnostic:false,association_prefix:Some("user/com.updainium.managed.")},
    Adapter{id:"macos-launchdaemons",platform:"macos",scan:macos::daemons,toggle:None,review:None,runtime:None,diagnostic:false,association_prefix:None},
    Adapter{id:"windows-packaged-startup",platform:"windows",scan:windows::packaged,toggle:None,review:None,runtime:None,diagnostic:true,association_prefix:None},
    Adapter{id:"macos-background-items",platform:"macos",scan:macos::background_items,toggle:None,review:None,runtime:None,diagnostic:true,association_prefix:None},
];
static ACTIVE:OnceLock<crate::request_registry::SingleRequestRegistry>=OnceLock::new();
fn active()->&'static crate::request_registry::SingleRequestRegistry{ACTIVE.get_or_init(Default::default)}
pub(crate) fn internal_operation_active()->bool{active().internal_active()}
pub(super) fn clean(value:&str)->bool{!value.is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control)}
fn managed_reserved(adapter:&Adapter,id:&str)->bool{
    let Some(prefix)=adapter.association_prefix else{return false;};
    let normalized=id.to_ascii_lowercase();let prefix=prefix.to_ascii_lowercase();
    let Some(tail)=normalized.strip_prefix(&prefix)else{return false;};
    let token=tail.strip_suffix(".desktop").or_else(||tail.strip_suffix(".lnk")).unwrap_or(tail);
    token.len()==24&&token.bytes().all(|b|b.is_ascii_hexdigit())
}
fn require_native_mutation(adapter:&Adapter,id:&str)->Result<(),String>{
    if managed_reserved(adapter,id){return Err("Managed login entries must be changed through the tracked application shortcut controls.".into());}Ok(())
}
fn valid_entry_identity(row:&Entry,adapter:&str)->bool{
    row.adapter==adapter&&clean(&row.id)&&clean(&row.name)&&clean(&row.scope)&&clean(&row.kind)&&clean(&row.trigger)&&clean(&row.configured)&&clean(&row.runtime)
}
fn identity_key(adapter:&str,id:&str)->String{
    if adapter.starts_with("windows-"){id.to_lowercase()}else{id.to_owned()}
}
fn normalize_entries(entries:&mut Vec<Entry>,adapter:&str)->bool{
    let mut counts=std::collections::HashMap::new();
    for row in entries.iter(){*counts.entry(identity_key(adapter,&row.id)).or_insert(0usize)+=1;}
    let before=entries.len();
    entries.retain(|row|valid_entry_identity(row,adapter)&&counts.get(&identity_key(adapter,&row.id))==Some(&1));
    let complete=entries.len()==before&&entries.len()<=MAX_ROWS;
    entries.truncate(MAX_ROWS);
    complete
}
fn checked_response(row:Entry,adapter:&Adapter,id:&str)->Result<Entry,String>{
    if !valid_entry_identity(&row,adapter.id)||row.id!=id||
        (row.can_toggle||!row.runtime_actions.is_empty())&&!row.revision.as_deref().is_some_and(|r|r.len()==64&&r.bytes().all(|b|b.is_ascii_hexdigit()))||
        row.can_toggle&&adapter.toggle.is_none()||row.can_review&&adapter.review.is_none()||!row.runtime_actions.is_empty()&&adapter.runtime.is_none(){
        return Err("Native response does not match the reviewed startup entry; scan again.".into());
    }
    Ok(row)
}
fn scan_inventory(cancel:&AtomicBool,app:Option<&tauri::AppHandle>,include_diagnostics:bool)->Inventory{
    let ctx=Context{deadline:Instant::now()+TIMEOUT,cancel,dispatch:None};
    let mut adapters=Vec::new();
    for a in ADAPTERS.iter().filter(|a|a.platform==std::env::consts::OS&&(!a.diagnostic||include_diagnostics)){
        let diagnostic_ctx=Context{deadline:Instant::now()+Duration::from_secs(15),cancel,dispatch:None};
        let ctx=if a.diagnostic{&diagnostic_ctx}else{&ctx};
        let result=ctx.check().and_then(|_|(a.scan)(ctx));
        let result=match result{
            Ok((mut entries,complete))=>{
                let valid=normalize_entries(&mut entries,a.id);
                let mut complete=complete&&valid;
                let mut error=if complete{None}else{Some("Startup evidence is incomplete, ambiguous or exceeds its bound.".into())};
                if let (Some(app),Some(prefix))=(app.filter(|_|complete),a.association_prefix){
                    let candidates=entries.iter().filter(|row|row.scope=="user"&&row.id.starts_with(prefix)).map(|row|row.id.clone()).collect();
                    match crate::shortcuts::startup_associations(app,&candidates,||ctx.check()){
                        Ok(mut links)=>for row in &mut entries{if let Some((id,name,outcome))=links.remove(&row.id){row.tracked_source_id=Some(id);row.tracked_source_name=Some(name);if outcome.is_some(){row.limitation=outcome;}}},
                        Err(reason)=>{complete=false;error=Some(reason);}
                    }
                }
                complete=complete&&ctx.check().is_ok();
                if !complete&&error.is_none(){error=Some("Startup observation exceeded its deadline or was cancelled.".into());}
                for row in &mut entries{
                    if !complete||a.toggle.is_none(){row.can_toggle=false;}
                    if !complete||a.review.is_none(){row.can_review=false;}
                    if !complete||a.runtime.is_none(){row.runtime_actions.clear();}
                    if managed_reserved(a,&row.id){row.can_toggle=false;row.can_review=false;row.runtime_actions.clear();let hint="Managed login entries must be changed through the tracked application shortcut controls; native approval is separate.";row.limitation=Some(match row.limitation.take(){Some(outcome)=>format!("{hint} {outcome}"),None=>hint.into()});}
                }
                AdapterResult{adapter:a.id.into(),entries,complete,error}
            },
            Err(error)=>AdapterResult{adapter:a.id.into(),entries:vec![],complete:false,error:Some(error)}
        };
        adapters.push(result);
    }
    // A native scan is still useful for reconciliation when its local history
    // is unreadable, but it must never advertise an actionable mutation.
    if let Some(app)=app.filter(|_|!cancel.load(Ordering::Acquire)){
        use tauri::Manager;
        let history=app.path().app_config_dir().map_err(|_|"Startup history directory unavailable.".to_owned()).and_then(|dir|history::read(&dir));
        for result in &mut adapters{
            for row in &mut result.entries{
                if !row.can_toggle&&!row.can_review&&row.runtime_actions.is_empty(){continue;}
                let reason=match &history{
                    Ok(rows) if history::pending_for(rows,&row.adapter,&row.id)=>Some("A previous operation needs reconciliation. Inspect native state and acknowledge its history before retrying."),
                    Err(_)=>Some("Local startup history is unavailable; native changes are blocked until it can be reviewed."),
                    _=>None,
                };
                if let Some(reason)=reason{
                    row.can_toggle=false;row.can_review=false;row.runtime_actions.clear();row.revision=None;
                    row.limitation=Some(reason.into());
                }
            }
        }
    }
    let cancelled=cancel.load(Ordering::Acquire);
    if cancelled{for result in &mut adapters{result.complete=false;for row in &mut result.entries{row.can_toggle=false;row.can_review=false;row.runtime_actions.clear();}}}
    Inventory{contract_version:CONTRACT_VERSION,adapters,cancelled}
}
fn unique_entry(mut rows:Vec<Entry>,adapter:&str,id:&str)->Result<Entry,String>{
    if !normalize_entries(&mut rows,adapter){return Err("Startup inventory is ambiguous or incomplete; scan again.".into());}
    let mut matched=rows.into_iter().filter(|row|row.id==id);
    let row=matched.next().ok_or("Startup entry no longer exists.")?;
    if matched.next().is_some()||row.adapter!=adapter{return Err("Startup identity is ambiguous; refresh and review again.".into());}
    Ok(row)
}
async fn reviewed_worker(lease:crate::request_registry::RequestLease<'static>,work:impl FnOnce(&Context<'_>)->Result<Entry,String>+Send+'static,mutation:bool)->Result<Entry,String>{
    let flag=lease.flag.clone();
    // Read-only reviews can be cancelled if their IPC waiter disappears.
    // Mutation workers instead retain journal and recovery ownership.
    let _cancel_on_drop=(!mutation).then(||crate::request_registry::CancelOnDrop(flag.clone()));
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let ctx=Context{deadline:Instant::now()+TIMEOUT,cancel:&lease.flag,dispatch:None};
        let result=work(&ctx)?;
        ctx.check().map_err(|_|if mutation{"Native operation requires reconciliation; scan again before retrying."}else{"Startup review expired; scan again."})?;
        Ok(result)
    });
    match tokio::time::timeout(TIMEOUT+Duration::from_secs(2),worker).await{
        Ok(result)=>result.map_err(|_|if mutation{"Native worker failed; scan again before retrying."}else{"Startup review worker failed."}.to_owned())?,
        Err(_)=>{flag.store(true,Ordering::Release);Err(if mutation{"Native operation timed out; its outcome requires reconciliation. Previous worker must finish before retrying."}else{"Startup review timed out; previous worker must finish before retrying."}.into())}
    }
}
#[tauri::command]
pub async fn startup_inventory(app:tauri::AppHandle,request_id:String,include_diagnostics:Option<bool>)->Result<Inventory,String>{
    let diagnostic=include_diagnostics.unwrap_or(false);
    let lease=active().start(request_id)?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=crate::request_registry::CancelOnDrop(flag.clone());
    let worker=tauri::async_runtime::spawn_blocking(move||scan_inventory(&lease.flag,Some(&app),diagnostic));
    let timeout=TIMEOUT+Duration::from_secs(if diagnostic{17}else{2});
    match tokio::time::timeout(timeout,worker).await{
        Ok(result)=>result.map_err(|_|"Startup inventory worker failed.".into()),
        Err(_)=>{flag.store(true,Ordering::Release);Err("Startup inventory timed out; the previous worker must finish before retrying.".into())}
    }
}
#[tauri::command]
pub fn cancel_startup_inventory(request_id:String)->Result<bool,String>{
    active().cancel(&request_id)
}
#[tauri::command]
pub async fn startup_review_entry(app:tauri::AppHandle,adapter:String,id:String)->Result<Entry,String>{
    if !clean(&id){return Err("Invalid startup identity.".into());}
    let a=ADAPTERS.iter().find(|a|a.id==adapter&&a.platform==std::env::consts::OS).ok_or("Unsupported startup source.")?;
    require_native_mutation(a,&id)?;
    let review=a.review.ok_or("This startup source does not support additional review.")?;
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    let lease=active().start_internal()?;
    reviewed_worker(lease,move|ctx|{
        history::require_reconciled(&history::read(&config)?,a.id,&id)?;
        checked_response(review(ctx,&id)?,a,&id)
    },false).await
}
#[tauri::command]
pub async fn startup_set_enabled(app:tauri::AppHandle,adapter:String,id:String,revision:String,enabled:bool)->Result<Entry,String>{
    if !clean(&id)||revision.len()!=64||!revision.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Invalid startup identity or revision.".into());}
    let a=ADAPTERS.iter().find(|a|a.id==adapter&&a.platform==std::env::consts::OS).ok_or("Unsupported startup source.")?;
    require_native_mutation(a,&id)?;
    let toggle=a.toggle.ok_or("This startup source is read-only.")?;
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    let lease=active().start_internal()?;
    reviewed_worker(lease,move|ctx|{
        let _admission=crate::admit_gui_mutation(&app)?;
        if a.review.is_none(){
            let (rows,complete)=(a.scan)(ctx)?;
            if !complete{return Err("Startup inventory is incomplete.".into());}
            let row=unique_entry(rows,a.id,&id)?;
            if !row.can_toggle||row.revision.as_deref()!=Some(revision.as_str()){return Err("Startup entry changed; refresh and review again.".into());}
        }
        // Reviewed adapters re-read exact evidence inside their mutation function;
        // scanning twice would waste the bounded native operation time.
        ctx.check()?;
        let (action,before,after)=if enabled{("enable","disabled","enabled")}else{("disable","enabled","disabled")};
        history::perform(&config,a.id,&id,action,before,after,|dispatch|{
            ctx.check()?;
            let mutation_ctx=Context{deadline:ctx.deadline,cancel:ctx.cancel,dispatch:Some(dispatch)};
            let updated=toggle(&mutation_ctx,&id,&revision,enabled)?;
            if updated.adapter!=a.id||updated.id!=id||updated.configured!=after{return Err("Native configuration requires reconciliation.".into());}
            let updated=checked_response(updated,a,&id)?;ctx.check()?;Ok(updated)
        })
    },true).await
}
#[tauri::command]
pub async fn startup_runtime_action(app:tauri::AppHandle,adapter:String,id:String,revision:String,expected_runtime:String,action:String)->Result<Entry,String>{
    if !clean(&id)||revision.len()!=64||!revision.bytes().all(|b|b.is_ascii_hexdigit())||!matches!(action.as_str(),"start"|"stop"|"restart")||!matches!(expected_runtime.as_str(),"active"|"inactive"|"failed"){return Err("Invalid service action or review evidence.".into());}
    let a=ADAPTERS.iter().find(|a|a.id==adapter&&a.platform==std::env::consts::OS).ok_or("Unsupported service source.")?;
    require_native_mutation(a,&id)?;
    let run=a.runtime.ok_or("Runtime control is unavailable for this source.")?;
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    let lease=active().start_internal()?;
    reviewed_worker(lease,move|ctx|{
        let _admission=crate::admit_gui_mutation(&app)?;
        let after=if action=="stop"{"inactive"}else{"active"};
        history::perform(&config,a.id,&id,&action,&expected_runtime,after,|dispatch|{
            ctx.check()?;
            let mutation_ctx=Context{deadline:ctx.deadline,cancel:ctx.cancel,dispatch:Some(dispatch)};
            let updated=checked_response(run(&mutation_ctx,&id,&revision,&expected_runtime,&action)?,a,&id)?;
            if updated.scope!="user"||updated.kind!="service"||updated.revision.as_deref()!=Some(revision.as_str())||updated.runtime!=after{return Err("Native service runtime requires reconciliation.".into());}
            ctx.check()?;Ok(updated)
        })
    },true).await
}
#[tauri::command]
pub(crate) async fn startup_history(app:tauri::AppHandle)->Result<Vec<history::Record>,String>{
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    tauri::async_runtime::spawn_blocking(move||history::read(&config)).await.map_err(|_|"Startup history worker failed.".to_owned())?
}
#[tauri::command]
pub(crate) async fn startup_acknowledge_history(app:tauri::AppHandle,attempt:String)->Result<(),String>{
    use tauri::Manager;
    if !crate::external::valid_id(&attempt){return Err("Invalid startup history attempt.".into());}
    let config=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    let lease=active().start_internal()?;
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _lease=lease;
        history::acknowledge(&config,&attempt)
    }).await.map_err(|_|"Startup history worker failed.".to_owned())?
}
#[tauri::command]
pub async fn startup_open_native_settings(app:tauri::AppHandle)->Result<(),String>{
    // Fixed platform-native settings destination; no arbitrary commands or mutation.
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        #[cfg(target_os="macos")]{
            use std::process::Stdio;
            let deadline=Instant::now()+Duration::from_secs(15);
            let mut child=std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.LoginItems-Settings.extension").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e|e.to_string())?;
            loop{match child.try_wait(){
                Ok(Some(status))=>return if status.success(){Ok(())}else{Err("Could not open Login Items settings.".into())},
                Ok(None) if Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(50).min(deadline.saturating_duration_since(Instant::now()))),
                Ok(None)=>{let _=child.kill();let _=child.wait();return Err("Native settings handoff timed out; settings may already have opened.".into());},
                Err(error)=>{let _=child.kill();let _=child.wait();return Err(format!("Native settings handoff could not be confirmed: {error}"));}
            }}
        }
        #[cfg(windows)]{
            use std::os::windows::process::CommandExt;
            let root=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory unavailable.")?;
            std::process::Command::new(root.join("explorer.exe")).arg("ms-settings:startupapps").creation_flags(0x08000000).spawn().map_err(|e|e.to_string())?;
            Ok(())
        }
        #[cfg(not(any(windows,target_os="macos")))]{Err("Native startup settings handoff is not supported on this platform.".into())}
    }).await.map_err(|_|"Native settings worker failed.".to_owned())?
}
fn safe_directory(path:&Path)->bool{
    path.is_absolute()&&path.ancestors().all(|p|std::fs::symlink_metadata(p).is_ok_and(|m|{
        if !m.is_dir()||m.file_type().is_symlink(){return false;}
        #[cfg(windows)] {use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return false;}}
        true
    }))
}
fn home()->Option<PathBuf>{std::env::var_os("HOME").map(PathBuf::from).filter(|p|p.is_absolute())}
fn readonly(adapter:&str,id:&str,name:&str,scope:&str,kind:&str,trigger:&str,configured:&str,runtime:&str,limitation:&str)->Entry{
    Entry{adapter:adapter.into(),id:id.into(),name:name.into(),scope:scope.into(),kind:kind.into(),trigger:trigger.into(),configured:configured.into(),runtime:runtime.into(),target:None,revision:None,can_toggle:false,can_review:false,limitation:Some(limitation.into()),runtime_actions:vec![],tracked_source_id:None,tracked_source_name:None}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn registry_has_unique_identities_and_only_explicit_mutations(){
        let mut ids=std::collections::HashSet::new();for a in ADAPTERS{assert!(ids.insert(a.id));assert_eq!(a.toggle.is_some(),matches!(a.id,"xdg"|"systemd-user"|"windows-tasks"|"macos-launchagents"));assert_eq!(a.review.is_some(),matches!(a.id,"systemd-user"|"windows-tasks"|"macos-launchagents"));assert_eq!(a.runtime.is_some(),a.id=="systemd-user");}
    }
    #[test]fn shared_adapter_contract_matches_compiled_registry(){
        let contract:serde_json::Value=serde_json::from_str(include_str!("../../src/lib/startupAdapterContract.json")).unwrap();
        assert_eq!(contract["version"].as_u64(),Some(CONTRACT_VERSION as u64));
        assert_eq!(contract["maxRows"].as_u64(),Some(MAX_ROWS as u64));
        let entries=contract["adapters"].as_object().unwrap();
        assert_eq!(entries.len(),ADAPTERS.len());
        for a in ADAPTERS{
            let descriptor=&entries[a.id];
            assert_eq!(descriptor["platform"].as_str(),Some(a.platform));
            assert_eq!(descriptor["toggle"].as_bool(),Some(a.toggle.is_some()));
            assert_eq!(descriptor["review"].as_bool(),Some(a.review.is_some()));
            assert_eq!(descriptor["runtime"].as_bool(),Some(a.runtime.is_some()));
            assert_eq!(descriptor["diagnostic"].as_bool(),Some(a.diagnostic));
            assert_eq!(descriptor["associationPrefix"].as_str(),a.association_prefix);
            let transitions=descriptor["scopeTransitions"].as_array().unwrap();
            assert_eq!(transitions.len(),if a.id=="xdg"{2}else{0});
        }
    }
    #[test]fn managed_login_namespace_never_uses_generic_native_mutation(){
        let a=ADAPTERS.iter().find(|a|a.id=="xdg").unwrap();
        assert!(require_native_mutation(a,&format!("Updainium-{}.desktop","a".repeat(24))).is_err());
        assert!(require_native_mutation(a,"ordinary.desktop").is_ok());
        assert!(require_native_mutation(a,"Updainium-example.desktop").is_ok());
        let a=ADAPTERS.iter().find(|a|a.id=="macos-launchagents").unwrap();
        assert!(require_native_mutation(a,&format!("user/com.updainium.managed.{}","b".repeat(24))).is_err());
    }
    #[test]fn exact_mutation_identity_rejects_duplicates_and_mismatched_adapter(){
        let row=readonly("xdg","app.desktop","App","user","application","login","enabled","unknown","");
        assert!(unique_entry(vec![row.clone(),row.clone()],"xdg","app.desktop").is_err());
        assert!(unique_entry(vec![row.clone()],"systemd-user","app.desktop").is_err());
        assert_eq!(unique_entry(vec![row.clone()],"xdg","app.desktop").unwrap(),row);
    }
    #[test]fn duplicate_startup_identities_are_all_excluded_and_invalidate_mutations(){
        let row=readonly("xdg","app.desktop","App","user","application","login","enabled","unknown","");
        let mut other=row.clone();other.id="other.desktop".into();
        let mut rows=vec![row.clone(),other.clone(),row.clone()];
        assert!(!normalize_entries(&mut rows,"xdg"));assert_eq!(rows,vec![other.clone()]);
        assert!(unique_entry(vec![row.clone(),row,other.clone()],"xdg",&other.id).is_err());
        let adapter=ADAPTERS.iter().find(|a|a.id=="xdg").unwrap();
        let mut invalid=other.clone();invalid.can_toggle=true;
        assert!(checked_response(invalid,adapter,&other.id).is_err());
        assert!(checked_response(other.clone(),adapter,"different.desktop").is_err());
        assert!(checked_response(other.clone(),adapter,&other.id).is_ok());
    }
    #[test]fn windows_identity_equivalence_does_not_apply_to_unix(){
        assert_eq!(identity_key("windows-tasks","\\Folder\\Task"),identity_key("windows-tasks","\\folder\\task"));
        assert_ne!(identity_key("systemd-user","App.service"),identity_key("systemd-user","app.service"));
    }
    #[test]fn cancelled_context_never_starts_an_adapter(){let flag=AtomicBool::new(true);let x=scan_inventory(&flag,None,true);assert!(x.cancelled);assert!(x.adapters.iter().all(|r|!r.complete&&r.entries.is_empty()));}
}
