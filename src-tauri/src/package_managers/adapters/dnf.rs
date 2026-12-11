use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="dnf5"{"dnf5"}else{"dnf"};
    let _=major;
    let format=if executable=="dnf5"{"%{name}.%{arch}\t%{evr}\n"}else{"%{name}.%{arch}\t%{evr}"};
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("rpm",&["-qa","--qf","%{NAME}.%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n"],Output::RpmInventory,Some("rpm"),Some("system"))],
        ManagerQuery::Updates=>vec![plan(executable,&["--cacheonly","repoquery","--upgrades","--queryformat",format],Output::RpmInventory,Some("rpm"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan(executable,&["--cacheonly","repoquery","--available","--queryformat",format,&format!("*{query}*")],Output::RpmInventory,Some("rpm"),Some("system"))],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "dnf" if id.source=="rpm"&&id.scope=="system"&&id.variant.is_none()&&!id.id.contains('/')&&matches!(request.kind,Kind::Install|Kind::Update)=>{
            let (name,arch)=id.id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
            if name.is_empty()||arch.is_empty()||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b))||!arch.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("Invalid RPM identity.".into());}
            let target=if request.kind==Kind::Install{request.options.as_ref().and_then(|v|v.install_version.as_deref())}else{request.target.as_deref()}.ok_or("Missing approved RPM version.")?;
            let (epoch,evr)=target.split_once(':').ok_or("RPM version requires epoch.")?;
            if epoch.is_empty()||!epoch.bytes().all(|b|b.is_ascii_digit())||!evr.contains('-')||evr.contains(':'){return Err("Invalid exact RPM version.".into());}
            push("--assumeyes");push(if request.kind==Kind::Install{"install"}else{"upgrade"});push(&format!("{name}-{target}.{arch}"));
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
