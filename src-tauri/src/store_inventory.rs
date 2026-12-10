//! Bounded, read-only launcher evidence from explicitly selected manifest directories.
use serde::Serialize;
use std::{collections::BTreeMap,fs,io::Read,path::{Component,Path,PathBuf},sync::{Arc,Mutex,OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
mod steam;
mod epic;
mod gog;
mod legendary;
mod heroic;
mod itch;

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
    roots_inspected:usize,
}
pub(crate) fn valid_product_id(value:&str)->bool{gog::game_id(value)}
pub(crate) fn validate_local_directory(path:&Path)->Result<(),String>{local_directory(path)}
pub(crate) fn inspect_gog_product(path:&Path,id:&str,remaining:&mut u64)->Result<(String,Option<String>),String>{let row=gog::exact(path,id,remaining)?;Ok((row.name,row.build))}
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
fn checked_relative_file(root:&Path,raw:&str)->Result<(),String>{
    if !valid_text(raw,1024){return Err("Invalid application file path.".into());}
    let relative=raw.replace('\\',"/");
    if relative.contains(':')||relative.starts_with('/')||relative.split('/').any(|s|s.is_empty()||s=="."||s==".."){return Err("Unsafe relative application file path.".into());}
    let relative=Path::new(&relative);
    if !relative.components().all(|c|matches!(c,Component::Normal(_))){return Err("Unsafe application file path.".into());}
    let file=root.join(relative);
    local_directory(file.parent().ok_or("Missing application file directory.")?)?;
    crate::check_regular_file(&file)
}
#[derive(Clone,Copy)]
enum Adapter{Steam,Epic,Gog,Legendary,HeroicEpic,HeroicGog,Itch}
impl Adapter{
    fn parse(id:&str)->Result<Self,String>{
        match id{"steam"=>Ok(Self::Steam),"epic"=>Ok(Self::Epic),"gog-distribution"=>Ok(Self::Gog),"legendary"=>Ok(Self::Legendary),"heroic-epic"=>Ok(Self::HeroicEpic),"heroic-gog"=>Ok(Self::HeroicGog),"itch"=>Ok(Self::Itch),_=>Err("Unsupported launcher adapter.".into())}
    }
    fn check_root(self,root:&Path)->Result<(),String>{
        local_directory(root)?;
        let name=|p:&Path,n:&str|p.file_name().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case(n));
        let valid=match self{
            Self::Steam=>name(root,"steamapps"),Self::Epic=>name(root,"Manifests"),Self::Gog|Self::Itch=>true,
            Self::Legendary=>name(root,"legendary"),
            Self::HeroicEpic=>name(root,"legendary")&&root.parent().is_some_and(|p|name(p,"legendaryConfig")),
            Self::HeroicGog=>name(root,"gog_store"),
        };
        if !valid{return Err("Selected directory does not match the adapter.".into());}
        Ok(())
    }
    fn filename(self,name:&str)->bool{
        match self{Self::Steam=>steam::manifest_name(name).is_some(),Self::Epic=>epic::manifest_name(name),Self::Gog=>gog::manifest_name(name).is_some(),_=>false}
    }
}
struct Scan<'a>{
    cancel:&'a AtomicBool,deadline:Instant,remaining:u64,visited:usize,complete:bool,rejected:usize,
}
impl Scan<'_>{
    fn interrupted(&mut self)->bool{
        if self.cancel.load(Ordering::Acquire)||Instant::now()>=self.deadline||self.remaining==0||self.visited>=MAX_ENTRIES{self.complete=false;true}else{false}
    }
    fn reject(&mut self){self.complete=false;self.rejected+=1;}
}
fn inspect_root(adapter:Adapter,root:&Path,scan:&mut Scan<'_>)->Result<Vec<Candidate>,String>{
    adapter.check_root(root)?;
    let mut candidates=BTreeMap::<String,Option<Candidate>>::new();
    let mut insert=|result:Result<Candidate,String>,scan:&mut Scan<'_>|{
        match result{
            Ok(row)=>{
                use std::collections::btree_map::Entry;
                match candidates.entry(row.product_id.clone()){
                    Entry::Vacant(slot)=>{slot.insert(Some(row));},
                    Entry::Occupied(mut slot)=>{slot.insert(None);scan.reject();}
                }
            },
            Err(_)=>scan.reject(),
        }
    };
    if matches!(adapter,Adapter::Itch){
        if !scan.interrupted(){scan.visited+=1;let result=itch::candidate(root,scan);insert(result,scan);}
    }else if matches!(adapter,Adapter::Legendary|Adapter::HeroicEpic|Adapter::HeroicGog){
        if scan.interrupted(){return Ok(vec![]);}
        let raw=read_manifest(&root.join("installed.json"),&mut scan.remaining)?;
        // One bounded manifest per selected directory; validate each returned row.
        let rows=match adapter{
            Adapter::HeroicGog=>heroic::candidates(&raw,scan)?,
            _=>legendary::candidates(&raw,scan)?,
        };
        for result in rows{insert(result,scan);}
    }else{
        let entries=fs::read_dir(root).map_err(|_|"Manifest directory unavailable.")?;
        for entry in entries{
            if scan.interrupted(){break;}
            scan.visited+=1;
            let Ok(entry)=entry else{scan.reject();continue;};
            let filename=entry.file_name();let Some(name)=filename.to_str() else{continue;};
            if !adapter.filename(name){continue;}
            local_directory(root)?;
            let result=read_manifest(&entry.path(),&mut scan.remaining).and_then(|raw|match adapter{
                Adapter::Steam=>steam::candidate(root,name,&raw),
                Adapter::Epic=>epic::candidate(&raw),
                Adapter::Gog=>gog::candidate(root,name,&raw),
                _=>Err("Unsupported manifest type.".into()),
            });
            insert(result,scan);
        }
    }
    Ok(candidates.into_values().flatten().collect())
}
fn inspect_roots(adapter:&str,roots:&[PathBuf],cancel:&AtomicBool)->Result<StoreInventory,String>{
    let implementation=Adapter::parse(adapter)?;
    if roots.is_empty()||roots.len()>16{return Err("Select between one and sixteen local directories.".into());}
    let mut scan=Scan{cancel,deadline:Instant::now()+Duration::from_secs(10),remaining:MAX_TOTAL,visited:0,complete:true,rejected:0};
    let mut seen=std::collections::BTreeSet::new();
    let mut candidates=BTreeMap::<(String,PathBuf),Option<Candidate>>::new();
    let mut roots_inspected=0;
    for root in roots{
        if scan.interrupted(){break;}
        if implementation.check_root(root).is_err(){scan.reject();continue;}
        let canonical=match fs::canonicalize(root){Ok(v)=>v,Err(_)=>{scan.reject();continue;}};
        if !seen.insert(canonical){continue;}
        match inspect_root(implementation,root,&mut scan){
            Ok(rows)=>{
                roots_inspected+=1;
                for mut row in rows{
                    let canonical=match fs::canonicalize(&row.path){Ok(v)=>v,Err(_)=>{scan.reject();continue;}};
                    #[cfg(windows)]
                    {
                        let Some(local)=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).filter(|v|v.as_bytes().get(1)==Some(&b':')) else{scan.reject();continue;};
                        row.path=PathBuf::from(local);
                    }
                    #[cfg(not(windows))]
                    {row.path=canonical.clone();}
                    let key=(row.product_id.clone(),canonical);
                    use std::collections::btree_map::Entry;
                    match candidates.entry(key){
                        Entry::Vacant(slot)=>{slot.insert(Some(row));},
                        Entry::Occupied(mut slot)=>{
                            if slot.get().as_ref().is_some_and(|old|old.build==row.build&&old.name==row.name){continue;}
                            slot.insert(None);scan.reject();
                        }
                    }
                }
            },
            Err(_)=>scan.reject(),
        }
    }
    let mut rows:Vec<_>=candidates.into_values().flatten().collect();
    rows.sort_by(|a,b|a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.product_id.cmp(&b.product_id)).then(a.path.cmp(&b.path)));
    let cancelled=cancel.load(Ordering::Acquire);
    Ok(StoreInventory{adapter:adapter.into(),rows,complete:scan.complete&&!cancelled,rejected:scan.rejected,cancelled,roots_inspected})
}
#[cfg(test)]
fn inspect(adapter:&str,root:&Path,cancel:&AtomicBool)->Result<StoreInventory,String>{
    inspect_roots(adapter,&[root.to_path_buf()],cancel)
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
pub async fn inspect_store_inventory(adapter:String,root:String,request_id:String,extra_roots:Option<Vec<String>>)->Result<StoreInventory,String>{
    let roots=std::iter::once(root).chain(extra_roots.unwrap_or_default()).collect::<Vec<_>>();
    if roots.len()>16||roots.iter().any(|root|!valid_text(root,4096)){return Err("Invalid manifest directory selection.".into());}
    let roots=roots.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let lease=Lease::acquire(request_id)?;
    tauri::async_runtime::spawn_blocking(move||{let lease=lease;inspect_roots(&adapter,&roots,&lease.0)}).await.map_err(|_|"Launcher inventory worker failed.".to_owned())?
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

