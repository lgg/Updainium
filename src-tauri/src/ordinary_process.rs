//! Durable supervision of ordinary interactive native children.
//! Never terminate a native installer or infer completed installation from exit.
use crate::package_managers::journal::{self,process_identity};
use serde::{Deserialize,Serialize};
use std::{fs,io::{Read,Write},path::Path,process::{Child,Command,ExitStatus},sync::{Mutex,MutexGuard,atomic::{AtomicBool,AtomicU64,Ordering}}};
use tauri::Manager;
const NAME:&str="ordinary-native-pending.json";
const MAX:u64=16*1024;
static ACTIVE:Mutex<()>=Mutex::new(());
static NEXT:AtomicU64=AtomicU64::new(0);
pub(crate) fn admit()->Result<MutexGuard<'static,()>,String>{ACTIVE.try_lock().map_err(|_|"An ordinary native operation is still being supervised.".into())}
pub(crate) fn active()->bool{ACTIVE.try_lock().is_err()}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Record{
    schema:u8,source_id:String,binding:String,kind:String,version:String,started_at:u64,
    process:Option<process_identity::Identity>,exit_observed:bool,exit_code:Option<i32>,
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Review{record:Record,token:String,process_status:&'static str,supervised:bool}
fn valid(record:&Record)->bool{
    record.schema==1&&crate::external::valid_id(&record.source_id)&&record.binding.len()==64&&record.binding.bytes().all(|b|b.is_ascii_hexdigit())&&
    matches!(record.kind.as_str(),"installer"|"uninstall")&&!record.version.is_empty()&&record.version.len()<=256&&record.version.trim()==record.version&&!record.version.chars().any(char::is_control)&&record.started_at>0&&
    (record.exit_observed||record.exit_code.is_none())&&record.process.as_ref().is_none_or(|p|p.pid>0&&!p.creation.is_empty()&&p.creation.len()<=128&&!p.creation.chars().any(char::is_control))
}
fn binding(row:&serde_json::Value)->String{
    let fields=["id","url","privateProvider","appIdentifier","packageIdentity","nativeOptions","trackingOnly","updateAuthority","portableDirectory","portableExecutable","installerDirectory"];
    let values=fields.map(|key|&row[key]);
    crate::external_store::content_revision(&serde_json::to_string(&values).expect("JSON serialization"))
}
fn read(dir:&Path)->Result<Option<Review>,String>{
    let path=dir.join(NAME);
    match fs::symlink_metadata(&path){
        Ok(_)=>(),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err("Cannot inspect the ordinary operation journal.".into()),
    }
    let file=crate::open_regular_file(&path).map_err(|_|"Ordinary operation journal is not a safe regular file.")?;
    let metadata=file.metadata().map_err(|_|"Cannot inspect ordinary operation journal.")?;
    #[cfg(unix)] {use std::os::unix::fs::MetadataExt;if metadata.nlink()!=1{return Err("Linked ordinary operation journal is unsupported.".into());}}
    if metadata.len()>MAX{return Err("Ordinary operation journal exceeds its limit.".into());}
    let mut bytes=Vec::new();file.take(MAX+1).read_to_end(&mut bytes).map_err(|_|"Cannot read ordinary operation journal.")?;
    if bytes.len() as u64>MAX{return Err("Ordinary operation journal exceeds its limit.".into());}
    let content=String::from_utf8(bytes).map_err(|_|"Invalid ordinary operation journal.")?;
    let record:Record=serde_json::from_str(&content).map_err(|_|"Ordinary operation journal needs manual recovery; its format is damaged or unsupported.")?;
    if !valid(&record){return Err("Invalid ordinary operation evidence.".into());}
    let process_status=if record.exit_observed{"exited"}else{process_identity::status(record.process.as_ref()).label()};
    Ok(Some(Review{record,token:crate::external_store::content_revision(&content),process_status,supervised:active()}))
}
pub(crate) fn require_idle(dir:&Path)->Result<(),String>{
    if read(dir)?.is_some(){return Err("A previous ordinary native operation needs review in Downloads and operations.".into());}Ok(())
}
pub(crate) fn guard_catalog_write(dir:&Path,next:&serde_json::Value)->Result<(),String>{
    let Some(review)=read(dir)?else{return Ok(());};
    let rows=next["sources"].as_array().ok_or("Pending ordinary operation source unavailable.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(review.record.source_id.as_str()));
    if matched.next().is_none_or(|row|binding(row)!=review.record.binding)||matched.next().is_some(){
        return Err("Reconcile the pending ordinary operation before changing or removing its source binding.".into());
    }
    Ok(())
}
// Caller holds the settings transaction and worker admission.
fn publish(dir:&Path,record:&Record,expected:Option<&str>)->Result<String,String>{
    if !valid(record){return Err("Invalid ordinary operation evidence.".into());}
    let content=serde_json::to_string(record).map_err(|_|"Cannot encode ordinary operation journal.")?;
    if content.len() as u64>MAX{return Err("Ordinary operation journal exceeds its limit.".into());}
    let stage=dir.join(format!(".ordinary-native-stage-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&stage).map_err(|_|"Cannot stage ordinary operation journal.")?;
    let written=file.write_all(content.as_bytes()).and_then(|_|file.sync_all());drop(file);
    let result=(||->Result<(),String>{
        written.map_err(|_|"Cannot flush ordinary operation journal.")?;
        match expected{
            None=>journal::publish_new(&stage,&dir.join(NAME)).map_err(|_|"Cannot publish ordinary intent without replacing existing evidence.")?,
            Some(token)=>{
                if read(dir)?.is_none_or(|r|r.token!=token){return Err("Ordinary operation evidence changed.".into());}
                crate::external_store::replace_file(&stage,&dir.join(NAME)).map_err(|_|"Cannot publish ordinary process evidence.")?;
            }
        }
        journal::sync_directory(dir)
    })();
    if result.is_err(){let _=fs::remove_file(stage);}result?;
    Ok(crate::external_store::content_revision(&content))
}
pub(crate) fn clear(dir:&Path,token:&str)->Result<(),String>{
    let review=read(dir)?.ok_or("No pending ordinary operation.")?;
    if review.token!=token{return Err("Pending ordinary operation changed; refresh review.".into());}
    if review.process_status=="running"{return Err("The original native process is still running.".into());}
    fs::remove_file(dir.join(NAME)).map_err(|_|"Cannot clear ordinary operation journal.")?;
    journal::sync_directory(dir)
}
pub(crate) struct OwnedChild{child:Child,record:Record,token:String,recorded:bool}
impl OwnedChild{
    pub(crate) fn launch_result(&self)->Result<(),String>{
        if self.recorded{Ok(())}else{Err("Installer started, but process identity could not be durably recorded. Review pending operations.".into())}
    }
    pub(crate) fn wait(mut self,dir:&Path)->Result<(ExitStatus,String),String>{
        // No timeout kills the child. Only the observer has a time budget.
        let status=self.child.wait().map_err(|_|"Original native process exit could not be observed; review pending operations.")?;
        let _settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        self.record.exit_observed=true;self.record.exit_code=status.code();
        let token=publish(dir,&self.record,Some(&self.token))?;
        Ok((status,token))
    }
}
pub(crate) fn spawn(dir:&Path,source_id:&str,kind:&str,version:&str,mut command:Command,cancelled:&AtomicBool)->Result<OwnedChild,String>{
    crate::package_managers::require_native_idle(dir)?;
    let row=crate::tracked_authority::source(dir,source_id)?;
    crate::tracked_authority::direct(&row)?;
    if cancelled.load(Ordering::Acquire){return Err("Native launch cancelled before dispatch.".into());}
    let mut record=Record{schema:1,source_id:source_id.into(),binding:binding(&row),kind:kind.into(),version:version.into(),started_at:crate::external_store::now_ms(),process:None,exit_observed:false,exit_code:None};
    let token=publish(dir,&record,None)?;
    if cancelled.load(Ordering::Acquire){clear(dir,&token)?;return Err("Native launch cancelled before dispatch.".into());}
    let child=match command.spawn(){
        Ok(child)=>child,
        Err(_)=>{clear(dir,&token)?;return Err("Could not start the reviewed native process.".into());}
    };
    record.process=process_identity::capture_child(&child);
    // Even an evidence write failure must return the owned child to its
    // supervisor, not detach it. The original intent remains fail-closed.
    let updated=publish(dir,&record,Some(&token));
    let recorded=record.process.is_some()&&updated.is_ok();
    let token=updated.unwrap_or(token);
    Ok(OwnedChild{child,record,token,recorded})
}
#[tauri::command]
pub(crate) async fn pending_ordinary_action(app:tauri::AppHandle)->Result<Option<Review>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    tauri::async_runtime::spawn_blocking(move||read(&dir)).await.map_err(|_|"Ordinary recovery worker failed.".to_owned())?
}
#[tauri::command]
pub(crate) async fn acknowledge_ordinary_action(app:tauri::AppHandle,token:String)->Result<(),String>{
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let _operation=admit()?;
        let state=app.state::<crate::DownloadsState>();
        let _transfer=state.transfer.try_lock().map_err(|_|"An installer is still active.")?;
        let _settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        let dir=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
        // Acknowledgment only removes the interlock. It does not update
        // installed state or claim any installation/uninstall succeeded.
        clear(&dir,&token)
    }).await.map_err(|_|"Ordinary recovery acknowledgement failed.".to_owned())?
}
#[cfg(test)]
mod tests{
    use super::*;
    // Launch the real test executable as a controlled child, not a timed shell
    // command. It remains alive until the supervising test releases its pipe.
    #[test]fn ordinary_child_fixture(){
        if std::env::var_os("UPDAINIUM_ORDINARY_CHILD_FIXTURE").as_deref()!=Some(std::ffi::OsStr::new("1")){return;}
        let mut byte=[0u8;1];
        std::io::stdin().read_exact(&mut byte).unwrap();
        assert_eq!(byte,[1]);
    }
    #[test]fn ordinary_child_retains_intent_and_supervision_until_actual_exit(){
        let dir=std::env::temp_dir().join(format!("updainium-ordinary-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let settings=serde_json::json!({"version":1,"sources":[{"id":"fixture","url":"https://github.com/example/app","appIdentifier":"fixture"}]});
        fs::write(dir.join("settings.json"),settings.to_string()).unwrap();
        let cancelled=AtomicBool::new(false);
        let mut command=Command::new(std::env::current_exe().unwrap());
        command.args(["--exact","ordinary_process::tests::ordinary_child_fixture","--nocapture"])
            .env("UPDAINIUM_ORDINARY_CHILD_FIXTURE","1")
            .stdin(std::process::Stdio::piped());
        let operation=admit().unwrap();
        let mut child=spawn(&dir,"fixture","installer","1",command,&cancelled).unwrap();
        child.launch_result().unwrap();
        let before=read(&dir).unwrap().unwrap();
        assert!(before.supervised);assert_eq!(before.process_status,"running");assert!(require_idle(&dir).is_err());assert!(admit().is_err());
        assert!(guard_catalog_write(&dir,&settings).is_ok());
        let mut changed=settings.clone();changed["sources"][0]["url"]="https://github.com/example/other".into();
        assert!(guard_catalog_write(&dir,&changed).is_err());
        assert!(clear(&dir,&before.token).is_err());
        child.child.stdin.take().unwrap().write_all(&[1]).unwrap();
        let (status,token)=child.wait(&dir).unwrap();drop(operation);
        assert!(status.success());
        let after=read(&dir).unwrap().unwrap();
        assert!(!after.supervised);assert_eq!(after.process_status,"exited");assert_ne!(before.token,token);
        assert!(clear(&dir,&before.token).is_err());clear(&dir,&token).unwrap();
        assert!(require_idle(&dir).is_ok());fs::remove_dir_all(dir).unwrap();
    }
}
