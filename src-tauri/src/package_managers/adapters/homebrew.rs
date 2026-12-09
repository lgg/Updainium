use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="brew";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Resolve{id,source}=>{
            let (flag,source)=match source.as_str(){"formula"=>("--formula","formula"),"cask"=>("--cask","cask"),_=>return Err("Invalid Homebrew source.".into())};
            if !super::super::query::valid_resolve_id("homebrew",id){return Err("Invalid Homebrew package name.".into());}
            vec![plan("brew",&["info","--json=v2",flag,id],Output::BrewResolve,Some(source),Some("prefix"))]
        },
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewInventory,None,Some("prefix"))],
        ManagerQuery::Updates=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewUpdates,None,Some("prefix"))],
        ManagerQuery::Search{query}=>vec![plan("brew",&["search","--formula",query],Output::BrewSearch,Some("formula"),Some("prefix")),plan("brew",&["search","--cask",query],Output::BrewSearch,Some("cask"),Some("prefix"))],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "homebrew" if matches!(id.source.as_str(),"formula"|"cask") && id.scope=="prefix" && id.variant.is_none() && id.id.split('/').count()==3=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});push(if id.source=="formula"{"--formula"}else{"--cask"});push(&id.id);
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
