use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="dnf5"{"dnf5"}else{"dnf"};
    let format=if major==Some(5)||executable=="dnf5"{"%{name}.%{arch}\t%{evr}\t%{repoid}\\n"}else{"%{name}.%{arch}\t%{evr}\t%{repoid}"};
    let origin_format=format.replace("%{repoid}","%{from_repo}");
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("rpm",&["-qa","--qf","%{NAME}.%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n"],Output::RpmInventory,Some("rpm"),Some("system")),plan(executable,&["--cacheonly","--quiet","repoquery","--installed","--queryformat",&origin_format],Output::RpmOrigin,Some("rpm"),Some("system"))],
        ManagerQuery::Updates=>vec![plan(executable,&["--cacheonly","--quiet","repoquery","--upgrades","--queryformat",format],Output::RpmRepository,Some("rpm"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan(executable,&["--cacheonly","--quiet","repoquery","--available","--queryformat",format,&format!("*{query}*")],Output::RpmRepository,Some("rpm"),Some("system"))],
    })
}

use super::super::actions::{NativeActionRequest,Kind};
pub(in crate::package_managers) fn protected_name(name:&str)->bool{
    ["kernel","dnf","dnf5","rpm","glibc","systemd","libdnf","libdnf5","grub","grub2","shim","filesystem","basesystem","setup","bash","coreutils","sudo","polkit","selinux-policy","dracut","fedora-release","redhat-release","centos-stream-release","rocky-release","almalinux-release"].iter().any(|base|name==*base||name.strip_prefix(*base).is_some_and(|v|v.starts_with('-')))
}
pub(in crate::package_managers) fn version_target(id:&str,version:&str,include_epoch:bool)->Result<String,String>{
    let (name,arch)=id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
    if name.is_empty()||!name.as_bytes()[0].is_ascii_alphanumeric()||arch.is_empty()||!arch.as_bytes()[0].is_ascii_alphanumeric()||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b))||!arch.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("Invalid RPM identity.".into());}
    let (epoch,evr)=version.split_once(':').ok_or("RPM version requires epoch.")?;
    let (v,release)=evr.rsplit_once('-').ok_or("RPM version requires release.")?;
    if epoch.is_empty()||!epoch.bytes().all(|b|b.is_ascii_digit())||epoch.parse::<u32>().is_err()||
       [v,release].iter().any(|part|part.is_empty()||!part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+~".contains(&b))){return Err("Invalid exact RPM version.".into());}
    Ok(if include_epoch{format!("{name}-{epoch}:{v}-{release}.{arch}")}else{format!("{name}-{v}-{release}.{arch}")})
}
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "dnf" if id.source=="rpm"&&id.scope=="system"&&id.variant.is_none()&&!id.id.contains('/')=>{
            let (name,_)=id.id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
            if protected_name(name){return Err("Use the native system update workflow for core RPM packages.".into());}
            let target=match request.kind{Kind::Install=>request.options.as_ref().and_then(|v|v.install_version.as_deref()),Kind::Update=>request.target.as_deref(),Kind::Uninstall=>request.expected_installed.as_deref()}.ok_or("Missing approved RPM version.")?;
            let spec=version_target(&id.id,target,request.kind!=Kind::Uninstall)?;
            if request.kind==Kind::Uninstall{push("-e");push("--");push(&spec);}
            else{push("--assumeyes");push("--setopt=allow_vendor_change=False");push("--setopt=obsoletes=False");push(if request.kind==Kind::Install{"install"}else{"upgrade"});push(&spec);}

        },
        _=>return Err("This package scope or operation is not supported by the adapter.".into()),
    }
    Ok(out)
}
