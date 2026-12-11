use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="port";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("port",&["-q","installed","active"],Output::Macports,Some("macports"),Some("prefix"))],
        ManagerQuery::Updates=>vec![plan("port",&["-q","outdated"],Output::ArrowUpdates,Some("macports"),Some("prefix"))],
        ManagerQuery::Search{query}=>vec![plan("port",&["-q","search","--name","--line",query],Output::MacportsSearch,Some("macports"),Some("prefix"))],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "macports" if id.source=="macports"&&id.scope=="prefix"&&id.variant.is_none()&&!id.id.contains('/')=>{
            push("-N");push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});push(&id.id);
            if request.kind==Kind::Uninstall{
                let version=request.expected_installed.as_deref().filter(|v|super::super::query::macports_base(v).is_some()).ok_or("Missing exact MacPorts version and revision.")?;
                push(&format!("@{version}"));
            }
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
