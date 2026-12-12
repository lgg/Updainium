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

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "scoop" if matches!(id.scope.as_str(),"user"|"machine") && id.variant.is_none() && !id.id.contains('/') && !id.source.contains('/') && !id.id.eq_ignore_ascii_case("scoop")=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"update",Kind::Uninstall=>"uninstall"});
            if request.kind==Kind::Install{push(&format!("{}/{}",id.source,id.id));}else{push(&id.id);}
            if id.scope=="machine"{push("--global");}
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
