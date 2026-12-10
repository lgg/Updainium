//! Bounded, read-only launcher evidence from explicitly selected manifest directories.
use serde::Serialize;
use std::{collections::BTreeMap,fs,io::Read,path::{Component,Path,PathBuf},time::{Duration,Instant}};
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
fn inspect(adapter:&str,root:&Path)->Result<StoreInventory,String>{
    let expected=match adapter{"steam"=>"steamapps","epic"=>"Manifests",_=>return Err("Unsupported launcher adapter.".into())};
    if !root.file_name().and_then(|n|n.to_str()).is_some_and(|n|n.eq_ignore_ascii_case(expected)){return Err(format!("Select the {expected} directory."));}
    local_directory(root)?;
    let deadline=Instant::now()+Duration::from_secs(10);
    let mut complete=true;let mut rejected=0;let mut remaining=MAX_TOTAL;
    let mut candidates=BTreeMap::<String,Option<Candidate>>::new();
    let entries=fs::read_dir(root).map_err(|_|"Manifest directory unavailable.")?;
    for (index,entry) in entries.enumerate(){
        if index>=MAX_ENTRIES||Instant::now()>=deadline||remaining==0{complete=false;break;}
        let Ok(entry)=entry else{complete=false;continue;};
        let name=entry.file_name();let Some(name)=name.to_str() else{continue;};
        if !(match adapter{"steam"=>steam::manifest_name(name).is_some(),"epic"=>epic::manifest_name(name),_=>false}){continue;}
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
    Ok(StoreInventory{adapter:adapter.into(),rows,complete,rejected})
}
#[tauri::command]
pub async fn inspect_store_inventory(adapter:String,root:String)->Result<StoreInventory,String>{
    if root.len()>4096||root.chars().any(char::is_control){return Err("Invalid manifest directory.".into());}
    tauri::async_runtime::spawn_blocking(move||inspect(&adapter,Path::new(&root))).await.map_err(|_|"Launcher inventory worker failed.".into())?
}
