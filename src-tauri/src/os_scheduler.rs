//! Device-local scheduler authorization. No imported settings can grant this binding.
use serde::{Deserialize,Serialize};
use std::{fs,path::{Path,PathBuf}};
#[derive(Serialize,Deserialize,Clone,Debug)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Binding{pub schema:u32,pub enabled:bool,pub backend:String,pub executable:PathBuf,pub cache:PathBuf,pub config:PathBuf}
pub(crate) const FILE:&str="os-scheduler.json";
pub(crate) fn load(config:&Path)->Result<Option<Binding>,String>{
    let path=config.join(FILE);
    match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Cannot inspect scheduler binding.".into()),Ok(m) if !m.is_file()||m.len()>16*1024=>return Err("Invalid scheduler binding.".into()),_=>{}}
    crate::check_regular_file(&path)?;
    let raw=fs::read_to_string(path).map_err(|_|"Cannot read scheduler binding.")?;
    let binding:Binding=serde_json::from_str(&raw).map_err(|_|"Invalid scheduler binding.")?;
    if binding.schema!=1||!binding.cache.is_absolute()||!binding.executable.is_absolute()||!binding.config.is_absolute(){return Err("Invalid scheduler binding.".into());}
    Ok(Some(binding))
}
pub(crate) fn authorized_cache(config:&Path)->Result<Option<PathBuf>,String>{
    let Some(binding)=load(config)?else{return Ok(None)};
    if !binding.enabled{return Ok(None);}
    if !matches!(binding.backend.as_str(),"task-scheduler"|"launchd"|"systemd-user"){return Err("Unknown scheduler backend.".into());}
    let current=std::env::current_exe().and_then(fs::canonicalize).map_err(|_|"Cannot verify scheduler executable.")?;
    if current!=binding.executable||fs::canonicalize(config).ok().as_ref()!=Some(&binding.config)||fs::canonicalize(&binding.cache).ok().as_ref()!=Some(&binding.cache){return Err("Scheduler registration binding changed.".into());}
    Ok(Some(binding.cache))
}
