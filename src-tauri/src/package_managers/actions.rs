//! Explicit native operations. A manager's success exit alone does not establish package state.
use super::{directories,require_enabled,query::{self,ManagerQuery,QueryResult},adapters};
use std::path::Path;
use serde::{Deserialize,Serialize};
use std::{process::Stdio,sync::Mutex};

pub(super) static ACTION:Mutex<()>=Mutex::new(());
#[derive(Debug,Clone,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Identity {pub(super) manager:String,pub(super) id:String,pub(super) source:String,pub(super) scope:String,pub(super) variant:Option<String>}
#[derive(Debug,Clone,Copy,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub enum Kind {Install,Update,Uninstall}
impl Kind{pub(super) fn name(self)->&'static str{match self{Self::Install=>"install",Self::Update=>"update",Self::Uninstall=>"uninstall"}}}
#[derive(Debug,Clone,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct NativeActionRequest {
    source_id:String,
    pub(super) identity:Identity,
    pub(super) kind:Kind,
    pub(super) expected_installed:Option<String>,
    pub(super) target:Option<String>,
    pub(super) options:Option<NativeOptions>,
    pub(super) expected_revision:Option<String>,
    pub(super) target_revision:Option<String>,
}
#[derive(Debug,Clone,Default,PartialEq,Eq,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(super) struct NativeOptions{pub(super) architecture:Option<String>,pub(super) interactive:Option<bool>,pub(super) install_version:Option<String>,pub(super) channel:Option<String>,pub(super) install_location:Option<String>,pub(super) rpm_repository:Option<String>}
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
pub struct NativeActionResult {outcome:&'static str,installed_version:Option<String>,message:String,completion_token:Option<String>}

fn version_safe(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b".+~:_-".contains(&b))
}
fn identity_eq(manager:&str,left:&str,right:&str)->bool{
    adapters::same_component(manager,left,right)
}
pub(super) fn same_identity(left:&Identity,right:&Identity)->bool{
    left.manager==right.manager&&left.scope==right.scope&&left.variant==right.variant&&identity_eq(&left.manager,&left.id,&right.id)&&identity_eq(&left.manager,&left.source,&right.source)
}
fn verify_ownership(result:&QueryResult,identity:&Identity)->Result<(),String>{
    let conflict=result.packages.iter().any(|row| match identity.manager.as_str(){
        "scoop"=>identity_eq(&identity.manager,&row.id,&identity.id)&&
            (!row.source.as_deref().is_some_and(|source|identity_eq(&identity.manager,source,&identity.source))||
             row.scope.as_deref()!=Some(identity.scope.as_str())),
        "flatpak"=>row.id==identity.id&&row.scope.as_deref()==Some(identity.scope.as_str())&&
            row.variant==identity.variant&&row.source.as_deref()!=Some(identity.source.as_str()),
        "homebrew"=>row.id!=identity.id&&row.id.rsplit('/').next()==identity.id.rsplit('/').next()&&
            row.source.as_deref()==Some(identity.source.as_str()),
        _=>false,
    });
    if conflict{return Err("Native package ownership is ambiguous or has changed; review its source and installation scope.".into());}
    Ok(())
}
fn matching_row<'a>(result:&'a QueryResult,identity:&Identity)->Result<Option<&'a query::Package>,String>{
    if result.manager!=identity.manager{return Err("Package result belongs to another manager.".into());}
    verify_ownership(result,identity)?;
    if result.packages.len()>10000||!adapters::valid_identity(identity){return Err("Invalid native inventory or identity.".into());}
    for row in result.packages.iter().filter(|row|identity_eq(&identity.manager,&row.id,&identity.id)){
        let (Some(source),Some(scope))=(&row.source,&row.scope)else{return Err("Native package ownership is incomplete; review again.".into());};
        let candidate=Identity{manager:identity.manager.clone(),id:row.id.clone(),source:source.clone(),scope:scope.clone(),variant:row.variant.clone()};
        if !adapters::valid_identity(&candidate){return Err("Native package ownership is incomplete or invalid; review again.".into());}
    }
    let mut matched=result.packages.iter().filter(|row|identity_eq(&identity.manager,&row.id,&identity.id)&&row.source.as_deref().is_some_and(|source|identity_eq(&identity.manager,source,&identity.source))&&row.scope.as_deref()==Some(identity.scope.as_str())&&row.variant==identity.variant);
    let row=matched.next();
    if matched.next().is_some(){return Err("Package identity is ambiguous.".into());}
    Ok(row)
}
fn display_version(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.trim()==value&&!value.chars().any(char::is_control)
}
pub(super) fn observed(result:&QueryResult,identity:&Identity)->Result<Option<String>,String>{
    let row=matching_row(result,identity)?;
    if result.truncated{return Err("Package inventory is incomplete; the requested operation cannot be verified.".into());}
    let Some(row)=row else{return Ok(None);};
    row.version.as_ref().filter(|version|display_version(version)).cloned().map(Some).ok_or("Package version is unavailable.".into())
}
pub(super) fn observed_revision(result:&QueryResult,identity:&Identity)->Result<Option<String>,String>{
    if !matches!(identity.manager.as_str(),"flatpak"|"snap"){return Ok(None);}
    if result.truncated{return Err("Package revision inventory is incomplete.".into());}
    let Some(row)=matching_row(result,identity)? else{return Ok(None);};
    row.revision.as_ref().filter(|v|valid_revision(&identity.manager,v)).cloned().map(Some).ok_or("Package revision is unavailable.".into())
}
pub(super) fn needs_exact_observation(result:&QueryResult,identity:&Identity)->Result<bool,String>{
    let row=matching_row(result,identity)?;
    Ok(result.truncated||row.is_some_and(|row|!row.version.as_deref().is_some_and(display_version)))
}
pub(super) fn observed_after_exact(inventory:&QueryResult,exact:&QueryResult,identity:&Identity)->Result<Option<String>,String>{
    let was_present=matching_row(inventory,identity)?.is_some();
    let version=observed(exact,identity)?;
    if was_present&&version.is_none(){return Err("Exact query conflicts with the earlier matching inventory row; refresh again.".into());}
    Ok(version)
}
fn args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let id=&request.identity;
    if !adapters::valid_identity(id){return Err("Invalid native package identity.".into());}
    let descriptor=&adapters::contracts()[&id.manager];
    let argument=|key:&str|descriptor.version_arguments.iter().any(|value|value==key);
    let valid=|value:&str,used_as_argument:bool|if used_as_argument{version_safe(value)}else{display_version(value)};
    if request.expected_installed.as_deref().is_some_and(|v|!valid(v,request.kind==Kind::Uninstall&&argument("uninstallInstalled")))||
        request.target.as_deref().is_some_and(|v|!valid(v,request.kind==Kind::Update&&argument("updateTarget"))){return Err("Invalid native package version.".into());}
    if request.kind==Kind::Install && request.expected_installed.is_some() ||
        request.kind!=Kind::Install && request.expected_installed.is_none() ||
        request.kind==Kind::Update && request.target.is_none() ||
        request.kind!=Kind::Update && request.target.is_some(){return Err("Invalid native operation state.".into());}
    if let Some(options)=&request.options{
        let supported=&adapters::contracts()[&id.manager].options;
        let allows=|option:&str|supported.iter().any(|key|key==option);
        let valid=!supported.is_empty()&&
          options.architecture.as_deref().map_or(true,|v|allows("architecture")&&matches!(v,"auto"|"x86"|"x64"|"arm64"))&&
          (options.interactive.is_none()||allows("interactive"))&&
          options.install_version.as_deref().map_or(true,|v|allows("installVersion")&&version_safe(v)&&v.as_bytes()[0].is_ascii_alphanumeric())&&
          options.install_location.as_deref().map_or(true,|v|allows("installLocation")&&valid_install_location(v))&&
          options.channel.as_deref().map_or(true,|v|allows("channel")&&valid_channel(v))&&
          options.rpm_repository.as_deref().map_or(true,|v|allows("rpmRepository")&&query::rpm_repository_valid(v));
        if !valid{return Err("Unsupported native installation options.".into());}
    }
    super::adapters::action_args(request)
}

fn inventory(identity:&Identity,updates:bool)->Result<QueryResult,String>{
    let request=if adapters::contracts().get(&identity.manager).is_some_and(|entry|entry.exact_query){ManagerQuery::Exact{id:identity.id.clone(),scope:identity.scope.clone(),updates}}else if updates{ManagerQuery::Updates}else{ManagerQuery::Installed};
    query::query(&identity.manager,request)
}
fn install_policy_allows(row:&serde_json::Value,requested:Option<&str>)->bool{
    crate::version_semantics::policy_allows(row,requested,true)
}
fn update_policy_allows(row:&serde_json::Value,identity:&Identity,target:&str)->bool{
    if !crate::version_semantics::policy_allows(row,Some(target),true){return false;}
    let exact=adapters::contracts().get(&identity.manager).is_some_and(|entry|entry.version_arguments.iter().any(|arg|arg=="updateTarget"));
    exact||(row["pinnedVersion"].is_null()&&
        (row["skippedVersion"].is_null()||row["skippedVersion"].as_str()==Some(""))&&
        (row["skippedVersions"].is_null()||row["skippedVersions"].as_array().is_some_and(|v|v.is_empty())))
}
fn conflicting_slot(left:&Identity,right:&Identity)->bool{
    if same_identity(left,right){return true;}
    if left.manager!=right.manager{return false;}
    match left.manager.as_str(){
        "scoop"=>left.id.eq_ignore_ascii_case(&right.id),
        "flatpak"=>left.id==right.id&&left.scope==right.scope&&left.variant==right.variant,
        "homebrew"=>left.source==right.source&&left.id.rsplit('/').next()==right.id.rsplit('/').next(),
        _=>false,
    }
}
pub(super) fn valid_revision(manager:&str,value:&str)->bool{
    match manager{
        "flatpak"=>value.len()==64&&value.bytes().all(|b|b.is_ascii_digit()||(b'a'..=b'f').contains(&b)),
        "snap"=>!value.starts_with('0')&&value.bytes().all(|b|b.is_ascii_digit())&&value.parse::<i64>().is_ok_and(|n|n>0),
        _=>false,
    }
}
fn history_target(request:&NativeActionRequest)->Option<&str>{
    match request.kind{Kind::Install=>request.options.as_ref().and_then(|v|v.install_version.as_deref()),Kind::Update=>request.target.as_deref(),Kind::Uninstall=>None}
}
fn require_history_attempt(root:&serde_json::Value,request:&NativeActionRequest,attempt_id:&str)->Result<(),String>{
    if !crate::external::valid_id(attempt_id){return Err("Invalid native operation attempt ID.".into());}
    let entries=root["operationHistory"].as_array().filter(|rows|rows.len()<=200).ok_or("Native operation requires a durable catalog attempt.")?;
    let mut matched=entries.iter().filter(|row|row["id"].as_str()==Some(attempt_id));
    let entry=matched.next().ok_or("Native operation attempt is unavailable.")?;
    let id=&request.identity;
    let mut parts=vec![id.manager.as_str(),id.source.as_str(),id.id.as_str(),id.scope.as_str()];
    if let Some(variant)=id.variant.as_deref(){parts.push(variant);}
    let source_ref=parts.join(" / ");
    let exact=|value:&serde_json::Value,expected:Option<&str>|match expected{Some(v)=>value.as_str()==Some(v),None=>value.is_null()};
    if matched.next().is_some()||entry["sourceId"].as_str()!=Some(request.source_id.as_str())||
        entry["sourceRef"].as_str()!=Some(source_ref.as_str())||entry["operation"].as_str()!=Some(request.kind.name())||
        entry["outcome"]!="reconciliation-required"||!exact(&entry["from"],request.expected_installed.as_deref())||!exact(&entry["to"],history_target(request))||!exact(&entry["fromRevision"],request.expected_revision.as_deref())||!exact(&entry["toRevision"],request.target_revision.as_deref()){
        return Err("Native operation attempt does not match the reviewed catalog action.".into());
    }
    Ok(())
}
fn require_reviewed_revisions(row:&serde_json::Value,request:&NativeActionRequest)->Result<(),String>{
    let manager=&request.identity.manager;
    let bound=request.kind!=Kind::Install&&matches!(manager.as_str(),"flatpak"|"snap");
    if bound{
        let from=request.expected_revision.as_deref().filter(|v|valid_revision(manager,v)).ok_or("Missing reviewed installed revision.")?;
        if row["nativeInstalledRevision"].as_str()!=Some(from){return Err("Reviewed installed revision changed; refresh inventory.".into());}
        if request.kind==Kind::Update{
            let to=request.target_revision.as_deref().filter(|v|valid_revision(manager,v)).ok_or("Missing reviewed target revision.")?;
            if from==to||row["nativeTargetRevision"].as_str()!=Some(to){return Err("Reviewed target revision changed; refresh inventory.".into());}
        }else if request.target_revision.is_some(){return Err("Unexpected uninstall target revision.".into());}
    }else if request.expected_revision.is_some()||request.target_revision.is_some(){return Err("Unexpected native revision evidence.".into());}
    Ok(())
}
fn approved_catalog(directory:&Path,request:&NativeActionRequest,attempt_id:&str)->Result<(),String>{
    require_enabled(directory,&request.identity.manager)?;
    if !crate::external::valid_id(&request.source_id){return Err("Invalid catalog ID.".into());}
    let content=crate::external_store::read_settings(directory)?.ok_or("Library is unavailable.")?;
    let root:serde_json::Value=serde_json::from_str(&content).map_err(|_|"Library data is corrupt.")?;
    if root["version"]!=1{return Err("Unsupported catalog schema.".into());}
    require_history_attempt(&root,request,attempt_id)?;
    let sources=root["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid library sources.")?;
    let mut matched=sources.iter().filter(|row|row["id"].as_str()==Some(request.source_id.as_str()));
    let row=matched.next().ok_or("Native package is no longer tracked.")?;
    if matched.next().is_some(){return Err("Catalog ID is ambiguous.".into());}
    crate::tracked_authority::native(row)?;
    if !super::valid_catalog_binding(row){return Err("Saved native package binding is inconsistent. Review the catalog again.".into());}
    let identity:Identity=serde_json::from_value(row["packageIdentity"].clone()).map_err(|_|"Invalid saved native identity.")?;
    require_reviewed_revisions(row,request)?;
    let options:Option<NativeOptions>=serde_json::from_value(row["nativeOptions"].clone()).map_err(|_|"Invalid saved native options.")?;
    if sources.iter().any(|other|other["id"].as_str()!=Some(request.source_id.as_str())&&serde_json::from_value::<Identity>(other["packageIdentity"].clone()).is_ok_and(|other|conflicting_slot(&identity,&other))){return Err("Conflicting native installation identities are tracked. Resolve the duplicate or competing source entries first.".into());}
    if identity!=request.identity||options.unwrap_or_default()!=request.options.clone().unwrap_or_default(){return Err("Native identity or options changed. Review again.".into());}
    if request.kind==Kind::Install&&!install_policy_allows(row,request.options.as_ref().and_then(|options|options.install_version.as_deref())){
        return Err("The initial version cannot be reconciled with the saved pin or skipped versions. Review the catalog again.".into());
    }
    if request.kind==Kind::Update{
        let target=request.target.as_deref().ok_or("Missing update version.")?;
        if !update_policy_allows(row,&identity,target){return Err("The approved version is pinned or skipped, or this manager cannot enforce the saved policy against a changing candidate. Review the catalog again.".into());}
    }
    Ok(())
}
pub(super) fn execute(directory:&Path,request:NativeActionRequest,attempt_id:&str,release_transfer:impl FnOnce())->Result<NativeActionResult,String>{
    let mut arguments=args(&request)?;
    let _guard=ACTION.try_lock().map_err(|_|"Another native package operation is active.")?;
    super::journal::require_idle(directory)?;
    approved_catalog(directory,&request,attempt_id)?;
    let identity=&request.identity;
    let descriptor=adapters::contracts().get(&identity.manager).filter(|item|item.platform==std::env::consts::OS).ok_or("Package manager is unavailable on this platform.")?;
    let dirs=directories(std::env::var_os("PATH"),&descriptor.platform);
    let executable=if identity.manager.as_str()=="homebrew"{query::find_executable("brew",&dirs)?}else{descriptor.executables.iter().find_map(|name|query::find_executable(name,&dirs).ok()).ok_or("Package manager executable is not available.")?};
    let installed_inventory=inventory(identity,false)?;
    let before=observed(&installed_inventory,identity)?;
    if before!=request.expected_installed{return Err("Installed version changed. Refresh and review the operation again.".into());}
    if request.expected_revision.is_some()&&observed_revision(&installed_inventory,identity)?!=request.expected_revision{return Err("Installed revision changed. Refresh and review the operation again.".into());}
    if matches!(identity.manager.as_str(),"winget"|"msstore"){
        query::verify_winget_slot(&executable,&identity.manager,&identity.id,&identity.scope,before.as_deref())?;
    }
    let selected_repository=request.options.as_ref().and_then(|v|v.rpm_repository.as_deref());
    if let Some(repo)=selected_repository{query::rpm_repository_observation(&installed_inventory,&identity.id,repo,false)?;}
    if request.kind==Kind::Update{
        let updates=inventory(identity,true)?;
        let offered=if let Some(repo)=selected_repository{observed(&query::rpm_repository_observation(&updates,&identity.id,repo,true)?,identity)?}else{observed(&updates,identity)?};
        if offered!=request.target{return Err("Available version changed. Refresh and review the operation again.".into());}
    }
    if adapters::contracts()[&identity.manager].exact_query&&request.kind==Kind::Install{
        query::verify_winget_reference(&executable,&identity.manager,&identity.id)?;
    }
    if identity.manager=="flatpak"&&request.kind==Kind::Install{
        let reference=format!("app/{}/{}",identity.id,identity.variant.as_deref().ok_or("Missing Flatpak architecture and branch.")?);
        query::verify_flatpak_reference(&executable,&identity.scope,&identity.source,&reference)?;
    }
    if identity.manager=="apt"&&request.kind==Kind::Install{
        let version=request.options.as_ref().and_then(|v|v.install_version.as_deref()).ok_or("Select an exact APT version.")?;
        query::verify_apt_reference(&dirs,&identity.id,version)?;
    }
    let macports_target=if identity.manager=="macports"{
        query::verify_macports_installed(&executable,&identity.id,before.as_deref(),request.kind==Kind::Uninstall)?;
        if request.kind==Kind::Uninstall{None}else{
            let candidate=query::macports_candidate(&executable,&identity.id)?;
            if request.kind==Kind::Update&&request.target.as_deref()!=Some(candidate.as_str()){return Err("MacPorts candidate changed; refresh the reviewed version.".into());}
            Some(candidate)
        }
    }else{None};
    if identity.manager=="chocolatey"&&request.kind==Kind::Install{
        let version=request.options.as_ref().and_then(|v|v.install_version.as_deref()).ok_or("Missing reviewed Chocolatey version.")?;
        query::verify_chocolatey_candidate(&executable,&identity.id,version)?;
    }
    let rpm_target_repository=if identity.manager=="dnf"&&request.kind!=Kind::Uninstall{
        let version=if request.kind==Kind::Install{request.options.as_ref().and_then(|v|v.install_version.as_deref())}else{request.target.as_deref()}.ok_or("Missing reviewed RPM version.")?;
        let (repository,major)=query::verify_rpm_candidate(&executable,&identity.id,version,request.kind==Kind::Update,selected_repository)?;
        if major==5{arguments.insert(arguments.len()-1,format!("--from-repo={repository}"));}else{arguments.insert(0,format!("--repo={repository}"));}
        Some(repository)
    }else{None};
    let exact_revision=if request.kind==Kind::Update&&identity.manager=="flatpak"{
        let reference=format!("app/{}/{}",identity.id,identity.variant.as_deref().ok_or("Missing Flatpak architecture and branch.")?);
        let old=query::flatpak_installed_commit(&executable,&identity.scope,&reference)?;
        let target=query::flatpak_update_commit(&executable,&identity.scope,&reference,&identity.source,request.target.as_deref().ok_or("Missing reviewed Flatpak version.")?)?;
        if old==target||request.expected_revision.as_deref()!=Some(old.as_str())||request.target_revision.as_deref()!=Some(target.as_str()){return Err("Flatpak commits changed since review; refresh inventory.".into());}
        arguments.insert(1,format!("--commit={target}"));
        Some(target)
    }else if request.kind==Kind::Update&&identity.manager=="snap"{
        let old=query::snap_revision(&executable,&identity.id,before.as_deref().ok_or("Missing installed Snap version.")?,true)?;
        let target=query::snap_revision(&executable,&identity.id,request.target.as_deref().ok_or("Missing reviewed Snap version.")?,false)?;
        if old==target||request.expected_revision.as_deref()!=Some(old.as_str())||request.target_revision.as_deref()!=Some(target.as_str()){return Err("Snap revisions changed since review; refresh inventory.".into());}
        arguments.push(format!("--revision={target}"));
        Some(target)
    }else{None};
    if identity.manager=="homebrew"&&request.kind==Kind::Install{
        let resolved=query::query(&identity.manager,ManagerQuery::Resolve{id:identity.id.clone(),source:identity.source.clone()})?;
        if resolved.truncated||resolved.packages.len()!=1||resolved.packages[0].id!=identity.id||resolved.packages[0].source.as_deref()!=Some(identity.source.as_str())||resolved.packages[0].scope.as_deref()!=Some(identity.scope.as_str()){
            return Err("The selected Homebrew tap did not confirm the exact package identity.".into());
        }
    }
    let executable=if identity.manager=="apt"&&request.kind==Kind::Uninstall{
        query::verify_apt_removal(&dirs,&identity.id,before.as_deref().ok_or("Missing installed APT version.")?)?
    }else if identity.manager=="dnf"&&request.kind==Kind::Uninstall{
        query::verify_rpm_removal(&dirs,&identity.id,before.as_deref().ok_or("Missing installed RPM version.")?)?
    }else{executable};
    // Revalidate the exact uninstall revision after other potentially slow native probes.
    if request.kind==Kind::Uninstall&&request.expected_revision.is_some(){
        let observed=match identity.manager.as_str(){
            "flatpak"=>query::flatpak_installed_commit(&executable,&identity.scope,&format!("app/{}/{}",identity.id,identity.variant.as_deref().ok_or("Missing Flatpak architecture and branch.")?))?,
            "snap"=>query::snap_revision(&executable,&identity.id,before.as_deref().ok_or("Missing installed Snap version.")?,true)?,
            _=>return Err("Unexpected uninstall revision.".into()),
        };
        if request.expected_revision.as_deref()!=Some(observed.as_str()){return Err("Installed revision changed immediately before removal; review again.".into());}
    }
    // Serialize the final catalog authorization and journal publication with
    // cooperating settings writes. Release before waiting for a native process.
    let settings_guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
    approved_catalog(directory,&request,attempt_id)?;
    // Never auto-elevate, execute shell strings, or kill a running installer midway.
    // The blocking worker waits for the manager; the GUI remains responsive.
    let mut command=query::native_command(&executable,&arguments,false)?;
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .env("HOMEBREW_NO_AUTO_UPDATE","1").env("HOMEBREW_NO_ANALYTICS","1");
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let pending=super::journal::PendingNative{schema:2,attempt_id:attempt_id.into(),source_id:request.source_id.clone(),
        identity:identity.clone(),kind:request.kind,from:request.expected_installed.clone(),to:history_target(&request).map(str::to_owned),from_revision:request.expected_revision.clone(),to_revision:request.target_revision.clone(),process:None,exit_observed:false,started_at:Some(crate::external_store::now_ms()),verified_completion:None};
    let token=super::journal::begin(directory,&pending)?;
    let mut child=match command.spawn(){
        Ok(child)=>child,
        Err(_)=>{super::journal::clear(directory,&token)?;return Err("Could not start the native package manager.".into());}
    };
    let process_token=super::journal::record_owned_child(directory,&token,&child);
    drop(settings_guard);
    // The durable native journal and ACTION guard now own mutation exclusion.
    // The manager does not consume the direct installer cache. Let unrelated
    // downloads and reviewed cache maintenance proceed while it runs.
    if process_token.is_ok(){release_transfer();}
    let exit=match child.wait(){
        Ok(status)=>status,
        Err(_)=>return Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:None,message:"The native process started but its exit could not be observed. Check the manager and refresh inventory before retrying.".into()}),
    };
    let token=match process_token{Ok(token)=>token,Err(_)=>return Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:None,message:"The native process exited, but its process identity could not be durably recorded. Review before retrying.".into()})};
    let token=match super::journal::record_exit(directory,&token){
        Ok(token)=>token,
        Err(_)=>return Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:None,message:"The native process exited, but its exit evidence could not be durably recorded. Review before retrying.".into()}),
    };
    let after_inventory=inventory(identity,false);
    let after=match after_inventory.as_ref().map_err(|e|e.clone()).and_then(|result|observed(result,identity)){
        Ok(version)=>version,
        Err(_)=>return Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:None,message:"The native command exited, but the resulting package state could not be verified. Refresh before retrying.".into()}),
    };
    let matches=if identity.manager=="macports"{
        // MacPorts reports active variants on installed versions, but catalog
        // candidates contain only version and revision.
        let exact=query::verify_macports_installed(&executable,&identity.id,after.as_deref(),request.kind==Kind::Uninstall).is_ok();
        exact&&match request.kind{
            Kind::Uninstall=>after.is_none(),
            _=>after.as_deref().and_then(query::macports_base).is_some_and(|v|macports_target.as_deref()==Some(v)),
        }
    }else{match request.kind{
        Kind::Install=>{
            let version_matches=request.options.as_ref().and_then(|v|v.install_version.as_ref()).map_or(true,|version|after.as_ref()==Some(version));
            let channel_matches=request.options.as_ref().and_then(|v|v.channel.as_ref()).map_or(true,|channel|after_inventory.as_ref().ok().is_some_and(|result|result.packages.iter().any(|row|row.id==identity.id&&row.source.as_deref()==Some(identity.source.as_str())&&row.scope.as_deref()==Some(identity.scope.as_str())&&row.channel.as_ref()==Some(channel))));
            after.is_some()&&version_matches&&channel_matches
        },
        Kind::Update=>after==request.target,
        Kind::Uninstall=>after.is_none(),
    }};
    let revision_matches=match (identity.manager.as_str(),exact_revision.as_deref()){
        ("flatpak",Some(target))=>{
            let reference=format!("app/{}/{}",identity.id,identity.variant.as_deref().unwrap_or(""));
            query::flatpak_installed_commit(&executable,&identity.scope,&reference).is_ok_and(|v|v==target)
        },
        ("snap",Some(target))=>after.as_deref().is_some_and(|version|query::snap_revision(&executable,&identity.id,version,true).is_ok_and(|v|v==target)),
        (_,None)=>true,
        _=>false,
    };
    let repository_matches=rpm_target_repository.as_deref().is_none_or(|repo|after_inventory.as_ref().is_ok_and(|result|query::rpm_repository_observation(result,&identity.id,repo,false).is_ok())&&after.is_some());
    let slot_matches=!matches!(identity.manager.as_str(),"winget"|"msstore")||query::verify_winget_slot(&executable,&identity.manager,&identity.id,&identity.scope,after.as_deref()).is_ok();
    if exit.success()&&matches&&revision_matches&&repository_matches&&slot_matches{
        let completion_token=match super::journal::mark_verified(directory,&token,after.clone()){
            Ok(token)=>token,
            Err(_)=>return Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:after,message:"Package state was observed, but verified completion could not be persisted. Review before retrying.".into()}),
        };
        // Keep verified completion until the exact history attempt is committed.
        // A dropped/expired IPC response must not erase the recovery evidence.
        Ok(NativeActionResult{completion_token:Some(completion_token),outcome:"completed",installed_version:after,message:"Native operation completed and package state was verified.".into()})
    }else{
        let message=if exit.success(){"Native command exited successfully but the resulting package version differs from the approved operation."}else{"Native command reported a failure. Review the resulting package state and native manager permissions before retrying."};
        Ok(NativeActionResult{completion_token:None,outcome:"reconciliation-required",installed_version:after,message:message.into()})
    }
}
#[cfg(test)]
mod tests{
    use super::*;
    fn request()->NativeActionRequest{NativeActionRequest{source_id:"test".into(),identity:Identity{manager:"flatpak".into(),id:"org.example.App".into(),source:"flathub".into(),scope:"user".into(),variant:Some("x86_64/stable".into())},kind:Kind::Update,expected_installed:Some("1.0".into()),target:Some("2.0".into()),options:None,expected_revision:None,target_revision:None}}
    #[test]fn advertised_operation_matrix_matches_argument_planners(){
        let fixtures:Vec<serde_json::Value>=serde_json::from_str(include_str!("../../../tests/fixtures/native-identities.json")).unwrap();
        let mut checked=0;
        for row in fixtures.iter().filter(|row|row["valid"]==true){
            let identity:Identity=serde_json::from_value(row["identity"].clone()).unwrap();
            let descriptor=&adapters::contracts()[&identity.manager];
            for scope in &descriptor.scopes{
                for kind in [Kind::Install,Kind::Update,Kind::Uninstall]{
                    let mut identity=identity.clone();identity.scope=scope.clone();
                    let expected=descriptor.operations.get(scope).is_some_and(|ops|ops.iter().any(|op|op==kind.name()));
                    let rpm=identity.manager=="dnf";
                    let macports=identity.manager=="macports";
                    let options=if matches!(identity.manager.as_str(),"apt"|"chocolatey"|"dnf")&&kind==Kind::Install{Some(NativeOptions{install_version:Some(if rpm{"0:2.0-1"}else{"1:2.0-1"}.into()),..Default::default()})}else{None};
                    let request=NativeActionRequest{source_id:"test".into(),identity,kind,expected_installed:if kind==Kind::Install{None}else{Some(if rpm{"0:1.0-1"}else if macports{"1.0_0"}else{"1.0"}.into())},target:if kind==Kind::Update{Some(if rpm{"0:2.0-1"}else if macports{"2.0_0"}else{"2.0"}.into())}else{None},options,expected_revision:None,target_revision:None};
                    let result=args(&request);
                    assert_eq!(result.is_ok(),expected,"{}/{}/{}: {:?}",request.identity.manager,scope,kind.name(),result);
                    if let Ok(argv)=result{assert!(!argv.is_empty());assert!(!argv.iter().any(|arg|matches!(arg.as_str(),"--force"|"--nodeps"|"--allow-unauthenticated"|"--allow-downgrades")));}
                    checked+=1;
                }
            }
        }
        assert!(checked>=33);
    }
    #[test]fn conflicting_native_ownership_never_proves_absence(){
        use super::super::query::Package;
        let identity=request().identity;
        let row=Package{id:identity.id.clone(),version:Some("1.0".into()),source:Some("other".into()),scope:Some(identity.scope.clone()),variant:identity.variant.clone(),channel:None,repository:None,revision:None};
        let result=QueryResult{manager:identity.manager.clone(),version:None,packages:vec![row],truncated:false};
        assert!(observed(&result,&identity).is_err());
        let mut identity=identity;
        identity.manager="scoop".into();identity.id="git".into();identity.source="main".into();identity.variant=None;
        let row=Package{id:"Git".into(),version:Some("1.0".into()),source:Some("main".into()),scope:Some("machine".into()),variant:None,channel:None,repository:None,revision:None};
        let result=QueryResult{manager:"scoop".into(),version:None,packages:vec![row],truncated:false};
        assert!(observed(&result,&identity).is_err());
        identity.manager="homebrew".into();identity.id="homebrew/core/git".into();identity.source="formula".into();identity.scope="prefix".into();
        let row=Package{id:"other/tools/git".into(),version:Some("1.0".into()),source:Some("formula".into()),scope:Some("prefix".into()),variant:None,channel:None,repository:None,revision:None};
        let result=QueryResult{manager:"homebrew".into(),version:None,packages:vec![row],truncated:false};
        assert!(observed(&result,&identity).is_err());
        let result=QueryResult{packages:vec![],..result};
        assert_eq!(observed(&result,&identity).unwrap(),None);
    }
    #[test]fn incomplete_same_id_evidence_never_proves_absence(){
        let identity=Identity{manager:"winget".into(),id:"Vendor.App".into(),source:"winget".into(),scope:"user".into(),variant:None};
        let row=query::Package{id:"vendor.app".into(),version:Some("1".into()),source:Some("winget".into()),scope:None,variant:None,channel:None,repository:None,revision:None};
        let result=|packages|QueryResult{manager:"winget".into(),version:None,packages,truncated:false};
        assert!(observed(&result(vec![row.clone()]),&identity).is_err());
        let other=query::Package{scope:Some("machine".into()),..row.clone()};
        assert_eq!(observed(&result(vec![other]),&identity).unwrap(),None);
        let invalid=query::Package{scope:Some("user".into()),source:Some("unknown".into()),..row};
        assert!(observed(&result(vec![invalid]),&identity).is_err());
    }
    #[test]fn native_display_evidence_is_not_interpolated_into_commands(){
        let mut r=request();r.identity=Identity{manager:"homebrew".into(),id:"homebrew/cask/example".into(),source:"cask".into(),scope:"prefix".into(),variant:None};
        r.expected_installed=Some("1.2,345".into());r.target=Some("1.3,456".into());
        assert_eq!(args(&r).unwrap(),vec!["upgrade","--cask","homebrew/cask/example"]);
        r.kind=Kind::Uninstall;r.target=None;
        assert_eq!(args(&r).unwrap(),vec!["uninstall","--cask","homebrew/cask/example"]);
        r.identity=Identity{manager:"winget".into(),id:"Vendor.App".into(),source:"winget".into(),scope:"user".into(),variant:None};
        assert!(args(&r).is_err());
        r.kind=Kind::Update;r.target=Some("2.0".into());
        assert!(args(&r).is_ok());
        r.target=Some("2.0,123".into());assert!(args(&r).is_err());
        r.identity=Identity{manager:"homebrew".into(),id:"homebrew/cask/example".into(),source:"cask".into(),scope:"prefix".into(),variant:None};
        r.expected_installed=Some("1\n2".into());assert!(args(&r).is_err());
    }
    #[test]fn exact_user_flatpak_reference(){
        assert_eq!(args(&request()).unwrap(),vec!["update","--user","--noninteractive","--assumeyes","app/org.example.App/x86_64/stable"]);
        let mut r=request();r.identity.scope="system".into();assert_eq!(args(&r).unwrap(),vec!["update","--system","--noninteractive","--assumeyes","app/org.example.App/x86_64/stable"]);
    }
    #[test]fn install_options_are_exact_and_never_implicit_upgrade(){
        let mut r=request();r.identity=Identity{manager:"winget".into(),id:"Vendor.App".into(),source:"winget".into(),scope:"user".into(),variant:None};r.kind=Kind::Install;r.expected_installed=None;r.target=None;r.options=Some(NativeOptions{architecture:None,interactive:None,install_version:Some("1.2.3".into()),channel:None,install_location:None,rpm_repository:None});
        let argv=args(&r).unwrap();assert!(argv.windows(2).any(|p|p==["--version","1.2.3"]));assert!(argv.contains(&"--no-upgrade".into()));
        r.options.as_mut().unwrap().install_version=Some("--force".into());assert!(args(&r).is_err());
        r.identity=Identity{manager:"snap".into(),id:"example".into(),source:"snap".into(),scope:"system".into(),variant:None};r.options=Some(NativeOptions{architecture:None,interactive:None,install_version:None,channel:Some("latest/beta".into()),install_location:None,rpm_repository:None});assert_eq!(args(&r).unwrap(),vec!["install","example","--channel=latest/beta"]);r.options.as_mut().unwrap().channel=Some("latest/--devmode".into());assert!(args(&r).is_err());
    }
    #[test]fn store_operations_use_source_and_auth_without_auto_accept(){
        let mut r=request();r.identity=Identity{manager:"msstore".into(),id:"9WZDNCRFJ3Q8".into(),source:"msstore".into(),scope:"user".into(),variant:None};
        for kind in [Kind::Install,Kind::Update,Kind::Uninstall]{r.kind=kind;r.expected_installed=if kind==Kind::Install{None}else{Some("1".into())};r.target=if kind==Kind::Update{Some("2".into())}else{None};let argv=args(&r).unwrap();assert!(argv.windows(2).any(|p|p==["--source","msstore"]));assert!(argv.windows(2).any(|p|p==["--authentication-mode","interactive"]));assert!(!argv.iter().any(|v|v.starts_with("--accept-")));}
        r.identity.scope="machine".into();assert!(args(&r).is_err());
    }
    #[test]fn location_is_absolute_non_device_and_not_a_root(){
        assert!(valid_install_location(r"C:\Apps\Example Folder"));
        for value in [r"C:\",r"C:\..\Other",r"C:\Apps\CON",r"\\server\share",r"C:\Apps\name:stream",r"C:\Apps\trail.",r"C:\Apps\COM1 .txt"]{assert!(!valid_install_location(value),"{value}");}
    }
    #[test]fn rejects_native_source_and_path_like_tokens(){
        let mut r=request();r.identity.source="https:".into();assert!(args(&r).is_err());
        r.identity=Identity{manager:"scoop".into(),id:"C:evil".into(),source:"main".into(),scope:"user".into(),variant:None};assert!(args(&r).is_err());
        r.identity=Identity{manager:"homebrew".into(),id:"owner//formula".into(),source:"formula".into(),scope:"prefix".into(),variant:None};assert!(args(&r).is_err());
    }
    #[test]fn identity_equivalence_preserves_scope_and_non_windows_case(){
        let mut left=request().identity;let mut right=left.clone();right.id=right.id.to_ascii_lowercase();assert!(!same_identity(&left,&right));
        left.manager="winget".into();right.manager="winget".into();assert!(same_identity(&left,&right));right.scope="machine".into();assert!(!same_identity(&left,&right));
    }
    #[test]fn native_initial_install_respects_saved_version_policy(){
        let pinned=serde_json::json!({"pinnedVersion":"1.0","skippedVersions":["2.0"]});
        assert!(install_policy_allows(&pinned,Some("1.0")));
        assert!(!install_policy_allows(&pinned,None));
        assert!(!install_policy_allows(&pinned,Some("2.0")));
        let skipped=serde_json::json!({"skippedVersion":"2.0"});
        assert!(!install_policy_allows(&skipped,None));
        assert!(!install_policy_allows(&skipped,Some("2.0")));
        assert!(install_policy_allows(&skipped,Some("3.0")));
        assert!(install_policy_allows(&serde_json::json!({}),None));
    }
    #[test]fn exact_observation_cannot_turn_a_matching_unknown_or_partial_row_into_absence(){
        let identity=Identity{manager:"winget".into(),id:"Vendor.App".into(),source:"winget".into(),scope:"user".into(),variant:None};
        let row=|version:Option<&str>|query::Package{id:identity.id.clone(),version:version.map(str::to_owned),source:Some(identity.source.clone()),scope:Some(identity.scope.clone()),variant:None,channel:None,repository:None,revision:None};
        let inventory=|packages,truncated|QueryResult{manager:identity.manager.clone(),version:None,packages,truncated};
        let missing=inventory(vec![],false);
        for baseline in [inventory(vec![row(None)],false),inventory(vec![row(Some("1"))],true),inventory(vec![row(Some("2\n3"))],false)]{
            assert!(needs_exact_observation(&baseline,&identity).unwrap());
            assert!(observed_after_exact(&baseline,&missing,&identity).is_err());
            assert_eq!(observed_after_exact(&baseline,&inventory(vec![row(Some("2"))],false),&identity).unwrap().as_deref(),Some("2"));
        }
        let partial=inventory(vec![],true);
        assert!(needs_exact_observation(&partial,&identity).unwrap());
        assert_eq!(observed_after_exact(&partial,&missing,&identity).unwrap(),None);
        assert!(needs_exact_observation(&inventory(vec![row(None),row(None)],true),&identity).is_err());
        assert_eq!(observed(&inventory(vec![row(Some("1.2,345"))],false),&identity).unwrap().as_deref(),Some("1.2,345"));
        for invalid in ["","-2",".2","+2","2\n","2\n3"]{assert!(!version_safe(invalid));}
    }
    #[test]fn native_mutation_requires_exact_pending_catalog_attempt(){
        let r=request();let entry=serde_json::json!({"id":"attempt","sourceId":"test","sourceRef":"flatpak / flathub / org.example.App / user / x86_64/stable","operation":"update","outcome":"reconciliation-required","from":"1.0","to":"2.0"});
        let root=|entries:Vec<serde_json::Value>|serde_json::json!({"operationHistory":entries});
        assert!(require_history_attempt(&root(vec![entry.clone()]),&r,"attempt").is_ok());
        assert!(require_history_attempt(&root(vec![entry.clone(),entry.clone()]),&r,"attempt").is_err());
        for (key,value) in [("sourceId","other"),("sourceRef","other"),("outcome","completed"),("operation","uninstall"),("from","0.1"),("to","3.0")]{let mut changed=entry.clone();changed[key]=serde_json::json!(value);assert!(require_history_attempt(&root(vec![changed]),&r,"attempt").is_err());}
        assert!(require_history_attempt(&root(vec![entry]),&r,"missing").is_err());
    }
    #[test]fn floating_update_cannot_bypass_pin_or_skip_policy(){
        let mut r=request();let target="2.0";
        for policy in [serde_json::json!({"pinnedVersion":target}),serde_json::json!({"skippedVersions":["1.5"]}),serde_json::json!({"skippedVersion":"1.5"})]{
            assert!(!update_policy_allows(&policy,&r.identity,target));
        }
        assert!(update_policy_allows(&serde_json::json!({"skippedVersions":[]}),&r.identity,target));
        r.identity.manager="winget".into();
        assert!(update_policy_allows(&serde_json::json!({"skippedVersions":["1.5"]}),&r.identity,target));
        assert!(!update_policy_allows(&serde_json::json!({"skippedVersions":[target]}),&r.identity,target));
    }
    #[test]fn apt_initial_install_requires_reviewed_exact_version_and_no_removal(){
        let mut r=request();r.identity=Identity{manager:"apt".into(),id:"curl:amd64".into(),source:"apt".into(),scope:"system".into(),variant:None};
        r.kind=Kind::Install;r.expected_installed=None;r.target=None;
        assert!(args(&r).is_err());
        r.options=Some(NativeOptions{install_version:Some("1:2.0-1".into()),..Default::default()});
        assert_eq!(args(&r).unwrap(),vec!["--assume-yes","--no-remove","install","--no-upgrade","curl:amd64=1:2.0-1"]);
        r.options.as_mut().unwrap().install_version=Some("--force".into());assert!(args(&r).is_err());
    }
    #[test]fn restored_native_action_plans_are_scoped_and_version_reviewed(){
        let mut r=request();r.identity=Identity{manager:"macports".into(),id:"curl".into(),source:"macports".into(),scope:"prefix".into(),variant:None};
        r.kind=Kind::Uninstall;r.target=None;r.expected_installed=Some("1.0_0+ssl".into());
        assert_eq!(args(&r).unwrap(),vec!["-N","uninstall","curl","@1.0_0+ssl"]);
        r.kind=Kind::Install;r.expected_installed=None;assert_eq!(args(&r).unwrap(),vec!["-N","install","curl"]);
        r.identity=Identity{manager:"chocolatey".into(),id:"git".into(),source:"local".into(),scope:"prefix".into(),variant:None};
        assert!(args(&r).is_err());r.options=Some(NativeOptions{install_version:Some("2.0".into()),..Default::default()});
        assert_eq!(args(&r).unwrap(),vec!["install","git","--version","2.0","--source","https://community.chocolatey.org/api/v2/","--yes","--no-progress"]);
        for id in ["packages.config","evil.NUPKG","foo.nuspec"]{r.identity.id=id.into();assert!(args(&r).is_err());}
        r.identity=Identity{manager:"dnf".into(),id:"curl.x86_64".into(),source:"rpm".into(),scope:"system".into(),variant:None};
        r.options=Some(NativeOptions{install_version:Some("0:2.0-1".into()),..Default::default()});
        assert_eq!(args(&r).unwrap(),vec!["--assumeyes","--setopt=allow_vendor_change=False","--setopt=obsoletes=False","install","curl-0:2.0-1.x86_64"]);
        r.identity=Identity{manager:"scoop".into(),id:"git".into(),source:"main".into(),scope:"machine".into(),variant:None};r.options=None;
        assert_eq!(args(&r).unwrap(),vec!["install","main/git","--global"]);
        r.kind=Kind::Uninstall;r.expected_installed=Some("1".into());assert_eq!(args(&r).unwrap(),vec!["uninstall","git","--global"]);
    }
    #[test]fn apt_removal_plan_never_purges_or_forces_dependencies(){
        let mut r=request();r.identity=Identity{manager:"apt".into(),id:"curl:amd64".into(),source:"apt".into(),scope:"system".into(),variant:None};
        r.kind=Kind::Uninstall;r.target=None;
        assert_eq!(args(&r).unwrap(),vec!["--remove","--","curl:amd64"]);
        r.identity.id="--force:amd64".into();assert!(args(&r).is_err());
    }
    #[test]fn native_bulk_selectors_and_conflicting_slots_are_blocked(){
        let mut r=request();
        for (manager,source,scope,names) in [
            ("macports","macports","prefix",vec!["all","CURRENT","installed","outdated","leaves","and","macports"]),
            ("chocolatey","local","prefix",vec!["all","ALL","chocolatey"])]{
            r.identity=Identity{manager:manager.into(),id:"example".into(),source:source.into(),scope:scope.into(),variant:None};
            assert!(args(&r).is_ok());
            for id in names{r.identity.id=id.into();assert!(args(&r).is_err());}
        }
        r=request();let mut other=r.identity.clone();other.source="different".into();
        assert!(conflicting_slot(&r.identity,&other));other.scope="system".into();assert!(!conflicting_slot(&r.identity,&other));
        r.identity=Identity{manager:"scoop".into(),id:"Git".into(),source:"main".into(),scope:"user".into(),variant:None};
        other=r.identity.clone();other.id="git".into();other.scope="machine".into();assert!(conflicting_slot(&r.identity,&other));
    }
    #[test]fn denies_flags_and_partial_pacman_upgrade(){
        let mut r=request();r.identity.id="--help".into();assert!(args(&r).is_err());
        let mut r=request();r.identity.manager="pacman".into();assert!(args(&r).is_err());
    }
}

#[cfg(test)]
mod removal_revision_tests{
    use super::*;
    #[test]fn uninstall_requires_exact_installed_revision_and_no_target(){
        for (manager,from,changed) in [("snap","123".to_owned(),"124".to_owned()),("flatpak","a".repeat(64),"b".repeat(64))]{
            let mut request=NativeActionRequest{source_id:"app".into(),identity:Identity{manager:manager.into(),id:"example".into(),source:"local".into(),scope:"user".into(),variant:None},kind:Kind::Uninstall,expected_installed:Some("1".into()),target:None,options:None,expected_revision:Some(from.clone()),target_revision:None};
            let row=serde_json::json!({"nativeInstalledRevision":from});
            assert!(require_reviewed_revisions(&row,&request).is_ok());
            assert!(require_reviewed_revisions(&serde_json::json!({"nativeInstalledRevision":changed}),&request).is_err());
            request.target_revision=Some(changed);assert!(require_reviewed_revisions(&row,&request).is_err());
            request.target_revision=None;request.expected_revision=None;assert!(require_reviewed_revisions(&row,&request).is_err());
        }
    }
}
