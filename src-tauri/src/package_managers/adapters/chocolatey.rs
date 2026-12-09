use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="choco.exe";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>{
                let args=match major {Some(1)=>vec!["list","--local-only","--limit-output","--no-progress"],Some(2)=>vec!["list","--limit-output","--no-progress"],_=>return Err("Unsupported Chocolatey major version.".into())};
                vec![plan(executable,&args,Output::Pipe,Some("local"),Some("prefix"))]
            },
        ManagerQuery::Updates=>vec![plan("choco.exe",&["outdated","--limit-output","--no-progress"],Output::ChocolateyUpdates,Some("local"),Some("prefix"))],
        ManagerQuery::Search{query}=>vec![plan("choco.exe",&["search",query,"--limit-output","--no-progress"],Output::Pipe,None,None)],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "chocolatey" if id.source=="local"&&id.scope=="prefix"&&id.variant.is_none()&&!id.id.contains('/')&&!id.id.eq_ignore_ascii_case("chocolatey")&&request.kind!=Kind::Install=>{
            push(if request.kind==Kind::Update{"upgrade"}else{"uninstall"});push(&id.id);push("--version");push(if request.kind==Kind::Update{request.target.as_deref()}else{request.expected_installed.as_deref()}.ok_or("Missing approved version.")?);if request.kind==Kind::Update{push("--skip-if-not-installed");}push("--yes");push("--no-progress");
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
