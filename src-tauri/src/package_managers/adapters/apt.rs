use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="apt-get";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Resolve{id,source}=>{
            if source!="apt"||!super::super::query::valid_resolve_id("apt",id){return Err("Invalid APT package name.".into());}
            vec![plan("apt-cache",&["--no-all-versions","show",id],Output::AptResolve,Some("apt"),Some("system"))]
        },
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("dpkg-query",&["-W","-f=${Package}:${Architecture}\t${Version}\t${db:Status-Abbrev}\n"],Output::AptInstalled,Some("apt"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("apt",&["list","--upgradable"],Output::AptUpdates,Some("apt"),Some("system"))],
        ManagerQuery::Search{query}=>{
                    let pattern=query.replace('.',"\\.").replace('+',"\\+");
                    vec![plan("apt-cache",&["search","--names-only",&pattern],Output::AptSearch,Some("apt"),Some("system"))]
                },
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "apt" if id.source=="apt" && id.scope=="system" && id.variant.is_none() && id.id.split(':').count()==2 && !id.id.contains('/') && matches!(request.kind,Kind::Install|Kind::Update)=>{
            let target=if request.kind==Kind::Install{request.options.as_ref().and_then(|o|o.install_version.as_deref())}else{request.target.as_deref()}.ok_or("An exact APT version is required.")?;
            push("--assume-yes");push("--no-remove");push("install");
            push(if request.kind==Kind::Install{"--no-upgrade"}else{"--only-upgrade"});
            push(&format!("{}={}",id.id,target));
        },
        "apt" if id.source=="apt" && id.scope=="system" && id.variant.is_none() && id.id.split(':').count()==2 && !id.id.contains('/') && request.kind==Kind::Uninstall=>{
            push("--remove");push("--");push(&id.id);
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
