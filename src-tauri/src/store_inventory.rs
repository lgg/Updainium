//! Bounded, read-only launcher evidence from explicitly selected manifest directories.
use serde::Serialize;
use std::{collections::BTreeMap,fs,io::Read,path::{Component,Path,PathBuf},sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
mod steam;
mod epic;

const MAX_ENTRIES:usize=4096;
const MAX_MANIFEST:u64=512*1024;
const MAX_TOTAL:u64=32*1024*1024;

#[derive(Clone,Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub(super) struct Candidate {
    product_id:String,
    name:String,
    path:PathBuf,
    build:Option<String>,
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct StoreInventory {
    adapter:String,
    rows:Vec<Candidate>,
    complete:bool,
    rejected:usize,
    cancelled:bool,
}
fn valid_text(value:&str,max:usize)->bool{
    !value.trim().is_empty()&&value.len()<=max&&!value.chars().any(char::is_control)
}
fn local_directory(path:&Path)->Result<(),String>{
    if !path.is_absolute()||path.parent().is_none()||path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){
        return Err("Select an absolute local directory.".into());
    }
    #[cfg(windows)]
    {
        crate::storage::fixed_drive(path)?;
        crate::portable::checked_folder(path.to_str().ok_or("Invalid directory path.")?)?;
    }
    #[cfg(not(windows))]
    for ancestor in path.ancestors(){
        let meta=fs::symlink_metadata(ancestor).map_err(|_|"Directory unavailable.")?;
        if !meta.is_dir()||meta.file_type().is_symlink(){return Err("Linked or non-directory path.".into());}
    }
    Ok(())
}
fn read_manifest(path:&Path,remaining:&mut u64)->Result<String,String>{
    let file=crate::open_regular_file(path)?;
    let len=file.metadata().map_err(|_|"Manifest unavailable.")?.len();
    if len==0||len>MAX_MANIFEST||len>*remaining{return Err("Manifest size limit exceeded.".into());}
    let mut data=Vec::new();
    file.take(len+1).read_to_end(&mut data).map_err(|_|"Manifest read failed.")?;
    if data.len() as u64!=len{return Err("Manifest changed during reading.".into());}
    *remaining-=len;
    String::from_utf8(data).map_err(|_|"Manifest is not UTF-8.".into())
}
fn inspect(adapter:&str,root:&Path,cancel:&AtomicBool)->Result<StoreInventory,String>{
    let expected=match adapter{"steam"=>"steamapps","epic"=>"Manifests",_=>return Err("Unsupported launcher adapter.".into())};
    if !root.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.eq_ignore_ascii_case(expected)){return Err(format!("Select the {expected} directory."));}
    local_directory(root)?;
    let deadline=Instant::now()+Duration::from_secs(10);
    let mut complete=true;let mut rejected=0;let mut remaining=MAX_TOTAL;
    let mut candidates=BTreeMap::<String,Option<Candidate>>::new();
    let entries=fs::read_dir(root).map_err(|_|"Manifest directory unavailable.")?;
    for (index,entry) in entries.enumerate(){
        if cancel.load(Ordering::Acquire)||index>=MAX_ENTRIES||Instant::now()>=deadline||remaining==0{complete=false;break;}
        let Ok(entry)=entry else{complete=false;continue;};
        let name=entry.file_name();let Some(name)=name.to_str() else{continue;};
        if !(match adapter{"steam"=>steam::manifest_name(name).is_some(),"epic"=>epic::manifest_name(name),_=>false}){continue;}
        local_directory(root)?;
        let result=read_manifest(&entry.path(),&mut remaining).and_then(|raw|match adapter {
            "steam"=>steam::candidate(root,name,&raw),
            "epic"=>epic::candidate(&raw),
            _=>Err("Unsupported launcher adapter.".into())
        });
        match result{
            Ok(row)=>{
                use std::collections::btree_map::Entry;
                match candidates.entry(row.product_id.clone()){
                    Entry::Vacant(slot)=>{slot.insert(Some(row));},
                    Entry::Occupied(mut slot)=>{slot.insert(None);complete=false;rejected+=1;}
                }
            },
            Err(_)=>{complete=false;rejected+=1;}
        }
    }
    let mut rows:Vec<_>=candidates.into_values().flatten().collect();
    rows.sort_by(|a,b|a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.product_id.cmp(&b.product_id)));
    let cancelled=cancel.load(Ordering::Acquire);
    Ok(StoreInventory{adapter:adapter.into(),rows,complete:complete&&!cancelled,rejected,cancelled})
}
static ACTIVE:OnceLock<Mutex<Option<(String,Arc<AtomicBool>)>>>=OnceLock::new();
fn active()->&'static Mutex<Option<(String,Arc<AtomicBool>)>>{ACTIVE.get_or_init(||Mutex::new(None))}
struct Lease(Arc<AtomicBool>);
impl Lease{
    fn acquire(id:String)->Result<Self,String>{
        if id.is_empty()||id.len()>100||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid launcher inventory request.".into());}
        let mut active=active().lock().map_err(|_|"Launcher inventory registry unavailable.")?;
        if active.is_some(){return Err("Another launcher inventory is active.".into());}
        let flag=Arc::new(AtomicBool::new(false));*active=Some((id,flag.clone()));Ok(Self(flag))
    }
}
impl Drop for Lease{fn drop(&mut self){if let Ok(mut state)=active().lock(){*state=None;}}}
#[tauri::command]
pub async fn inspect_store_inventory(adapter:String,root:String,request_id:String)->Result<StoreInventory,String>{
    if root.len()>4096||root.chars().any(char::is_control){return Err("Invalid manifest directory.".into());}
    let lease=Lease::acquire(request_id)?;
    tauri::async_runtime::spawn_blocking(move||{let lease=lease;inspect(&adapter,Path::new(&root),&lease.0)}).await.map_err(|_|"Launcher inventory worker failed.".to_owned())?
}
#[tauri::command]
pub fn cancel_store_inventory(request_id:String)->Result<bool,String>{
    let state=active().lock().map_err(|_|"Launcher inventory registry unavailable.")?;
    if let Some((id,flag))=&*state{if id==&request_id{flag.store(true,Ordering::Release);return Ok(true);}}Ok(false)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn lease_blocks_overlap_and_cancels_only_matching_request(){
        let lease=Lease::acquire("fixture-one".into()).unwrap();
        assert!(Lease::acquire("fixture-two".into()).is_err());
        assert!(!cancel_store_inventory("fixture-two".into()).unwrap());
        assert!(cancel_store_inventory("fixture-one".into()).unwrap());
        assert!(lease.0.load(Ordering::Acquire));drop(lease);
        assert!(Lease::acquire("fixture-two".into()).is_ok());
    }
    #[cfg(target_os="linux")]
    #[test]fn scans_disposable_steam_and_epic_fixtures_without_account_fields(){
        let root=std::env::temp_dir().join(format!("updainium-launchers-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let steam=root.join("steamapps");fs::create_dir_all(steam.join("common/Game")).unwrap();
        fs::write(steam.join("appmanifest_42.acf"),r#""AppState" { "appid" "42" "name" "Game" "StateFlags" "4" "installdir" "Game" "LastOwner" "123" }"#).unwrap();
        fs::write(steam.join("appmanifest_43.acf"),r#""AppState" { "appid" "43" "name" "Missing" "StateFlags" "4" "installdir" "Missing" }"#).unwrap();
        let cancel=AtomicBool::new(false);
        let result=inspect("steam",&steam,&cancel).unwrap();
        assert_eq!(result.rows.len(),1);assert!(!result.complete);assert_eq!(result.rejected,1);
        assert_eq!(result.rows[0].product_id,"42");assert!(!serde_json::to_string(&result).unwrap().contains("LastOwner"));
        let epic=root.join("Manifests");fs::create_dir(&epic).unwrap();let game=root.join("EpicGame");fs::create_dir(&game).unwrap();fs::write(game.join("app"),b"fixture").unwrap();
        let manifest=serde_json::json!({"AppName":"Fixture","DisplayName":"Epic game","InstallLocation":game,"LaunchExecutable":"app","bIsIncompleteInstall":false,"AppVersionString":"1","AccountId":"private"});
        fs::write(epic.join("first.item"),manifest.to_string()).unwrap();
        let result=inspect("epic",&epic,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);assert!(!serde_json::to_string(&result).unwrap().contains("AccountId"));
        fs::write(epic.join("second.item"),manifest.to_string()).unwrap();
        let result=inspect("epic",&epic,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        cancel.store(true,Ordering::Release);let result=inspect("steam",&steam,&cancel).unwrap();assert!(result.cancelled);assert!(result.rows.is_empty());assert!(!result.complete);
    }
}

