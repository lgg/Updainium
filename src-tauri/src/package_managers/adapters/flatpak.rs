use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="flatpak";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>["user","system"].iter().map(|scope|plan("flatpak",&["list","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f,commit:f"],Output::Flatpak,None,Some(*scope))).collect(),
        ManagerQuery::Updates=>["user","system"].iter().map(|scope|plan("flatpak",&["remote-ls","--updates","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f,commit:f"],Output::Flatpak,None,Some(*scope))).collect(),
        ManagerQuery::Search{query}=>["user","system"].iter().map(|scope|plan("flatpak",&["search",if *scope=="user"{"--user"}else{"--system"},"--columns=application:f,version:f,branch:f,remotes:f",query],Output::FlatpakSearch,None,Some(*scope))).collect(),
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "flatpak" if matches!(id.scope.as_str(),"user"|"system") && id.id.contains('.') && !id.id.contains('/') && !id.source.contains('/') => {
            let variant=id.variant.as_deref().ok_or("Flatpak requires exact architecture and branch.")?;
            if variant.split('/').count()!=2{return Err("Invalid Flatpak reference.".into());}
            let reference=format!("app/{}/{}",id.id,variant);
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"update",Kind::Uninstall=>"uninstall"});
            push(if id.scope=="user"{"--user"}else{"--system"});push("--noninteractive");push("--assumeyes");
            if request.kind==Kind::Install{push(&id.source);}
            push(&reference);
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
