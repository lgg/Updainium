//! GOG distribution evidence, not proof of Galaxy-managed ownership.
use super::{Candidate,local_directory,valid_text,checked_relative_file,read_manifest};
use serde::Deserialize;
use std::path::Path;

pub(super) fn game_id(value:&str)->bool{
    !value.is_empty()&&value.len()<=20&&value.bytes().all(|b|b.is_ascii_digit())&&!value.starts_with('0')
}
pub(super) fn manifest_name(name:&str)->Option<&str>{
    let id=name.strip_prefix("goggame-")?.strip_suffix(".info")?;
    game_id(id).then_some(id)
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Info{
    game_id:String,root_game_id:String,name:String,build_id:Option<String>,play_tasks:Vec<Task>,
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Task{
    #[serde(default)] is_primary:bool,
    #[serde(rename="type")] kind:String,
    category:Option<String>,path:Option<String>,
}
pub(super) fn candidate(root:&Path,filename:&str,raw:&str)->Result<Candidate,String>{
    let id=manifest_name(filename).ok_or("Invalid GOG metadata filename.")?;
    let info:Info=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid GOG metadata.")?;
    if info.game_id!=id||info.root_game_id!=id||!valid_text(&info.name,256)||info.play_tasks.len()>128{return Err("Not an independently installed GOG product.".into());}
    let mut tasks=info.play_tasks.iter().filter(|t|t.is_primary&&t.kind=="FileTask"&&matches!(t.category.as_deref(),Some("game"|"launcher")));
    let task=tasks.next().ok_or("GOG primary local application file is unavailable.")?;
    if tasks.next().is_some(){return Err("Ambiguous GOG primary tasks.".into());}
    local_directory(root)?;
    checked_relative_file(root,task.path.as_deref().ok_or("Missing GOG application file.")?)?;
    Ok(Candidate{product_id:id.into(),name:info.name,path:root.into(),build:info.build_id.filter(|v|valid_text(v,256))})
}
pub(super) fn exact(root:&Path,id:&str,remaining:&mut u64)->Result<Candidate,String>{
    if !game_id(id){return Err("Invalid GOG identity.".into());}
    local_directory(root)?;
    let name=format!("goggame-{id}.info");
    let raw=read_manifest(&root.join(&name),remaining)?;
    candidate(root,&name,&raw)
}
