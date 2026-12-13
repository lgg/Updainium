//! Bounded, read-only launcher evidence from explicitly selected manifest directories.
use serde::Serialize;
use std::{collections::BTreeMap,fs,io::Read,path::{Component,Path,PathBuf},sync::{OnceLock,atomic::{AtomicBool,Ordering}},time::{Duration,Instant}};
mod steam;
mod epic;
mod gog;
mod legendary;
mod heroic;
mod itch;
mod riot;
mod battle_net;
mod ea;
mod amazon;
mod xbox_gdk;
mod minecraft;
#[cfg(target_os="linux")]
mod lutris;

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
    diagnostics:Vec<Diagnostic>,
}
#[derive(Debug,Serialize,PartialEq,Eq)]
#[serde(rename_all="camelCase")]
struct Diagnostic{root_index:usize,code:&'static str,count:usize}
fn error_category(error:&str)->&'static str{
    if error.starts_with("Lutris database has active or unverified journal"){return "launcher-busy";}
    if error.contains("size limit")||error.contains("entry limit")||error.contains("byte limit"){return "limit";}
    if error.contains("unavailable")||error.contains("read failed")||error.contains("disappeared"){return "unavailable";}
    if error.contains("changed during")||error.contains("changed while"){return "changed";}
    "unsupported-evidence"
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
    validate_file_mount(path)?;
    #[cfg(windows)]
    {
        crate::storage::fixed_drive(path)?;
        crate::portable::checked_folder(path.to_str().ok_or("Invalid directory path.")?)?;
    }
    #[cfg(not(windows))]
    for ancestor in path.ancestors().collect::<Vec<_>>().into_iter().rev(){
        let meta=fs::symlink_metadata(ancestor).map_err(|_|"Directory unavailable.")?;
        if !meta.is_dir()||meta.file_type().is_symlink(){return Err("Linked or non-directory path.".into());}
    }
    Ok(())
}
pub(super) fn validate_file_mount(path:&Path)->Result<(),String>{
    #[cfg(target_os="linux")]
    crate::portable::appimage::validate_inventory_mount(path)?;
    #[cfg(target_os="macos")]
    crate::portable::unix_archive::validate_inventory_mount(path)?;
    #[cfg(not(any(target_os="linux",target_os="macos")))]
    let _=path;
    Ok(())
}
fn read_manifest(path:&Path,remaining:&mut u64)->Result<String,String>{
    local_directory(path.parent().ok_or("Missing manifest directory.")?)?;
    validate_file_mount(path)?;
    let file=crate::open_regular_file(path)?;
    let before=file.metadata().map_err(|_|"Manifest unavailable.")?;
    let len=before.len();
    if len==0||len>MAX_MANIFEST||len.saturating_add(1)>*remaining{return Err("Manifest size limit exceeded.".into());}
    // Charge the maximum possible bytes even on malformed or failed reads.
    *remaining-=len+1;
    let mut data=Vec::new();
    (&file).take(len+1).read_to_end(&mut data).map_err(|_|"Manifest read failed.")?;
    local_directory(path.parent().ok_or("Missing manifest directory.")?)?;
    validate_file_mount(path)?;
    if data.len() as u64!=len||!crate::regular_file_unchanged(path,&file,&before){return Err("Manifest changed during reading.".into());}
    String::from_utf8(data).map_err(|_|"Manifest is not UTF-8.".into())
}
pub(crate) fn check_payload_file(root:&Path,raw:&str)->Result<(),String>{checked_relative_file(root,raw)}
fn checked_relative_file(root:&Path,raw:&str)->Result<(),String>{
    if !valid_text(raw,1024){return Err("Invalid application file path.".into());}
    let relative=raw.replace('\\',"/");
    if relative.contains(':')||relative.starts_with('/')||relative.split('/').any(|s|s.is_empty()||s=="."||s==".."){return Err("Unsafe relative application file path.".into());}
    let relative=Path::new(&relative);
    if !relative.components().all(|c|matches!(c,Component::Normal(_))){return Err("Unsafe application file path.".into());}
    let file=root.join(relative);
    local_directory(file.parent().ok_or("Missing application file directory.")?)?;
    validate_file_mount(&file)?;
    crate::check_regular_file(&file)
}
#[derive(Clone,Copy)]
enum Adapter{Steam,Epic,Gog,Legendary,HeroicEpic,HeroicGog,Itch,Riot,BattleNet,Ea,Amazon,Lutris,XboxGdk,Minecraft}
impl Adapter{
    fn parse(id:&str)->Result<Self,String>{
        match id{"steam"=>Ok(Self::Steam),"epic"=>Ok(Self::Epic),"gog-distribution"=>Ok(Self::Gog),"legendary"=>Ok(Self::Legendary),"heroic-epic"=>Ok(Self::HeroicEpic),"heroic-gog"=>Ok(Self::HeroicGog),"itch"=>Ok(Self::Itch),"riot"=>Ok(Self::Riot),"battle-net"=>Ok(Self::BattleNet),"ea"=>Ok(Self::Ea),"amazon-games"=>Ok(Self::Amazon),"lutris" if cfg!(target_os="linux")=>Ok(Self::Lutris),"xbox-gdk" if cfg!(windows)=>Ok(Self::XboxGdk),"minecraft-java"=>Ok(Self::Minecraft),_=>Err("Unsupported launcher adapter.".into())}
    }
    fn check_root(self,root:&Path)->Result<(),String>{
        local_directory(root)?;
        let name=|p:&Path,n:&str|p.file_name().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case(n));
        let valid=match self{
            Self::Steam=>name(root,"steamapps"),Self::Epic=>name(root,"Manifests"),Self::Gog|Self::Itch|Self::BattleNet|Self::Ea|Self::XboxGdk=>true,
            Self::Amazon=>name(root,"Library"),Self::Lutris=>name(root,"lutris"),Self::Minecraft=>name(root,"versions"),
            Self::Riot=>name(root,"Metadata")&&root.parent().is_some_and(|p|name(p,"Riot Games")),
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
    root_index:usize,diagnostics:BTreeMap<(usize,&'static str),usize>,
}
impl Scan<'_>{
    fn interrupted(&mut self)->bool{
        let reason=if self.cancel.load(Ordering::Acquire){Some("cancelled")}else if Instant::now()>=self.deadline{Some("deadline")}else if self.remaining==0||self.visited>=MAX_ENTRIES{Some("limit")}else{None};
        if let Some(code)=reason{self.complete=false;self.diagnostics.entry((self.root_index,code)).or_insert(1);true}else{false}
    }
    fn reject_as(&mut self,code:&'static str){self.complete=false;self.rejected+=1;*self.diagnostics.entry((self.root_index,code)).or_default()+=1;}
    fn reject(&mut self){self.reject_as("unsupported-evidence");}
}
type Observations=BTreeMap<(String,PathBuf),Option<Candidate>>;
/// Canonicalize at the first reconciliation boundary. Distinct directories are
/// distinct installations; duplicate records of one directory are ambiguous.
fn canonical_candidate(mut row:Candidate)->Result<((String,PathBuf),Candidate),String>{
    local_directory(&row.path)?;
    let canonical=fs::canonicalize(&row.path).map_err(|_|"Application directory unavailable.")?;
    #[cfg(windows)]
    {
        let local=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).filter(|v|v.as_bytes().get(1)==Some(&b':')).ok_or("Invalid local application directory.")?;
        row.path=PathBuf::from(local);
    }
    #[cfg(not(windows))]
    {row.path=canonical.clone();}
    if row.path.to_str().is_none(){return Err("Application path is not representable.".into());}
    Ok(((row.product_id.clone(),canonical),row))
}
fn merge_observation(candidates:&mut Observations,key:(String,PathBuf),row:Option<Candidate>,same_root:bool,scan:&mut Scan<'_>){
    use std::collections::btree_map::Entry;
    match candidates.entry(key){
        Entry::Vacant(slot)=>{slot.insert(row);},
        Entry::Occupied(mut slot)=>{
            if !same_root&&matches!((slot.get().as_ref(),row.as_ref()),(Some(old),Some(new)) if old.build==new.build&&old.name==new.name){return;}
            // Ambiguity is sticky across all selected roots: a later matching
            // manifest cannot resurrect an installation already quarantined.
            slot.insert(None);scan.reject_as("ambiguous");
        }
    }
}
fn inspect_root(adapter:Adapter,root:&Path,scan:&mut Scan<'_>)->Result<Observations,String>{
    adapter.check_root(root)?;
    let mut candidates=Observations::new();
    let mut insert=|result:Result<Candidate,String>,scan:&mut Scan<'_>|{
        match result.and_then(canonical_candidate){
            Ok((key,row))=>merge_observation(&mut candidates,key,Some(row),true,scan),
            Err(error)=>scan.reject_as(error_category(&error)),
        }
    };
    if matches!(adapter,Adapter::Itch){
        if !scan.interrupted(){scan.visited+=1;let result=itch::candidate(root,scan);insert(result,scan);}
    }else if matches!(adapter,Adapter::Ea|Adapter::Amazon|Adapter::Lutris|Adapter::Riot|Adapter::BattleNet|Adapter::XboxGdk|Adapter::Minecraft){
        let rows=match adapter{
            Adapter::Riot=>riot::candidates(root,scan)?,
            Adapter::BattleNet=>battle_net::candidates(root,scan)?,
            Adapter::Ea=>ea::candidates(root,scan)?,
            Adapter::Amazon=>amazon::candidates(root,scan)?,
            Adapter::XboxGdk=>xbox_gdk::candidates(root,scan)?,
            Adapter::Minecraft=>minecraft::candidates(root,scan)?,
            #[cfg(target_os="linux")]
            Adapter::Lutris=>lutris::candidates(root,scan)?,
            _=>unreachable!(),
        };
        for result in rows{insert(result,scan);}
    }else if matches!(adapter,Adapter::Legendary|Adapter::HeroicEpic|Adapter::HeroicGog){
        if scan.interrupted(){return Ok(Observations::new());}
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
            let Ok(entry)=entry else{scan.reject_as("unavailable");continue;};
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
    Ok(candidates)
}
fn inspect_roots_with_libraries(adapter:&str,roots:&[PathBuf],cancel:&AtomicBool,include_library_folders:bool)->Result<StoreInventory,String>{
    let implementation=Adapter::parse(adapter)?;
    if roots.is_empty()||roots.len()>16{return Err("Select between one and sixteen local directories.".into());}
    let mut scan=Scan{cancel,deadline:Instant::now()+Duration::from_secs(10),remaining:MAX_TOTAL,visited:0,complete:true,rejected:0,root_index:0,diagnostics:BTreeMap::new()};
    let mut pending=roots.to_vec();
    if include_library_folders{
        if !matches!(implementation,Adapter::Steam){return Err("Steam library discovery is only available for Steam.".into());}
        // Expand only the original, explicitly selected roots; never follow
        // recursive library references. Apply the same local-directory checks.
        for (index,root) in roots.iter().enumerate(){
            scan.root_index=index+1;
            if scan.interrupted(){break;}
            if implementation.check_root(root).is_err(){scan.reject_as("root-unavailable");continue;}
            let manifest=root.join("libraryfolders.vdf");
            match read_manifest(&manifest,&mut scan.remaining).and_then(|raw|steam::library_roots(&raw)){
                Ok(libraries)=>for library in libraries{
                    if pending.contains(&library){continue;}
                    if pending.len()>=16{scan.reject_as("library-limit");break;}
                    pending.push(library);
                },
                Err(error)=>scan.reject_as(error_category(&error)),
            }
        }
    }
    let mut seen=std::collections::BTreeSet::new();
    let mut candidates=BTreeMap::<(String,PathBuf),Option<Candidate>>::new();
    let mut roots_inspected=0;
    for (index,root) in pending.iter().enumerate(){
        scan.root_index=index+1;
        if scan.interrupted(){break;}
        if implementation.check_root(root).is_err(){scan.reject_as("root-unavailable");continue;}
        let canonical=match fs::canonicalize(root){Ok(v)=>v,Err(_)=>{scan.reject_as("root-unavailable");continue;}};
        if !seen.insert(canonical){continue;}
        match inspect_root(implementation,root,&mut scan){
            Ok(rows)=>{
                roots_inspected+=1;
                for (key,row) in rows{
                    merge_observation(&mut candidates,key,row,false,&mut scan);
                }
            },
            Err(error)=>scan.reject_as(error_category(&error)),
        }
    }
    let mut rows:Vec<_>=candidates.into_values().flatten().collect();
    rows.sort_by(|a,b|a.name.to_lowercase().cmp(&b.name.to_lowercase()).then(a.product_id.cmp(&b.product_id)).then(a.path.cmp(&b.path)));
    let _=scan.interrupted();
    let cancelled=cancel.load(Ordering::Acquire);
    let diagnostics=scan.diagnostics.into_iter().map(|((root_index,code),count)|Diagnostic{root_index,code,count}).collect();
    Ok(StoreInventory{adapter:adapter.into(),rows,complete:scan.complete&&!cancelled,rejected:scan.rejected,cancelled,roots_inspected,diagnostics})
}
#[cfg(test)]
fn inspect_roots(adapter:&str,roots:&[PathBuf],cancel:&AtomicBool)->Result<StoreInventory,String>{
    inspect_roots_with_libraries(adapter,roots,cancel,false)
}
#[cfg(test)]
fn inspect(adapter:&str,root:&Path,cancel:&AtomicBool)->Result<StoreInventory,String>{
    inspect_roots(adapter,&[root.to_path_buf()],cancel)
}
static ACTIVE:OnceLock<crate::request_registry::SingleRequestRegistry>=OnceLock::new();
fn active()->&'static crate::request_registry::SingleRequestRegistry{ACTIVE.get_or_init(Default::default)}
#[tauri::command]
pub async fn inspect_store_inventory(adapter:String,root:String,request_id:String,extra_roots:Option<Vec<String>>,include_library_folders:Option<bool>)->Result<StoreInventory,String>{
    let roots=std::iter::once(root).chain(extra_roots.unwrap_or_default()).collect::<Vec<_>>();
    if roots.len()>16||roots.iter().any(|root|!valid_text(root,4096)){return Err("Invalid manifest directory selection.".into());}
    let roots=roots.into_iter().map(PathBuf::from).collect::<Vec<_>>();
    let lease=active().start(request_id)?;
    let flag=lease.flag.clone();
    let _cancel_on_drop=crate::request_registry::CancelOnDrop(flag.clone());
    let worker=tauri::async_runtime::spawn_blocking(move||{
        let lease=lease;
        let mut result=inspect_roots_with_libraries(&adapter,&roots,&lease.flag,include_library_folders==Some(true))?;
        if lease.flag.load(Ordering::Acquire){result.cancelled=true;result.complete=false;}
        Ok::<_,String>(result)
    });
    match tokio::time::timeout(Duration::from_secs(12),worker).await{
        Ok(result)=>result.map_err(|_|"Launcher inventory worker failed.".to_owned())?,
        Err(_)=>{
            // A blocked filesystem call cannot be killed safely in-process.
            // Keep the worker's lease until it actually exits.
            flag.store(true,Ordering::Release);
            Err("Launcher inventory timed out; the previous worker must finish before retrying.".into())
        }
    }
}
#[tauri::command]
pub fn cancel_store_inventory(request_id:String)->Result<bool,String>{
    active().cancel(&request_id)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(unix)]
    #[test]fn replaced_equal_length_manifest_is_not_current_evidence(){
        let root=std::env::temp_dir().join(format!("updainium-manifest-replace-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        let path=root.join("manifest.json");let replacement=root.join("replacement.json");
        fs::write(&path,b"old").unwrap();
        let file=crate::open_regular_file(&path).unwrap();
        let before=file.metadata().unwrap();
        assert!(crate::regular_file_unchanged(&path,&file,&before));
        fs::write(&replacement,b"new").unwrap();
        fs::rename(&replacement,&path).unwrap();
        assert!(!crate::regular_file_unchanged(&path,&file,&before));
        drop(file);fs::remove_dir_all(root).unwrap();
    }
    #[test]fn diagnostics_are_bounded_and_do_not_export_error_strings(){
        let cancel=AtomicBool::new(false);
        let mut scan=Scan{cancel:&cancel,deadline:Instant::now()+Duration::from_secs(1),remaining:1,visited:0,complete:true,rejected:0,root_index:2,diagnostics:BTreeMap::new()};
        scan.reject_as(error_category("Lutris database has active or unverified journal files; close Lutris before inspection."));
        scan.reject_as(error_category("Manifest unavailable. /private/secret"));
        scan.reject_as(error_category("Manifest unavailable."));
        assert_eq!(scan.rejected,3);
        assert_eq!(scan.diagnostics.get(&(2,"unavailable")),Some(&2));
        assert_eq!(scan.diagnostics.get(&(2,"launcher-busy")),Some(&1));
        assert!(!scan.complete);
    }
    #[test]fn lease_blocks_overlap_and_cancels_only_matching_request(){
        let lease=active().start("fixture-one".into()).unwrap();
        assert!(active().start("fixture-two".into()).is_err());
        assert!(cancel_store_inventory("fixture-two".into()).unwrap());
        assert!(!lease.flag.load(Ordering::Acquire));
        assert!(cancel_store_inventory("fixture-one".into()).unwrap());
        assert!(lease.flag.load(Ordering::Acquire));drop(lease);
        assert!(active().start("fixture-two".into()).is_err());
        assert!(active().start("fixture-one".into()).is_err());
        assert!(active().start("fixture-three".into()).is_ok());
    }
    #[cfg(target_os="linux")]
    #[test]fn scans_independent_libraries_and_verified_payloads(){
        use std::io::Write;
        let root=std::env::temp_dir().join(format!("updainium-launchers-extra-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let cancel=AtomicBool::new(false);
        let one=root.join("one/steamapps");let two=root.join("two/steamapps");
        for library in [&one,&two]{
            fs::create_dir_all(library.join("common/Game")).unwrap();
            fs::write(library.join("appmanifest_42.acf"),r#""AppState" { "appid" "42" "name" "Game" "StateFlags" "4" "installdir" "Game" }"#).unwrap();
        }
        let result=inspect_roots("steam",&[one.clone(),two.clone(),one],&cancel).unwrap();
        assert_eq!(result.rows.len(),2);assert_eq!(result.roots_inspected,2);assert!(result.complete);
        assert_ne!(result.rows[0].path,result.rows[1].path);
        let primary=root.join("one");let secondary=root.join("two");
        fs::write(primary.join("steamapps/libraryfolders.vdf"),format!(r#""libraryfolders" {{ "0" {{ "path" {} }} "1" {{ "path" {} }} }}"#,serde_json::to_string(&primary).unwrap(),serde_json::to_string(&secondary).unwrap())).unwrap();
        let selected=primary.join("steamapps");
        assert_eq!(inspect("steam",&selected,&cancel).unwrap().rows.len(),1);
        let result=inspect_roots_with_libraries("steam",&[selected],&cancel,true).unwrap();assert_eq!(result.rows.len(),2);assert!(result.complete);
        let game=root.join("gog-game");fs::create_dir(&game).unwrap();fs::write(game.join("game.exe"),b"fixture").unwrap();
        let info=serde_json::json!({"gameId":"42","rootGameId":"42","name":"GOG game","buildId":"9","playTasks":[{"isPrimary":true,"type":"FileTask","category":"game","path":"game.exe"}]});
        fs::write(game.join("goggame-42.info"),info.to_string()).unwrap();
        let mut dlc=info.clone();dlc["gameId"]="43".into();fs::write(game.join("goggame-43.info"),dlc.to_string()).unwrap();
        let result=inspect("gog-distribution",&game,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(!result.complete);assert_eq!(result.rows[0].product_id,"42");
        let heroic=root.join("gog_store");fs::create_dir(&heroic).unwrap();
        fs::write(heroic.join("installed.json"),serde_json::json!({"installed":[{"appName":"42","install_path":game,"is_dlc":false},{"appName":"43","install_path":game,"is_dlc":true}]}).to_string()).unwrap();
        let result=inspect("heroic-gog",&heroic,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);
        let legendary=root.join("legendary");fs::create_dir(&legendary).unwrap();
        let installed=serde_json::json!({"app_name":"app42","install_path":game,"title":"Fixture","version":"1","executable":"game.exe","is_dlc":false,"save_path":"private"});
        let mut stale=installed.clone();stale["app_name"]="stale".into();stale["executable"]="missing.exe".into();
        fs::write(legendary.join("installed.json"),serde_json::json!({"app42":installed,"stale":stale}).to_string()).unwrap();
        let result=inspect("legendary",&legendary,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(!result.complete);assert!(!serde_json::to_string(&result).unwrap().contains("save_path"));
        let itch=root.join("itch-game");fs::create_dir_all(itch.join(".itch")).unwrap();fs::write(itch.join("game"),b"fixture").unwrap();
        let receipt=serde_json::json!({"game":{"id":7,"title":"Itch game"},"upload":{"id":8,"type":"default"},"build":{"id":9,"uploadId":8,"gameId":7},"files":["game"]});
        let file=fs::File::create(itch.join(".itch/receipt.json.gz")).unwrap();
        let mut gzip=flate2::write::GzEncoder::new(file,flate2::Compression::default());gzip.write_all(receipt.to_string().as_bytes()).unwrap();gzip.finish().unwrap();
        let result=inspect("itch",&itch,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);assert_eq!(result.rows[0].product_id,"7:8");
        fs::remove_file(itch.join("game")).unwrap();let result=inspect("itch",&itch,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        fs::remove_file(game.join("game.exe")).unwrap();let result=inspect("heroic-gog",&heroic,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
    }
    #[cfg(target_os="linux")]
    #[test]fn rejects_incomplete_launcher_products_and_checks_exact_payloads(){
        let root=std::env::temp_dir().join(format!("updainium-launchers-products-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let cancel=AtomicBool::new(false);
        let epic=root.join("Manifests");fs::create_dir(&epic).unwrap();let game=root.join("EpicGame");fs::create_dir(&game).unwrap();fs::write(game.join("app"),b"fixture").unwrap();
        let base=serde_json::json!({"AppName":"Fixture","DisplayName":"Epic game","InstallLocation":game,"LaunchExecutable":"app","bIsIncompleteInstall":false,"bIsApplication":true,"bIsExecutable":true,"bNeedsValidation":false,"MainGameAppName":""});
        let file=epic.join("first.item");
        for (field,value) in [("MainGameAppName",serde_json::json!("Different")),("bIsApplication",serde_json::json!(false)),("bIsExecutable",serde_json::json!(false)),("bNeedsValidation",serde_json::json!(true))]{
            let mut manifest=base.clone();manifest[field]=value;fs::write(&file,manifest.to_string()).unwrap();
            let result=inspect("epic",&epic,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        }
        fs::write(&file,base.to_string()).unwrap();
        let result=inspect("epic",&epic,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);
        let metadata=root.join("Riot Games/Metadata");let product=metadata.join("valorant.live");fs::create_dir_all(&product).unwrap();
        let valorant=root.join("VALORANT/live");fs::create_dir_all(valorant.join("ShooterGame/Binaries/Win64")).unwrap();
        fs::write(valorant.join("VALORANT.exe"),b"fixture").unwrap();
        let settings=product.join("valorant.live.product_settings.yaml");
        fs::write(&settings,format!("install:\n  globals:\n    product_install_full_path: {}\n    unrelated: ignored\n",serde_json::to_string(&valorant).unwrap())).unwrap();
        let result=inspect("riot",&metadata,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        fs::write(valorant.join("ShooterGame/Binaries/Win64/VALORANT-Win64-Shipping.exe"),b"fixture").unwrap();
        let result=inspect("riot",&metadata,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);assert_eq!(result.rows[0].product_id,"valorant.live");
        let wow=root.join("World of Warcraft");fs::create_dir_all(wow.join("_retail_")).unwrap();
        let info=wow.join(".build.info");
        fs::write(&info,"Product!STRING:0|Active!DEC:1|Version!STRING:0\nwow|1|1.2.3\nwow_classic|0|4.5\n").unwrap();
        fs::write(wow.join("_retail_/WowClassic.exe"),b"fixture").unwrap();
        let result=inspect("battle-net",&wow,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        fs::write(wow.join("_retail_/Wow.exe"),b"fixture").unwrap();
        let result=inspect("battle-net",&wow,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);assert_eq!(result.rows[0].build.as_deref(),Some("1.2.3"));
        let diablo=root.join("Diablo IV");fs::create_dir(&diablo).unwrap();
        fs::write(diablo.join(".build.info"),"Product|Active|Version\nfenris|1|1.2.3\n").unwrap();
        fs::write(diablo.join("D2R.exe"),b"fixture").unwrap();
        assert!(inspect("battle-net",&diablo,&cancel).unwrap().rows.is_empty());
        fs::write(diablo.join("Diablo IV.exe"),b"fixture").unwrap();
        let result=inspect("battle-net",&diablo,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert_eq!(result.rows[0].product_id,"fenris");assert!(result.complete);
        fs::write(&info,"Product|Active|Version\nwow|1|1\nwow|1|2\n").unwrap();
        let result=inspect("battle-net",&wow,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
    }
    #[cfg(target_os="linux")]
    #[test]fn scans_distinct_minecraft_versions_and_rejects_partial_cache(){
        let root=std::env::temp_dir().join(format!("updainium-minecraft-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let versions=root.join("versions");
        let sha="a".repeat(40);
        for id in ["1.21.7","1.21.8","1.21.9"]{
            let version=versions.join(id);fs::create_dir_all(&version).unwrap();
            let manifest=serde_json::json!({"id":id,"type":"release","mainClass":"net.minecraft.client.main.Main","downloads":{"client":{"size":32,"sha1":sha,"url":format!("https://piston-data.mojang.com/v1/objects/{sha}/client.jar")}}});
            fs::write(version.join(format!("{id}.json")),manifest.to_string()).unwrap();
            fs::write(version.join(format!("{id}.jar")),vec![0u8;if id=="1.21.9"{31}else{32}]).unwrap();
        }
        let cancel=AtomicBool::new(false);
        let result=inspect("minecraft-java",&versions,&cancel).unwrap();
        assert_eq!(result.rows.len(),2);assert_eq!(result.rejected,1);assert!(!result.complete);
        assert!(result.rows.iter().all(|row|row.product_id=="minecraft-java"));
        assert_ne!(result.rows[0].path,result.rows[1].path);
        fs::write(versions.join("1.21.9/1.21.9.jar"),[0u8;32]).unwrap();
        let result=inspect("minecraft-java",&versions,&cancel).unwrap();
        assert_eq!(result.rows.len(),3);assert!(result.complete);
        assert!(!serde_json::to_string(&result).unwrap().contains("piston-data"));
    }
    #[cfg(target_os="linux")]
    #[test]fn scans_ea_and_amazon_with_exact_payloads(){
        let root=std::env::temp_dir().join(format!("updainium-launchers-ea-amazon-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let cancel=AtomicBool::new(false);
        let ea=root.join("EA Game");fs::create_dir_all(ea.join("__Installer")).unwrap();
        let data=ea.join("__Installer/installerdata.xml");
        fs::write(&data,r"<DiPManifest><contentIDs><contentID>OFB-EAST:42</contentID></contentIDs><runtime><filePath>[INSTALLDIR]\Game.exe</filePath></runtime></DiPManifest>").unwrap();
        let result=inspect("ea",&ea,&cancel).unwrap();assert!(result.rows.is_empty());assert!(!result.complete);
        fs::write(ea.join("Game.exe"),b"fixture").unwrap();
        let result=inspect("ea",&ea,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);assert_eq!(result.rows[0].product_id,"OFB-EAST:42");
        fs::write(&data,r"<DiPManifest><contentIDs><contentID>42</contentID></contentIDs><runtime><filePath>[INSTALLDIR]\..\outside.exe</filePath></runtime></DiPManifest>").unwrap();
        fs::write(root.join("outside.exe"),b"fixture").unwrap();
        assert!(inspect("ea",&ea,&cancel).unwrap().rows.is_empty());
        let library=root.join("Library");let metadata=library.join("__InstallData__/Fixture");let game=library.join("Fixture");
        fs::create_dir_all(&metadata).unwrap();fs::create_dir_all(&game).unwrap();
        fs::write(game.join("game.exe"),b"fixture").unwrap();
        fs::write(game.join("fuel.json"),r#"{"Main":{"Command":"game.exe","Args":["private"]},"PostInstall":[{"Command":"never run"}]}"#).unwrap();
        let product=metadata.join("product_data.json");
        fs::write(&product,r#"{"ProductId":"abc123","InstalledVersion":"1","State":"Downloading"}"#).unwrap();
        assert!(inspect("amazon-games",&library,&cancel).unwrap().rows.is_empty());
        fs::write(&product,r#"{"ProductId":"abc123","InstalledVersion":"1","State":"Installed"}"#).unwrap();
        let result=inspect("amazon-games",&library,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(result.complete);
        assert!(!serde_json::to_string(&result).unwrap().contains("private"));
        fs::remove_file(game.join("game.exe")).unwrap();
        assert!(inspect("amazon-games",&library,&cancel).unwrap().rows.is_empty());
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
        let other=root.join("EpicGameCopy");fs::create_dir(&other).unwrap();fs::write(other.join("app"),b"fixture").unwrap();
        let mut copy=manifest.clone();copy["InstallLocation"]=serde_json::json!(other);
        fs::write(epic.join("second.item"),copy.to_string()).unwrap();
        let result=inspect("epic",&epic,&cancel).unwrap();assert_eq!(result.rows.len(),2);assert!(result.complete);
        fs::write(epic.join("third.item"),manifest.to_string()).unwrap();
        let result=inspect("epic",&epic,&cancel).unwrap();assert_eq!(result.rows.len(),1);assert!(!result.complete);assert_eq!(result.rows[0].path,other);
        let another=root.join("another/Manifests");fs::create_dir_all(&another).unwrap();
        fs::write(another.join("first.item"),manifest.to_string()).unwrap();
        let result=inspect_roots("epic",&[epic.clone(),another.clone()],&cancel).unwrap();
        assert_eq!(result.rows.len(),1);assert!(!result.complete);assert_eq!(result.rows[0].path,other);
        let result=inspect_roots("epic",&[another,epic],&cancel).unwrap();
        assert_eq!(result.rows.len(),1);assert!(!result.complete);assert_eq!(result.rows[0].path,other);
        cancel.store(true,Ordering::Release);let result=inspect("steam",&steam,&cancel).unwrap();assert!(result.cancelled);assert!(result.rows.is_empty());assert!(!result.complete);
    }
}

