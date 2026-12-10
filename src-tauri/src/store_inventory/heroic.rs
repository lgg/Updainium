//! Heroic GOG install list plus independent GOG installation-file evidence.
use super::{Candidate,gog,valid_text};
use serde::Deserialize;
use std::{path::PathBuf,sync::atomic::{AtomicBool,Ordering},time::Instant};
#[derive(Deserialize)]
struct InstallList{installed:Vec<Game>}
#[derive(Deserialize)]
struct Game{
    #[serde(rename="appName")] app_name:String,
    install_path:String,is_dlc:bool,
}
pub(super) fn candidates(raw:&str,remaining:&mut u64,cancel:&AtomicBool,deadline:Instant)->Result<Vec<Result<Candidate,String>>,String>{
    let data:InstallList=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Heroic GOG install list.")?;
    if data.installed.len()>super::MAX_ENTRIES{return Err("Heroic inventory limit exceeded.".into());}
    let mut rows=Vec::new();
    for game in data.installed{
        if cancel.load(Ordering::Acquire)||Instant::now()>=deadline||*remaining==0{rows.push(Err("Heroic inventory interrupted.".into()));break;}
        if game.is_dlc{continue;}
        if !valid_text(&game.install_path,4096){rows.push(Err("Invalid Heroic installation path.".into()));continue;}
        rows.push(gog::exact(&PathBuf::from(game.install_path),&game.app_name,remaining));
    }
    Ok(rows)
}
