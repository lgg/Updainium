//! Explicit native operations. A manager's success exit alone does not establish package state.
use super::{directories,require_enabled,query::{self,ManagerQuery,QueryResult},MANAGERS};
use std::path::Path;
use serde::{Deserialize,Serialize};
use std::{process::Stdio,sync::Mutex};

static ACTION:Mutex<()>=Mutex::new(());
#[derive(Debug,Clone,PartialEq,Eq,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Identity {manager:String,id:String,source:String,scope:String,variant:Option<String>}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Deserialize)]
#[serde(rename_all="camelCase")]
pub enum Kind {Install,Update,Uninstall}
#[derive(Debug,Clone,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct NativeActionRequest {
    source_id:String,
    identity:Identity,
    kind:Kind,
    expected_installed:Option<String>,
    target:Option<String>,
    options:Option<NativeOptions>,
}
#[derive(Debug,Clone,Default,PartialEq,Eq,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct NativeOptions{architecture:Option<String>,interactive:Option<bool>,install_version:Option<String>,channel:Option<String>,install_location:Option<String>}
fn valid_install_location(value:&str)->bool{
    let b=value.as_bytes();
    if b.len()<4||b.len()>240||!b[0].is_ascii_alphabetic()||b[1]!=b':'||!matches!(b[2],b'\\'|b'/')||value.chars().any(|c|c.is_control()||"<>:\"|?*".contains(c)&&c!=':')||value[3..].contains(':'){return false;}
    value[3..].split(['\\','/']).all(|part|!part.is_empty()&&part!="."&&part!=".."&&!part.ends_with(['.',' '])&&!matches!(part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase().as_str(),"CON"|"PRN"|"AUX"|"NUL"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9"))
}
fn valid_channel(value:&str)->bool{
    value.len()<=128&&value.split_once('/').is_some_and(|(track,risk)|!track.is_empty()&&track.as_bytes()[0].is_ascii_alphanumeric()&&track.bytes().all(|b|b.is_ascii_alphanumeric()||b".-".contains(&b))&&matches!(risk,"stable"|"candidate"|"beta"|"edge"))
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct NativeActionResult {outcome:&'static str,installed_version:Option<String>,message:String}

fn safe(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&
        value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@:/-".contains(&b))&&
        !value.split('/').any(|p|p=="."||p=="..")
}
fn version_safe(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&!value.starts_with('-')&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b".+~:_-".contains(&b))
}
fn observed(result:&QueryResult,identity:&Identity)->Result<Option<String>,String>{
    let mut matched=result.packages.iter().filter(|row|row.id==identity.id&&row.source.as_deref()==Some(identity.source.as_str())&&row.scope.as_deref()==Some(identity.scope.as_str())&&row.variant==identity.variant);
    let Some(row)=matched.next()else{
        return if result.truncated{Err("Package inventory is incomplete; absence cannot be verified.".into())}else{Ok(None)};
    };
    if matched.next().is_some(){return Err("Package identity is ambiguous.".into());}
    row.version.clone().map(Some).ok_or("Package version is unavailable.".into())
}
fn args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    if !safe(&id.id)||!safe(&id.source)||!safe(&id.scope)||id.variant.as_deref().is_some_and(|v|!safe(v))||
        request.expected_installed.as_deref().is_some_and(|v|!version_safe(v))||request.target.as_deref().is_some_and(|v|!version_safe(v)){return Err("Invalid native package identity or version.".into());}
    if request.kind==Kind::Install && request.expected_installed.is_some() ||
        request.kind!=Kind::Install && request.expected_installed.is_none() ||
        request.kind==Kind::Update && request.target.is_none() ||
        request.kind!=Kind::Update && request.target.is_some(){return Err("Invalid native operation state.".into());}
    if let Some(options)=&request.options{
        let valid=match id.manager.as_str(){
            "winget"=>!options.install_location.as_deref().is_some_and(|v|!valid_install_location(v))&&options.channel.is_none()&&!options.architecture.as_deref().is_some_and(|v|!matches!(v,"auto"|"x86"|"x64"|"arm64"))&&!options.install_version.as_deref().is_some_and(|v|!version_safe(v)||!v.as_bytes()[0].is_ascii_alphanumeric()),
            "snap"=>options.install_location.is_none()&&options.architecture.is_none()&&options.interactive.is_none()&&options.install_version.is_none()&&!options.channel.as_deref().is_some_and(|v|!valid_channel(v)),
            _=>false,
        };if !valid{return Err("Unsupported native installation options.".into());}
    }
    let mut out:Vec<String>=Vec::new();
    let mut push=|arg:&str|out.push(arg.into());
    match id.manager.as_str(){
        "flatpak" if id.scope=="user" && id.id.contains('.') && !id.id.contains('/') && !id.source.contains('/') => {
            let variant=id.variant.as_deref().ok_or("Flatpak requires exact architecture and branch.")?;
            if variant.split('/').count()!=2{return Err("Invalid Flatpak reference.".into());}
            let reference=format!("app/{}/{}",id.id,variant);
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"update",Kind::Uninstall=>"uninstall"});
            push("--user");push("--noninteractive");push("--assumeyes");
            if request.kind==Kind::Install{push(&id.source);}
            push(&reference);
        },
        "winget" if id.source=="winget" && matches!(id.scope.as_str(),"user"|"machine") && id.variant.is_none() && !id.id.contains('/')=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});push("--id");push(&id.id);push("--exact");push("--source");push("winget");push("--scope");push(&id.scope);
            if request.kind==Kind::Install{push("--no-upgrade");if let Some(location)=request.options.as_ref().and_then(|v|v.install_location.as_deref()){push("--location");push(location);}if let Some(version)=request.options.as_ref().and_then(|v|v.install_version.as_deref()){push("--version");push(version);}}else{push("--version");push(if request.kind==Kind::Update{request.target.as_deref()}else{request.expected_installed.as_deref()}.ok_or("Missing approved version.")?);}
            if request.kind!=Kind::Uninstall{if let Some(architecture)=request.options.as_ref().and_then(|v|v.architecture.as_deref()).filter(|v|*v!="auto"){push("--architecture");push(architecture);}}
            if request.options.as_ref().and_then(|v|v.interactive)==Some(true){push("--interactive");}else{push("--disable-interactivity");}
        },
        "scoop" if id.scope=="user" && id.variant.is_none() && !id.id.contains('/') && !id.source.contains('/') && !id.id.eq_ignore_ascii_case("scoop")=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"update",Kind::Uninstall=>"uninstall"});
            if request.kind==Kind::Install{push(&format!("{}/{}",id.source,id.id));}else{push(&id.id);}
        },
        "snap" if id.source=="snap" && id.scope=="system" && id.variant.is_none() && id.id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-') && id.id.len()<=40 && id.id.bytes().any(|b|b.is_ascii_lowercase()) && !id.id.starts_with('-') && !id.id.ends_with('-') && !id.id.contains("--")=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"refresh",Kind::Uninstall=>"remove"});push(&id.id);
            if request.kind==Kind::Install{if let Some(channel)=request.options.as_ref().and_then(|v|v.channel.as_deref()){push(&format!("--channel={channel}"));}}
        },
        "apt" if id.source=="apt" && id.scope=="system" && id.variant.is_none() && id.id.split(':').count()==2 && !id.id.contains('/') && request.kind==Kind::Update=>{
            push("--assume-yes");push("--no-remove");push("install");push("--only-upgrade");
            push(&format!("{}={}",id.id,request.target.as_deref().ok_or("Missing target version.")?));
        },
        "chocolatey" if id.source=="local"&&id.scope=="prefix"&&id.variant.is_none()&&!id.id.contains('/')&&!id.id.eq_ignore_ascii_case("chocolatey")&&request.kind!=Kind::Install=>{
            push(if request.kind==Kind::Update{"upgrade"}else{"uninstall"});push(&id.id);push("--version");push(if request.kind==Kind::Update{request.target.as_deref()}else{request.expected_installed.as_deref()}.ok_or("Missing approved version.")?);if request.kind==Kind::Update{push("--skip-if-not-installed");}push("--yes");push("--no-progress");
        },
        "pacman" if id.source=="pacman"&&id.scope=="system"&&id.variant.is_none()&&!id.id.contains('/')&&request.kind==Kind::Uninstall=>{push("-R");push("--noconfirm");push(&id.id);},
        "dnf" if id.source=="rpm"&&id.scope=="system"&&id.variant.is_none()&&!id.id.contains('/')&&request.kind==Kind::Update=>{
            let (name,arch)=id.id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
            if name.is_empty()||arch.is_empty()||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b))||!arch.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_'){return Err("Invalid RPM identity.".into());}
            let target=request.target.as_deref().ok_or("Missing approved RPM version.")?;
            let (epoch,evr)=target.split_once(':').ok_or("RPM version requires epoch.")?;
            if epoch.is_empty()||!epoch.bytes().all(|b|b.is_ascii_digit())||!evr.contains('-')||evr.contains(':'){return Err("Invalid exact RPM version.".into());}
            push("--assumeyes");push("upgrade");push(&format!("{name}-{target}.{arch}"));
        },
        "macports" if id.source=="macports"&&id.scope=="prefix"&&id.variant.is_none()&&!id.id.contains('/')&&request.kind==Kind::Update=>{push("upgrade");push(&id.id);},
        "homebrew" if matches!(id.source.as_str(),"formula"|"cask") && id.scope=="prefix" && id.variant.is_none() && id.id.split('/').count()==3=>{
            push(match request.kind{Kind::Install=>"install",Kind::Update=>"upgrade",Kind::Uninstall=>"uninstall"});push(if id.source=="formula"{"--formula"}else{"--cask"});push(&id.id);
        },
        _=>return Err("This package manager, scope or operation does not support verified native execution.".into()),
    }
    Ok(out)
}

fn inventory(identity:&Identity,updates:bool)->Result<QueryResult,String>{
    let request=if identity.manager=="winget"{ManagerQuery::Exact{id:identity.id.clone(),scope:identity.scope.clone(),updates}}else if updates{ManagerQuery::Updates}else{ManagerQuery::Installed};
    query::query(&identity.manager,request)
}
fn approved_catalog(directory:&Path,request:&NativeActionRequest)->Result<(),String>{
    require_enabled(directory,&request.identity.manager)?;
    if !crate::external::valid_id(&request.source_id){return Err("Invalid catalog ID.".into());}
    let content=crate::external_store::read_settings(directory)?.ok_or("Library is unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&content).map_err(|_|"Library data is corrupt.")?;
    let sources=root["sources"].as_array().ok_or("Library sources are missing.")?;
    let mut matched=sources.iter().filter(|row|row["id"].as_str()==Some(request.source_id.as_str()));
    let row=matched.next().ok_or("Native package is no longer tracked.")?;
    if matched.next().is_some(){return Err("Catalog ID is ambiguous.".into());}
    let identity:Identity=serde_json::from_value(row["packageIdentity"].clone()).map_err(|_|"Invalid saved native identity.")?;
    let options:Option<NativeOptions>=serde_json::from_value(row["nativeOptions"].clone()).map_err(|_|"Invalid saved native options.")?;
    if identity!=request.identity||options.unwrap_or_default()!=request.options.clone().unwrap_or_default(){return Err("Native identity or options changed. Review again.".into());}
    Ok(())
}
pub(super) fn execute(directory:&Path,request:NativeActionRequest)->Result<NativeActionResult,String>{
    let arguments=args(&request)?;
    let _guard=ACTION.try_lock().map_err(|_|"Another native package operation is active.")?;
    approved_catalog(directory,&request)?;
    let identity=&request.identity;
    let descriptor=MANAGERS.iter().find(|item|item.id==identity.manager&&item.platform==std::env::consts::OS).ok_or("Package manager is unavailable on this platform.")?;
    let dirs=directories(std::env::var_os("PATH"),descriptor.platform);
    let executable=descriptor.executables.iter().find_map(|name|query::find_executable(name,&dirs).ok()).ok_or("Package manager executable is not available.")?;
    let installed_inventory=inventory(identity,false)?;
    if identity.manager=="scoop"&&(installed_inventory.truncated||installed_inventory.packages.iter().any(|row|row.id.eq_ignore_ascii_case(&identity.id)&&(row.source.as_deref()!=Some(identity.source.as_str())||row.scope.as_deref()!=Some(identity.scope.as_str())))){return Err("Scoop installation ownership is ambiguous or inventory is incomplete.".into());}
    let before=observed(&installed_inventory,identity)?;
    if before!=request.expected_installed{return Err("Installed version changed. Refresh and review the operation again.".into());}
    if request.kind==Kind::Update{
        let offered=observed(&inventory(identity,true)?,identity)?;
        if offered!=request.target{return Err("Available version changed. Refresh and review the operation again.".into());}
    }
    approved_catalog(directory,&request)?;
    // Never auto-elevate, execute shell strings, or kill a running installer midway.
    // The blocking worker waits for the manager; the GUI remains responsive.
    let mut command=query::native_command(&executable,&arguments,false)?;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .env("HOMEBREW_NO_AUTO_UPDATE","1").env("HOMEBREW_NO_ANALYTICS","1");
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let exit=command.status().map_err(|_|"Could not start the native package manager.")?;
    let after_inventory=inventory(identity,false);
    let after=match after_inventory.as_ref().map_err(|e|e.clone()).and_then(|result|observed(result,identity)){
        Ok(version)=>version,
        Err(_)=>return Ok(NativeActionResult{outcome:"reconciliation-required",installed_version:None,message:"The native command exited, but the resulting package state could not be verified. Refresh before retrying.".into()}),
    };
    let matches=match request.kind{
        Kind::Install=>{
            let version_matches=request.options.as_ref().and_then(|v|v.install_version.as_ref()).map_or(true,|version|after.as_ref()==Some(version));
            let channel_matches=request.options.as_ref().and_then(|v|v.channel.as_ref()).map_or(true,|channel|after_inventory.as_ref().ok().is_some_and(|result|result.packages.iter().any(|row|row.id==identity.id&&row.source.as_deref()==Some(identity.source.as_str())&&row.scope.as_deref()==Some(identity.scope.as_str())&&row.channel.as_ref()==Some(channel))));
            after.is_some()&&version_matches&&channel_matches
        },
        Kind::Update=>after==request.target,
        Kind::Uninstall=>after.is_none(),
    };
    if exit.success()&&matches{
        Ok(NativeActionResult{outcome:"completed",installed_version:after,message:"Native operation completed and package state was verified.".into()})
    }else{
        let message=if exit.success(){"Native command exited successfully but the resulting package version differs from the approved operation."}else{"Native command reported a failure. Review the resulting package state and native manager permissions before retrying."};
        Ok(NativeActionResult{outcome:"reconciliation-required",installed_version:after,message:message.into()})
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn request()->NativeActionRequest{NativeActionRequest{source_id:"test".into(),identity:Identity{manager:"flatpak".into(),id:"org.example.App".into(),source:"flathub".into(),scope:"user".into(),variant:Some("x86_64/stable".into())},kind:Kind::Update,expected_installed:Some("1.0".into()),target:Some("2.0".into()),options:None}}
    #[test]fn exact_user_flatpak_reference(){
        assert_eq!(args(&request()).unwrap(),vec!["update","--user","--noninteractive","--assumeyes","app/org.example.App/x86_64/stable"]);
        let mut r=request();r.identity.scope="system".into();assert!(args(&r).is_err());
    }
    #[test]fn install_options_are_exact_and_never_implicit_upgrade(){
        let mut r=request();r.identity=Identity{manager:"winget".into(),id:"Vendor.App".into(),source:"winget".into(),scope:"user".into(),variant:None};r.kind=Kind::Install;r.expected_installed=None;r.target=None;r.options=Some(NativeOptions{architecture:None,interactive:None,install_version:Some("1.2.3".into()),channel:None,install_location:None});
        let argv=args(&r).unwrap();assert!(argv.windows(2).any(|p|p==["--version","1.2.3"]));assert!(argv.contains(&"--no-upgrade".into()));
        r.options.as_mut().unwrap().install_version=Some("--force".into());assert!(args(&r).is_err());
        r.identity=Identity{manager:"snap".into(),id:"example".into(),source:"snap".into(),scope:"system".into(),variant:None};r.options=Some(NativeOptions{architecture:None,interactive:None,install_version:None,channel:Some("latest/beta".into()),install_location:None});assert_eq!(args(&r).unwrap(),vec!["install","example","--channel=latest/beta"]);r.options.as_mut().unwrap().channel=Some("latest/--devmode".into());assert!(args(&r).is_err());
    }
    #[test]fn location_is_absolute_non_device_and_not_a_root(){
        assert!(valid_install_location(r"C:\Apps\Example Folder"));
        for value in [r"C:\",r"C:\..\Other",r"C:\Apps\CON",r"\\server\share",r"C:\Apps\name:stream",r"C:\Apps\trail.",r"C:\Apps\COM1 .txt"]{assert!(!valid_install_location(value),"{value}");}
    }
    #[test]fn denies_flags_and_partial_pacman_upgrade(){
        let mut r=request();r.identity.id="--help".into();assert!(args(&r).is_err());
        let mut r=request();r.identity.manager="pacman".into();assert!(args(&r).is_err());
    }
}
