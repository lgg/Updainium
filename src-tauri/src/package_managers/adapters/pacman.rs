use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="pacman";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("pacman",&["-Qn"],Output::Words,Some("pacman"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("pacman",&["-Qu","--color","never"],Output::ArrowUpdates,Some("pacman"),Some("system"))],
        ManagerQuery::Search{query}=>{
                    let pattern=query.replace('.',"\\.").replace('+',"\\+");
                    vec![plan("pacman",&["-Ss","--color","never",&pattern],Output::PacmanSearch,None,Some("system"))]
                },
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "pacman" if id.source=="pacman"&&id.scope=="system"&&id.variant.is_none()&&!id.id.contains('/')&&request.kind==Kind::Uninstall=>{push("-R");push("--noconfirm");push(&id.id);},
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
