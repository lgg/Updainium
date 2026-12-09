use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="snap";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("snap",&["list","--color=never","--unicode=never"],Output::Snap,Some("snap"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("snap",&["refresh","--list","--color=never","--unicode=never"],Output::SnapUpdates,Some("snap"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan("snap",&["find","--color=never","--unicode=never",query],Output::SnapSearch,Some("snap"),Some("system"))],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "snap" if id.source=="snap" && id.scope=="system" && id.variant.is_none() && id.id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-') && id.id.len()<=40 && id.id.bytes().any(|b|b.is_ascii_lowercase()) && !id.id.starts_with('-') && !id.id.ends_with('-') && !id.id.contains("--")=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"refresh",Kind::Uninstall=>"remove"});push(&id.id);
            if request.kind==Kind::Install{if let Some(channel)=request.options.as_ref().and_then(|v|v.channel.as_deref()){push(&format!("--channel={channel}"));}}
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
