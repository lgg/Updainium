use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="winget.exe";
    let _=(primary_name,major);
    let source=match manager{"winget"=>"winget","msstore"=>"msstore",_=>return Err("Unsupported WinGet source.".into())};
    Ok(match request{
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--source",source,"--scope",scope,"--disable-interactivity"],Output::Winget,Some(source),Some(*scope))).collect(),
        ManagerQuery::Updates=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--upgrade-available","--source",source,"--scope",scope,"--disable-interactivity"],Output::WingetUpdates,Some(source),Some(*scope))).collect(),
        ManagerQuery::Resolve{..}=>return Err("Package resolution is not supported by this manager.".into()),
        ManagerQuery::Exact{id,scope,updates}=>{
            let identity=super::super::actions::Identity{manager:manager.into(),id:id.clone(),source:source.into(),scope:scope.clone(),variant:None};
            if !super::valid_identity(&identity){return Err("Invalid exact WinGet query.".into());}
            let scope=if scope=="user"{"user"}else{"machine"};
            let mut query=plan(executable,&["list","--id",id,"--exact","--source",source,"--scope",scope,"--disable-interactivity"],if *updates{Output::WingetUpdates}else{Output::Winget},Some(source),Some(scope));
            if *updates{query.args.push("--upgrade-available".into());}
            vec![query]
        },
        ManagerQuery::Search{query}=>vec![plan("winget.exe",&["search","--query",query,"--source",source,"--disable-interactivity"],Output::Winget,Some(source),None)],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "msstore" if id.source=="msstore"&&id.scope=="user"&&id.variant.is_none()=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});
            push("--id");push(&id.id);push("--exact");push("--source");push("msstore");push("--scope");push("user");
            if request.kind==Kind::Install{push("--no-upgrade");}else{push("--version");push(if request.kind==Kind::Update{request.target.as_deref()}else{request.expected_installed.as_deref()}.ok_or("Missing approved Store version.")?);}
            push("--authentication-mode");push("interactive");
        },
        "winget" if id.source=="winget" && matches!(id.scope.as_str(),"user"|"machine") && id.variant.is_none() && !id.id.contains('/')=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});push("--id");push(&id.id);push("--exact");push("--source");push("winget");push("--scope");push(&id.scope);
            if request.kind==Kind::Install{push("--no-upgrade");if let Some(location)=request.options.as_ref().and_then(|v|v.install_location.as_deref()){push("--location");push(location);}if let Some(version)=request.options.as_ref().and_then(|v|v.install_version.as_deref()){push("--version");push(version);}}else{push("--version");push(if request.kind==Kind::Update{request.target.as_deref()}else{request.expected_installed.as_deref()}.ok_or("Missing approved version.")?);}
            if request.kind!=Kind::Uninstall{if let Some(architecture)=request.options.as_ref().and_then(|v|v.architecture.as_deref()).filter(|v|*v!="auto"){push("--architecture");push(architecture);}}
            if request.options.as_ref().and_then(|v|v.interactive)==Some(true){push("--interactive");}else{push("--disable-interactivity");}
        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn exact_query_uses_the_shared_identity_contract(){
        let id=format!("Vendor.{}","A".repeat(240));
        let query=ManagerQuery::Exact{id:id.clone(),scope:"user".into(),updates:false};
        let plan=plans("winget",Path::new("winget.exe"),&query,None).unwrap();
        assert!(plan[0].args.windows(2).any(|pair|pair[0]=="--id"&&pair[1]==id));
        for id in ["--help","Vendor App","Vendor/App"]{
            let query=ManagerQuery::Exact{id:id.into(),scope:"user".into(),updates:false};
            assert!(plans("winget",Path::new("winget.exe"),&query,None).is_err());
        }
        let query=ManagerQuery::Exact{id:"A".repeat(257),scope:"user".into(),updates:false};
        assert!(plans("winget",Path::new("winget.exe"),&query,None).is_err());
    }
}
