use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="scoop.ps1"{"scoop.ps1"}else{"scoop.exe"};
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan(executable,&["export"],Output::Scoop, None,None)],
        ManagerQuery::Updates if executable=="scoop.ps1"=>vec![plan(executable,&["export"],Output::ScoopBaseline,None,None),plan(executable,&["status","--local"],Output::ScoopUpdates,None,None)],
        ManagerQuery::Search{query} if executable=="scoop.ps1"=>vec![plan(executable,&["search",query],Output::ScoopSearch,None,None)],
        _=>return Err("Structured Scoop queries require the installed PowerShell shim.".into()),
    })
}
