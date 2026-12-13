use super::directories;
pub(super) use super::process::{find_executable, native_command};
pub(crate) use super::process::{Capture, run};
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) use super::process::run_raw;
#[cfg(any(windows,target_os="linux"))]
pub(crate) use super::process::run_raw_command;
use super::adapters;
mod unix_parsers;
mod windows_parsers;
use unix_parsers::{flatpak_package, parse_apt_resolve, parse_brew, parse_brew_resolve};
use windows_parsers::{parse_scoop, parse_winget, scoop_structured};
use serde::{Deserialize, Serialize};
use std::{path::Path, sync::atomic::AtomicBool, time::{Duration, Instant}};

const MAX_ROWS: usize = 10000;
const TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ManagerQuery {
    Version,
    Installed,
    Updates,
    Search { query: String },
    Resolve { id:String,source:String },
    #[serde(rename_all="camelCase")]
    Exact { id:String,scope:String,updates:bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub id: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub scope: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub channel: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub repository: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub revision: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub manager: String,
    pub version: Option<String>,
    pub packages: Vec<Package>,
    pub truncated: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Output {
    Version,
    Tabs,
    Pipe,
    Words,
    BrewInventory,
    BrewUpdates,
    AptInstalled,
    RpmInventory,
    RpmRepository,
    RpmOrigin,
    AptSearch,
    Flatpak,
    Macports,
    Snap,
    SnapUpdates,
    SnapSearch,
    FlatpakSearch,
    BrewSearch,
    BrewResolve,
    AptResolve,
    MacportsSearch,
    AurBaseline,
    AurUpdates,
    AurSearch,
    PacmanSearch,
    AptUpdates,
    ArrowUpdates,
    ChocolateyUpdates,
    Winget,
    WingetUpdates,
    Scoop,
    ScoopBaseline,
    ScoopUpdates,
    ScoopSearch,
}

pub(super) struct Plan {
    pub executable: &'static str,
    pub args: Vec<String>,
    pub output: Output,
    pub source: Option<&'static str>,
    pub scope: Option<&'static str>,
}

pub(super) fn verify_winget_reference(executable:&Path,manager:&str,id:&str)->Result<(),String>{
    let source=match manager{"winget"=>"winget","msstore"=>"msstore",_=>return Err("Unsupported WinGet source.".into())};
    let plan=Plan{executable:"winget.exe",args:vec!["search".into(),"--id".into(),id.into(),"--exact".into(),"--source".into(),source.into(),"--disable-interactivity".into()],output:Output::Winget,source:Some(source),scope:None};
    let output=run(executable,&plan.args,Instant::now()+TIMEOUT,false,None)?;
    let (rows,partial)=parse_winget(&output,&plan)?;
    if partial||rows.len()!=1||rows[0].id!=id{return Err("The selected source did not confirm the exact package ID and casing.".into());}
    Ok(())
}
fn winget_slot_evidence(output:&str,source:&'static str,id:&str,expected:Option<&str>)->Result<(),String>{
    // Unscoped output is used as independent evidence of source and competing
    // installations; a missing source column is not evidence of correlation.
    if expected.is_some()&&!windows_parsers::winget_has_source_column(output){
        return Err("WinGet global installation source is unavailable.".into());
    }
    let plan=Plan{executable:"winget.exe",args:vec![],output:Output::Winget,source:Some(source),scope:None};
    let (rows,partial)=parse_winget(output,&plan)?;
    let matches=match expected{
        None=>output=="\0winget-no-applications"&&rows.is_empty(),
        Some(version)=>rows.len()==1&&rows[0].id.eq_ignore_ascii_case(id)&&rows[0].version.as_deref()==Some(version),
    };
    if partial||!matches{return Err("WinGet global installation evidence is ambiguous or conflicts with the selected scope.".into());}
    Ok(())
}
pub(super) fn verify_winget_slot(executable:&Path,manager:&str,id:&str,scope:&str,expected:Option<&str>)->Result<(),String>{
    let source=match manager{"winget"=>"winget","msstore"=>"msstore",_=>return Err("Unsupported WinGet source.".into())};
    let opposite=match scope{"user"=>"machine","machine"=>"user",_=>return Err("Unknown WinGet scope.".into())};
    let deadline=Instant::now()+TIMEOUT;
    let args:Vec<String>=["list","--id",id,"--exact","--disable-interactivity"].iter().map(|v|v.to_string()).collect();
    let output=run(executable,&args,deadline,false,None)?;
    winget_slot_evidence(&output,source,id,expected)?;
    if expected.is_some(){
        let mut args=args;args.extend(["--scope".into(),opposite.into()]);
        let output=run(executable,&args,deadline,false,None)?;
        winget_slot_evidence(&output,source,id,None)?;
    }
    Ok(())
}
fn exact_apt_metadata(output:&str,id:&str,version:&str)->Result<(),String>{
    let (name,_)=id.split_once(':').ok_or("APT identity requires architecture.")?;
    let rows=parse_apt_resolve(output,name)?;
    if rows.len()!=1||rows[0].id!=id||rows[0].version.as_deref()!=Some(version){return Err("APT did not confirm the exact requested architecture and version.".into());}
    Ok(())
}
pub(super) fn verify_apt_reference(dirs:&[std::path::PathBuf],id:&str,version:&str)->Result<(),String>{
    let executable=find_executable("apt-cache",dirs)?;
    let spec=format!("{id}={version}");
    let output=run(&executable,&["show".into(),"--no-all-versions".into(),spec],Instant::now()+TIMEOUT,false,None)?;
    exact_apt_metadata(&output,id,version)
}
#[cfg(test)]
#[test]
fn apt_initial_reference_requires_exact_architecture_and_version(){
    let metadata="Package: example\nVersion: 1:2.0-1\nArchitecture: amd64\n";
    assert!(exact_apt_metadata(metadata,"example:amd64","1:2.0-1").is_ok());
    assert!(exact_apt_metadata(metadata,"example:arm64","1:2.0-1").is_err());
    assert!(exact_apt_metadata(metadata,"example:amd64","1:2.0-2").is_err());
    assert!(exact_apt_metadata(metadata,"other:amd64","1:2.0-1").is_err());
    assert!(exact_apt_metadata("", "example:amd64","1:2.0-1").is_err());
}
fn exact_apt_removal_metadata(output:&str,id:&str,version:&str)->Result<(),String>{
    let mut lines=output.lines();
    let row=lines.next().ok_or("APT removal requires installed package metadata.")?;
    let fields:Vec<_>=row.split('\t').collect();
    if lines.next().is_some()||fields.len()!=6||fields[0]!=id||fields[1]!=version||fields[2]!="ii "||
        !matches!(fields[3],""|"no")||!matches!(fields[4],""|"no")||!matches!(fields[5],"optional"|"extra"){
        return Err("APT removal is limited to exact, installed, unheld, non-essential, unprotected optional packages. Refresh or use the native manager for system packages.".into());
    }
    Ok(())
}
pub(super) fn verify_apt_removal(dirs:&[std::path::PathBuf],id:&str,version:&str)->Result<std::path::PathBuf,String>{
    let dpkg_query=find_executable("dpkg-query",dirs)?;
    let dpkg=find_executable("dpkg",dirs)?;
    let args=vec!["-W".into(),"-f=${Package}:${Architecture}\\t${Version}\\t${db:Status-Abbrev}\\t${Essential}\\t${Protected}\\t${Priority}\\n".into(),"--".into(),id.into()];
    let output=run(&dpkg_query,&args,Instant::now()+TIMEOUT,false,None)?;
    exact_apt_removal_metadata(&output,id,version)?;
    // Native dry-run enforces dependency checks without removing or purging anything.
    run(&dpkg,&["--no-act".into(),"--remove".into(),"--".into(),id.into()],Instant::now()+TIMEOUT,false,None)?;
    let output=run(&dpkg_query,&args,Instant::now()+TIMEOUT,false,None)?;
    exact_apt_removal_metadata(&output,id,version)?;
    Ok(dpkg)
}
#[cfg(test)]
#[test]
fn apt_removal_rejects_protected_held_ambiguous_and_stale_packages(){
    let valid="curl:amd64\t8.1\tii \tno\tno\toptional\n";
    assert!(exact_apt_removal_metadata(valid,"curl:amd64","8.1").is_ok());
    for row in [
        "curl:amd64\t8.1\thi \tno\tno\toptional\n",
        "curl:amd64\t8.1\tii \tyes\tno\toptional\n",
        "curl:amd64\t8.1\tii \tno\tyes\toptional\n",
        "curl:amd64\t8.1\tii \tno\tno\trequired\n",
        "curl:amd64\t8.1\tii \tno\tno\timportant\n",
        "curl:amd64\t8.1\tii \tno\tno\tstandard\n",
        "curl:arm64\t8.1\tii \tno\tno\toptional\n",
        "curl:amd64\t8.2\tii \tno\tno\toptional\n",
        "curl:amd64\t8.1\trc \tno\tno\toptional\n",
        "curl:amd64\t8.1\tii \tno\tno\n",
        ""
    ]{assert!(exact_apt_removal_metadata(row,"curl:amd64","8.1").is_err(),"{row:?}");}
    assert!(exact_apt_removal_metadata(&format!("{valid}{valid}"),"curl:amd64","8.1").is_err());
}
fn strict_macports_version(value:&str)->Option<&str>{
    if value.is_empty()||value.len()>256||!value.as_bytes()[0].is_ascii_alphanumeric()||
        !value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return None;}
    let mut parts=value.split('+');
    let base=parts.next()?;
    if parts.any(|part|part.is_empty()){return None;}
    let (version,revision)=base.rsplit_once('_')?;
    if version.is_empty()||revision.is_empty()||!revision.bytes().all(|b|b.is_ascii_digit()){return None;}
    Some(base)
}
pub(super) fn macports_base(value:&str)->Option<&str>{strict_macports_version(value)}
fn macports_exact_installed(output:&str,id:&str)->Result<Vec<(String,bool)>,String>{
    let mut rows=Vec::new();
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        if matches!(line.trim(),"The following ports are currently installed:"|"No ports are installed."|"None of the specified ports are installed."){continue;}
        let fields:Vec<_>=line.split_whitespace().collect();
        if !(fields.len()==2||fields.len()==3&&fields[2]=="(active)")||fields[0]!=id{return Err("Unexpected exact MacPorts inventory.".into());}
        let version=fields[1].strip_prefix('@').filter(|v|strict_macports_version(v).is_some()).ok_or("Invalid MacPorts installed version.")?;
        rows.push((version.to_owned(),fields.len()==3));
        if rows.len()>100{return Err("Too many installed versions of this port.".into());}
    }
    Ok(rows)
}
pub(super) fn verify_macports_installed(executable:&Path,id:&str,expected:Option<&str>,remove:bool)->Result<(),String>{
    let output=run(executable,&["-q".into(),"installed".into(),id.into()],Instant::now()+TIMEOUT,false,None)?;
    let rows=macports_exact_installed(&output,id)?;
    let active:Vec<_>=rows.iter().filter(|(_,active)|*active).collect();
    let matches=match expected{None=>rows.is_empty(),Some(version)=>active.len()==1&&active[0].0==version&&(!remove||rows.len()==1)};
    if !matches{return Err("MacPorts installed versions are ambiguous, inactive-only, or changed. Review them in the native manager.".into());}
    Ok(())
}
pub(super) fn macports_candidate(executable:&Path,id:&str)->Result<String,String>{
    let read=|field:&str|run(executable,&["-q".into(),"info".into(),"--index".into(),field.into(),id.into()],Instant::now()+TIMEOUT,false,None);
    if read("--name")?.trim()!=id{return Err("MacPorts did not confirm the exact catalog port.".into());}
    let version=read("--version")?;
    let revision=read("--revision")?;
    let candidate=format!("{}_{}",version.trim(),revision.trim());
    if strict_macports_version(&candidate)!=Some(candidate.as_str()){return Err("Invalid MacPorts catalog version or revision.".into());}
    Ok(candidate)
}
fn exact_chocolatey_candidate(output:&str,id:&str,version:&str)->Result<(),String>{
    let plan=Plan{executable:"choco.exe",args:vec![],output:Output::Pipe,source:Some("local"),scope:Some("prefix")};
    let rows=parse(output,&plan);
    if rows.len()!=1||output.lines().filter(|l|!l.trim().is_empty()).count()!=1||
        !rows[0].id.eq_ignore_ascii_case(id)||rows[0].version.as_deref()!=Some(version){return Err("Chocolatey did not confirm the exact community package and version.".into());}
    Ok(())
}
pub(super) fn verify_chocolatey_candidate(executable:&Path,id:&str,version:&str)->Result<(),String>{
    let output=run(executable,&["search".into(),id.into(),"--exact".into(),"--version".into(),version.into(),"--source".into(),"https://community.chocolatey.org/api/v2/".into(),"--limit-output".into(),"--no-progress".into()],Instant::now()+TIMEOUT,false,None)?;
    exact_chocolatey_candidate(&output,id,version)
}
pub(super) fn rpm_repository_valid(repo:&str)->bool{
    !repo.is_empty()&&repo.len()<=128&&repo.as_bytes()[0].is_ascii_alphanumeric()&&repo.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
fn rpm_major(output:&str)->Option<u32>{
    for line in output.lines().take(8){
        let line=line.trim();
        if line.starts_with("dnf5 version ")||line.starts_with("dnf5 version:")||line.starts_with("5."){return Some(5);}
        if line.starts_with("4.")||line.starts_with("dnf version: 4."){return Some(4);}
    }
    None
}
fn rpm_repo_format(major:u32,origin:bool)->String{
    let tag=if origin{"from_repo"}else{"repoid"};
    format!("%{{name}}.%{{arch}}\t%{{evr}}\t%{{{tag}}}{}",if major==5{"\\n"}else{""})
}
fn rpm_repo_rows(output:&str,origin:bool)->Result<Vec<Package>,String>{
    let mut rows=Vec::new();
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        let [id,version,repo]=fields.as_slice()else{return Err("Unexpected DNF repository metadata.".into());};
        let version=if let Some(rest)=version.strip_prefix("(none):"){format!("0:{rest}")}else if version.contains(':'){version.to_string()}else{format!("0:{version}")};
        if super::adapters::rpm_version_target(id,&version,true).is_err(){return Err("Invalid RPM identity or EVR.".into());}
        let mut row=package(id,Some(&version),Some("rpm"),Some("system")).ok_or("Invalid RPM package row.")?;
        if rpm_repository_valid(repo){row.repository=Some((*repo).into());}
        else if !origin||!matches!(*repo,""|"@System"|"@commandline"|"(none)"|"<unknown>"){return Err("Invalid RPM repository metadata.".into());}
        rows.push(row);
        if rows.len()>MAX_ROWS{return Err("RPM repository query exceeds the result limit.".into());}
    }
    Ok(rows)
}
fn merge_rpm_origin(rows:&mut [Package],evidence:&[Package]){
    let mut by_id=std::collections::HashMap::<&str,Option<&Package>>::new();
    for row in evidence{by_id.entry(row.id.as_str()).and_modify(|v|*v=None).or_insert(Some(row));}
    let mut counts=std::collections::HashMap::<String,usize>::new();
    for row in rows.iter(){*counts.entry(row.id.clone()).or_default()+=1;}
    for row in rows{
        if counts.get(&row.id)==Some(&1){
            if let Some(Some(proof))=by_id.get(row.id.as_str()){if row.version==proof.version{row.repository=proof.repository.clone();}}
        }
    }
}
pub(super) fn rpm_repository_observation(result:&QueryResult,id:&str,repository:&str,updates:bool)->Result<QueryResult,String>{
    if result.manager!="dnf"||!rpm_repository_valid(repository){return Err("Invalid RPM repository observation.".into());}
    let matching:Vec<_>=result.packages.iter().filter(|row|row.id==id).collect();
    if matching.iter().any(|row|row.source.as_deref()!=Some("rpm")||row.scope.as_deref()!=Some("system")||row.variant.is_some()){
        return Err("RPM package identity or scope conflicts with the selected slot.".into());
    }
    if !updates&&(!matching.is_empty()&&(matching.len()!=1||matching[0].repository.as_deref()!=Some(repository))){
        return Err("Installed RPM repository is unknown or differs from the selected repository.".into());
    }
    if updates&&matching.iter().any(|row|!row.repository.as_deref().is_some_and(rpm_repository_valid)){return Err("RPM candidate repository is unknown.".into());}
    let packages:Vec<_>=result.packages.iter().filter(|row|row.id==id&&(!updates||row.repository.as_deref()==Some(repository))).cloned().collect();
    if packages.len()>1{return Err("More than one RPM version matches the selected repository.".into());}
    // An empty repository-filtered upgrade result is not proof of no updates.
    let truncated=result.truncated||updates&&matching.iter().all(|row|row.repository.as_deref()!=Some(repository));
    Ok(QueryResult{manager:result.manager.clone(),version:result.version.clone(),packages,truncated})
}
fn unique_rpm_repository(output:&str,id:&str,version:&str)->Result<String,String>{
    let mut repository=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=3||fields[0]!=id{return Err("Unexpected RPM candidate identity.".into());}
        let found=if let Some(rest)=fields[1].strip_prefix("(none):"){format!("0:{rest}")}else if fields[1].contains(':'){fields[1].to_owned()}else{format!("0:{}",fields[1])};
        let repo=fields[2];
        if found!=version||!rpm_repository_valid(repo){return Err("Invalid RPM version or repository metadata.".into());}
        if repository.replace(repo.to_owned()).is_some(){return Err("RPM candidate repository is ambiguous.".into());}
    }
    repository.ok_or("Exact RPM candidate not found in an enabled cached repository.".into())
}
pub(super) fn verify_rpm_candidate(executable:&Path,id:&str,version:&str,update:bool,selected:Option<&str>)->Result<(String,u32),String>{
    let major=rpm_major(&run(executable,&["--version".into()],Instant::now()+TIMEOUT,false,None)?).ok_or("Unsupported DNF version.")?;
    let spec=super::adapters::rpm_version_target(id,version,true)?;
    let mut args=vec!["--cacheonly".into(),"--quiet".into()];
    if let Some(repo)=selected{if !rpm_repository_valid(repo){return Err("Invalid RPM repository.".into());}args.push(format!("--repo={repo}"));}
    args.extend(["repoquery".into(),if update{"--upgrades".into()}else{"--available".into()},"--queryformat".into(),rpm_repo_format(major,false),spec]);
    let output=run(executable,&args,Instant::now()+TIMEOUT,false,None)?;
    let repository=unique_rpm_repository(&output,id,version)?;
    if selected.is_some_and(|repo|repo!=repository){return Err("Selected RPM repository did not confirm the reviewed candidate.".into());}
    Ok((repository,major))
}
fn exact_rpm_installed(output:&str,id:&str,version:&str)->Result<(),String>{
    let mut rows=output.lines().filter(|l|!l.trim().is_empty());
    let row=rows.next().ok_or("Exact installed RPM is missing.")?;
    let fields:Vec<_>=row.split('\t').collect();
    if fields.as_slice()!=[id,version]||rows.next().is_some(){return Err("Installed RPM identity or version changed or is ambiguous.".into());}
    Ok(())
}
#[cfg(target_os="linux")]
fn verify_rpm_protections(name:&str)->Result<(),String>{
    // RPM does not read DNF's protected-package policy. Preserve the standard
    // protected lists and refuse custom policy instead of guessing its meaning.
    let read=|path:&Path|->Result<Option<String>,String>{
        use std::io::Read;
        let meta=match std::fs::symlink_metadata(path){Ok(m)=>m,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(_)=>return Err("Could not inspect RPM protection policy.".into())};
        if !meta.file_type().is_file()||meta.len()>65536{return Err("Unsupported RPM protection policy file.".into());}
        let file=std::fs::File::open(path).map_err(|_|"Could not read RPM protection policy.")?;
        let mut data=String::new();file.take(65537).read_to_string(&mut data).map_err(|_|"Could not read RPM protection policy.")?;
        if data.len()>65536{return Err("RPM protection policy is too large.".into());}
        Ok(Some(data))
    };
    for file in ["/etc/dnf/dnf.conf","/etc/dnf/dnf5.conf","/etc/yum.conf"]{
        if let Some(data)=read(Path::new(file))?{
            if data.lines().any(|line|{let v=line.trim_start();!v.starts_with('#')&&!v.starts_with(';')&&v.split_once('=').is_some_and(|(key,_)|matches!(key.trim(),"protected_packages"|"protect_running_kernel"|"installonlypkgs"))}){return Err("Custom protected-package policy requires removal through the native package manager.".into());}
        }
    }
    for dir in ["/etc/dnf/libdnf5.conf.d","/usr/share/dnf5/libdnf.conf.d","/etc/dnf/dnf.conf.d"]{
        match std::fs::read_dir(dir){Ok(entries)=>{for (index,entry) in entries.enumerate(){if index>=256{return Err("Too many RPM protection override files.".into());}let entry=entry.map_err(|_|"Could not inspect RPM protection overrides.")?;if entry.path().extension().and_then(|v|v.to_str())==Some("conf"){if let Some(data)=read(&entry.path())?{if data.lines().any(|line|{let v=line.trim_start();!v.starts_with('#')&&!v.starts_with(';')&&v.split_once('=').is_some_and(|(key,_)|matches!(key.trim(),"protected_packages"|"protect_running_kernel"|"installonlypkgs"))}){return Err("Custom RPM protection overrides require native removal.".into());}}}}},Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},Err(_)=>return Err("Could not inspect RPM protection overrides.".into())}
    }
    for dir in ["/etc/dnf/protected.d","/etc/yum/protected.d"]{
        let entries=match std::fs::read_dir(dir){Ok(v)=>v,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>return Err("Could not inspect protected RPM package lists.".into())};
        for (index,entry) in entries.enumerate(){
            if index>=256{return Err("Too many RPM protection files.".into());}
            let entry=entry.map_err(|_|"Could not inspect RPM protection file.")?;
            if entry.path().extension().and_then(|v|v.to_str())!=Some("conf"){continue;}
            if let Some(data)=read(&entry.path())?{
                for line in data.lines(){let rule=line.split('#').next().unwrap_or("").trim();if rule.is_empty(){continue;}
                    // Unknown patterns are deliberately not evaluated by a different engine.
                    if !rule.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b))||rule==name{return Err("RPM is protected or protection policy is not understood; use native removal.".into());}
                }
            }
        }
    }
    Ok(())
}
pub(super) fn verify_rpm_removal(dirs:&[std::path::PathBuf],id:&str,version:&str)->Result<std::path::PathBuf,String>{
    let (name,_)=id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
    if super::adapters::rpm_protected(name){return Err("Core RPM packages require native system maintenance.".into());}
    let spec=super::adapters::rpm_version_target(id,version,false)?;
    #[cfg(target_os="linux")] verify_rpm_protections(name)?;
    let rpm=find_executable("rpm",dirs)?;
    let args=vec!["-q".into(),"--qf".into(),"%{NAME}.%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n".into(),"--".into(),id.into()];
    let observe=||->Result<(),String>{exact_rpm_installed(&run(&rpm,&args,Instant::now()+TIMEOUT,false,None)?,id,version)};
    observe()?;
    run(&rpm,&["-e".into(),"--test".into(),"--".into(),spec],Instant::now()+TIMEOUT,false,None)?;
    observe()?;
    Ok(rpm)
}
#[cfg(test)]
#[test]
fn rpm_removal_requires_single_exact_nevra_and_blocks_core_names(){
    assert!(exact_rpm_installed("foo.x86_64\t0:1.2-3\n","foo.x86_64","0:1.2-3").is_ok());
    for row in ["foo.x86_64\t1:1.2-3","foo.i686\t0:1.2-3","foo.x86_64\t0:1.2-3\nfoo.x86_64\t0:1.2-3",""]{assert!(exact_rpm_installed(row,"foo.x86_64","0:1.2-3").is_err());}
    for name in ["kernel-core","dnf5","rpm-libs","glibc","systemd-udev","grub2-common","sudo"]{assert!(super::adapters::rpm_protected(name));}
    assert!(!super::adapters::rpm_protected("curl"));
    assert_eq!(super::adapters::rpm_version_target("foo.x86_64","2:1.2-3",false).unwrap(),"foo-1.2-3.x86_64");
    assert!(super::adapters::rpm_version_target("foo.x86_64","2:--bad",true).is_err());
}
#[cfg(test)]
#[test]
fn legacy_candidate_checks_require_exact_unambiguous_metadata(){
    assert_eq!(macports_base("2.0_1+ssl"),Some("2.0_1"));
    assert_eq!(macports_base("2.0"),None);
    assert_eq!(macports_exact_installed("foo @1.0_0+ssl (active)\nfoo @0.9_0\n","foo").unwrap(),vec![("1.0_0+ssl".into(),true),("0.9_0".into(),false)]);
    assert!(macports_exact_installed("other @1.0_0 (active)","foo").is_err());
    assert!(macports_exact_installed("foo @broken (active)","foo").is_err());
    assert!(exact_chocolatey_candidate("Git|2.0\n","git","2.0").is_ok());
    assert!(exact_chocolatey_candidate("Git|2.0\nGit|2.0\n","git","2.0").is_err());
    assert!(exact_chocolatey_candidate("Git|2.1","git","2.0").is_err());
    assert_eq!(unique_rpm_repository("curl.x86_64\t2.0-1\tupdates\n","curl.x86_64","0:2.0-1").unwrap(),"updates");
    assert!(unique_rpm_repository("curl.x86_64\t2.0-1\tupdates\ncurl.x86_64\t2.0-1\tother","curl.x86_64","0:2.0-1").is_err());
    assert!(unique_rpm_repository("curl.i686\t2.0-1\tupdates","curl.x86_64","0:2.0-1").is_err());
    assert!(unique_rpm_repository("curl.x86_64\t2.0-1\t*","curl.x86_64","0:2.0-1").is_err());
}
fn flatpak_scope(scope:&str)->Result<&'static str,String>{
    match scope{"user"=>Ok("--user"),"system"=>Ok("--system"),_=>Err("Unsupported Flatpak scope.".into())}
}
fn flatpak_commit(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_hexdigit())}
fn exact_flatpak_update(output:&str,reference:&str,remote:&str,version:&str)->Result<String,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=4{return Err("Unexpected Flatpak update listing.".into());}
        let raw=fields[0].trim();
        if matches!(raw,"Ref"|"Reference")&&fields[1].trim()=="Origin"{continue;}
        let id=if raw.starts_with("app/"){raw.to_owned()}else{format!("app/{raw}")};
        if id!=reference{continue;}
        let commit=fields[3].trim();
        if fields[1].trim()!=remote||fields[2].trim()!=version||!flatpak_commit(commit)||matched.is_some(){return Err("Flatpak update version or commit is ambiguous.".into());}
        matched=Some(commit.to_ascii_lowercase());
    }
    matched.ok_or("Exact Flatpak update commit is unavailable.".into())
}
pub(super) fn flatpak_update_commit(exe:&Path,scope:&str,reference:&str,remote:&str,version:&str)->Result<String,String>{
    let flag=flatpak_scope(scope)?;
    let output=run(exe,&["remote-ls".into(),"--updates".into(),"--app".into(),flag.into(),"--columns=ref:f,origin:f,version:f,commit:f".into()],Instant::now()+TIMEOUT,false,None)?;
    exact_flatpak_update(&output,reference,remote,version)
}
pub(super) fn flatpak_installed_commit(exe:&Path,scope:&str,reference:&str)->Result<String,String>{
    let flag=flatpak_scope(scope)?;
    let output=run(exe,&["info".into(),flag.into(),"--show-commit".into(),reference.into()],Instant::now()+TIMEOUT,false,None)?;
    let value=output.trim();
    if !flatpak_commit(value){return Err("Flatpak installed commit is unavailable.".into());}
    Ok(value.to_ascii_lowercase())
}
fn store_revision(value:&str)->bool{!value.is_empty()&&!value.starts_with('0')&&value.bytes().all(|b|b.is_ascii_digit())&&value.parse::<u64>().is_ok_and(|v|v<=i64::MAX as u64)}
fn exact_snap_revision(output:&str,id:&str,version:&str,installed:bool)->Result<String,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.first()==Some(&"Name")||matches!(line.trim(),"All snaps up to date."|"No snaps are installed yet."){continue;}
        if fields.len()<6{return Err("Unexpected Snap revision listing.".into());}
        if fields[0]!=id{continue;}
        if fields[1]!=version||!store_revision(fields[2])||matched.is_some()||installed&&fields[5].split(',').any(|v|v=="disabled"){return Err("Snap version or store revision is ambiguous.".into());}
        matched=Some(fields[2].to_owned());
    }
    matched.ok_or("Exact Snap store revision is unavailable.".into())
}
pub(super) fn snap_revision(exe:&Path,id:&str,version:&str,installed:bool)->Result<String,String>{
    let mut args=if installed{vec!["list".into()]}else{vec!["refresh".into(),"--list".into()]};
    args.extend(["--color=never".into(),"--unicode=never".into()]);
    let output=run(exe,&args,Instant::now()+TIMEOUT,false,None)?;
    exact_snap_revision(&output,id,version,installed)
}
#[cfg(test)]
#[test]
fn revision_queries_bind_exact_scope_source_and_version(){
    let commit="a".repeat(64);
    let row=format!("org.example.App/x86_64/stable\tflathub\t2\t{commit}");
    let reference="app/org.example.App/x86_64/stable";
    assert_eq!(exact_flatpak_update(&row,reference,"flathub","2").unwrap(),commit);
    assert!(exact_flatpak_update(&row,reference,"other","2").is_err());
    assert!(exact_flatpak_update(&row,reference,"flathub","3").is_err());
    assert!(exact_flatpak_update(&format!("{row}\n{row}"),reference,"flathub","2").is_err());
    assert!(exact_flatpak_update(&row.replace(&commit,"abcd"),reference,"flathub","2").is_err());
    assert_eq!(exact_snap_revision("foo 2 14 2MB example -","foo","2",false).unwrap(),"14");
    for row in ["foo 2 x14 2MB example -","foo 3 14 2MB example -","foo 2 14 2MB example -\nfoo 2 15 2MB example -","foo 2 0 2MB example -"]{assert!(exact_snap_revision(row,"foo","2",false).is_err());}
    assert!(exact_snap_revision("foo 2 14 latest/stable example disabled","foo","2",true).is_err());
}
pub(super) fn verify_flatpak_reference(executable:&Path,scope:&str,remote:&str,reference:&str)->Result<(),String>{
    let scope=match scope{"user"=>"--user","system"=>"--system",_=>return Err("Unsupported Flatpak scope.".into())};
    let output=run(executable,&["remote-info".into(),scope.into(),"--show-ref".into(),remote.into(),reference.into()],Instant::now()+TIMEOUT,false,None)?;
    if output.trim()!=reference{return Err("The remote did not confirm the exact application reference.".into());}
    Ok(())
}
fn flatpak_search_arch(row:&mut Package,arch:&str){
    if let Some(branch)=row.channel.take(){
        let valid=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b));
        if valid(arch)&&valid(&branch)&&row.source.as_deref().is_some_and(valid){row.variant=Some(format!("{arch}/{branch}"));}
    }
}
pub(super) fn valid_search(value: &str) -> bool {
    !value.is_empty() && value.len()<=128 && !value.starts_with('-') &&
        value.bytes().all(|b|b.is_ascii_alphanumeric() || b" ._+-".contains(&b)) && value.trim()==value
}

pub(super) fn package(id: &str, version: Option<&str>, source: Option<&str>, scope: Option<&str>) -> Option<Package> {
    let id=id.trim();
    if id.is_empty() || id.len()>256 || id.starts_with('-') || !id.bytes().all(|b|b.is_ascii_alphanumeric() || b"._+@:/-".contains(&b)) { return None; }
    let field=|value:Option<&str>|value.map(str::trim).filter(|v|!v.is_empty() && v.len()<=256 && !v.chars().any(char::is_control)).map(str::to_owned);
    Some(Package {id:id.into(),version:field(version),source:field(source),scope:field(scope),variant:None,channel:None,repository:None,revision:None})
}

fn aur_search_rows(text:&str)->Result<(Vec<Package>,bool),String>{
    let mut rows=Vec::new();
    let mut partial=false;
    for line in text.lines().filter(|line|!line.trim().is_empty()&&!line.starts_with(char::is_whitespace)){
        let mut fields=line.split_whitespace();
        let row=fields.next().and_then(|v|v.strip_prefix("aur/")).zip(fields.next()).and_then(|(id,version)|{
            if !id.as_bytes().first().is_some_and(|b|b.is_ascii_alphanumeric())||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@-".contains(&b))||
                !super::adapters::valid_identity(&super::actions::Identity{manager:"aur".into(),id:id.into(),source:"foreign".into(),scope:"system".into(),variant:None}){return None;}
            package(id,Some(version),Some("aur"),Some("system")).filter(|p|p.version.is_some())
        });
        if let Some(row)=row{rows.push(row);}else{partial=true;}
        if rows.len()>500{rows.truncate(500);partial=true;break;}
    }
    Ok((rows,partial))
}
fn macports_inventory(text:&str,plan:&Plan)->Result<Vec<Package>,String>{
    use std::collections::BTreeMap;
    let mut groups:BTreeMap<&str,Vec<(&str,bool)>>=BTreeMap::new();
    let mut count=0usize;
    for line in text.lines().map(str::trim).filter(|line|!line.is_empty()){
        if matches!(line,"The following ports are currently installed:"|"No ports are installed."|"None of the specified ports are installed."){continue;}
        let fields:Vec<_>=line.split_whitespace().collect();
        if !(fields.len()==2||fields.len()==3&&fields[2]=="(active)"){return Err("Unexpected MacPorts inventory.".into());}
        let version=fields[1].strip_prefix('@').filter(|v|strict_macports_version(v).is_some()).ok_or("Invalid MacPorts installed version.")?;
        if package(fields[0],None,plan.source,plan.scope).is_none(){return Err("Invalid MacPorts package ID.".into());}
        count+=1;if count>MAX_ROWS{return Err("MacPorts inventory exceeds the safety limit.".into());}
        groups.entry(fields[0]).or_default().push((version,fields.len()==3));
    }
    let mut result=Vec::new();
    for (id,versions) in groups{
        let active:Vec<_>=versions.iter().filter(|(_,active)|*active).collect();
        // Preserve inactive-only or ambiguous ports as unknown, never absent.
        let version=if active.len()==1{Some(active[0].0)}else{None};
        result.push(package(id,version,plan.source,plan.scope).ok_or("Invalid MacPorts package ID.")?);
    }
    Ok(result)
}
pub(super) fn parse(text: &str, plan: &Plan) -> Vec<Package> {
    let mut result=Vec::new();
    for line in text.lines() {
        let row=match plan.output {
            Output::Tabs|Output::Pipe|Output::Flatpak|Output::AptInstalled|Output::RpmInventory => {
                let sep=if matches!(plan.output,Output::Pipe) {'|'} else {'\t'};
                let fields:Vec<_>=line.split(sep).collect();
                match (plan.output,fields.as_slice()) {
                    (Output::AptInstalled,[id,ver,state]) if matches!(*state,"ii "|"hi ") => package(id,Some(ver),plan.source,plan.scope).filter(|row|row.version.is_some()),
                    (Output::Flatpak,[reference,ver,remote]) => flatpak_package(reference,ver,remote,plan.scope),
                    (Output::Flatpak,[reference,ver,remote,commit]) => flatpak_package(reference,ver,remote,plan.scope).map(|mut row|{if flatpak_commit(commit.trim()){row.revision=Some(commit.trim().to_ascii_lowercase());}row}),
                    (Output::Tabs|Output::Pipe,[id,ver]) => package(id,Some(ver),plan.source,plan.scope),
                    (Output::RpmInventory,[id,ver]) => {let normalized=if ver.contains(':'){ver.to_string()}else{format!("0:{ver}")};package(id,Some(&normalized),plan.source,plan.scope)},
                    _=>None,
                }
            },
            Output::AptUpdates => {
                let mut fields=line.split_whitespace();
                let name=fields.next().and_then(|part|part.split_once('/')).map(|(name,_)|name);
                let version=fields.next();
                let arch=fields.next();
                name.zip(version).zip(arch).and_then(|((name,version),arch)|{
                    if !line.contains("[upgradable from:"){return None;}
                    package(&format!("{name}:{arch}"),Some(version),plan.source,plan.scope)
                })
            },
            Output::ArrowUpdates|Output::AurUpdates => {
                let fields:Vec<_>=line.split_whitespace().collect();
                match fields.as_slice(){
                    [id,_old,"->",new,..]|[id,_old,"<",new,..]=>package(id,Some(new.trim_start_matches('@')),plan.source,plan.scope),
                    [id,new] if matches!(plan.output,Output::AurUpdates)=>package(id,Some(new),plan.source,plan.scope),
                    _=>None,
                }
            },
            Output::ChocolateyUpdates => {
                let fields:Vec<_>=line.split('|').collect();
                match fields.as_slice(){
                    [id,_current,new,pinned] if pinned.eq_ignore_ascii_case("false")=>package(id,Some(new),plan.source,plan.scope),
                    _=>None,
                }
            },
            Output::FlatpakSearch=>{
                let fields:Vec<_>=line.split('\t').collect();
                match fields.as_slice(){[id,version,branch,remotes] if !remotes.contains(',')&& !branch.is_empty()=>{
                    let mut row=package(id,Some(version),Some(remotes),plan.scope);
                    if let Some(row)=&mut row{row.channel=Some(branch.to_string());}
                    row
                },_=>None}
            },
            Output::BrewSearch=>{
                let id=line.trim();
                package(id,None,plan.source,plan.scope)
            },
            Output::MacportsSearch=>{
                let fields:Vec<_>=line.split('\t').collect();
                if fields.len()>=2{package(fields[0],Some(fields[1].trim_start_matches('@')),plan.source,plan.scope)}else{None}
            },
            Output::AptSearch => line.split_once(" - ").and_then(|(id,_)|package(id,None,plan.source,plan.scope)),
            Output::Words|Output::AurBaseline|Output::Macports|Output::Snap|Output::SnapUpdates|Output::SnapSearch|Output::PacmanSearch => {
                let mut fields=line.split_whitespace();
                let id=fields.next(); let ver=fields.next();
                match plan.output {
                    Output::Words|Output::AurBaseline => id.zip(ver).filter(|_|fields.next().is_none()).and_then(|(id,ver)|package(id,Some(ver),plan.source,plan.scope)),
                    Output::Macports => id.zip(ver).filter(|(_,ver)|ver.starts_with('@')).and_then(|(id,ver)|package(id,Some(ver.trim_start_matches('@')),plan.source,plan.scope)),
                    Output::Snap|Output::SnapUpdates|Output::SnapSearch => {
                        if line.starts_with("Name ")||line.trim()=="All snaps up to date."||line.trim()=="No snaps are installed yet."{None}else{
                            id.zip(ver).filter(|(id,_)|id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-')&&id.len()>=2).and_then(|(id,ver)|{
                                let mut row=package(id,Some(ver),plan.source,plan.scope)?;
                                if matches!(plan.output,Output::Snap|Output::SnapUpdates){let revision=fields.next();if revision.is_some_and(store_revision){row.revision=revision.map(str::to_owned);}if matches!(plan.output,Output::Snap){row.channel=fields.next().map(str::to_owned);}}
                                Some(row)
                            })
                        }
                    },
                    Output::PacmanSearch => if line.starts_with(char::is_whitespace) { None } else {
                        id.zip(ver).and_then(|(id,ver)|id.split_once('/').and_then(|(repo,name)|package(name,Some(ver),Some(repo),plan.scope)))
                    },
                    _=>None,
                }
            },
            Output::AurSearch|Output::RpmRepository|Output::RpmOrigin|Output::Version|Output::Winget|Output::WingetUpdates|Output::Scoop|Output::ScoopBaseline|Output::ScoopUpdates|Output::ScoopSearch|Output::BrewInventory|Output::BrewUpdates|Output::BrewResolve|Output::AptResolve=>None,
        };
        if let Some(row)=row { result.push(row); if result.len()>MAX_ROWS {break;} }
    }
    result
}

pub(super) fn valid_resolve_id(manager:&str,id:&str)->bool{
    if id.is_empty()||id.len()>256{return false;}
    let apt=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b"+.-".contains(&b));
    let brew=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@-".contains(&b));
    match manager{"apt"=>apt(id),"homebrew"=>matches!(id.split('/').count(),1|3)&&id.split('/').all(brew),_=>false}
}
pub fn query(manager: &str, request: ManagerQuery) -> Result<QueryResult,String> {query_with_cancel(manager,request,None)}
pub(super) fn query_with_cancel(manager:&str,request:ManagerQuery,cancel:Option<&AtomicBool>)->Result<QueryResult,String>{
    query_until(manager,request,cancel,Instant::now()+TIMEOUT)
}
pub(super) fn query_until(manager:&str,request:ManagerQuery,cancel:Option<&AtomicBool>,deadline:Instant)->Result<QueryResult,String>{
    let deadline=deadline.min(Instant::now()+TIMEOUT);
    if Instant::now()>=deadline{return Err("Package query deadline exceeded.".into());}
    if cancel.is_some_and(|flag|flag.load(std::sync::atomic::Ordering::Acquire)){return Err("Package query cancelled.".into());}
    let descriptor=adapters::contracts().get(manager).filter(|item|item.platform==std::env::consts::OS).ok_or("Unknown manager or unsupported operating system.")?;
    let dirs=directories(std::env::var_os("PATH"),&descriptor.platform);
    let primary=if manager=="homebrew"{find_executable("brew",&dirs)?}else{descriptor.executables.iter().find_map(|name|find_executable(name,&dirs).ok()).ok_or("Package manager is not installed or not on PATH.")?};
    let result=query_with_diagnostics(manager,&primary,request,|name,args,empty_exit_one|{
        let exe=find_executable(name,&dirs)?;
        super::process::run_query(&exe,args,deadline,empty_exit_one,cancel)
    })?;
    if Instant::now()>=deadline{return Err("Package query deadline exceeded.".into());}
    if cancel.is_some_and(|flag|flag.load(std::sync::atomic::Ordering::Acquire)){return Err("Package query cancelled.".into());}
    Ok(result)
}
#[cfg(test)]
fn query_with_runner(manager:&str,primary:&Path,request:ManagerQuery,mut runner:impl FnMut(&str,&[String],bool)->Result<String,String>)->Result<QueryResult,String>{
    query_with_diagnostics(manager,primary,request,|name,args,empty|runner(name,args,empty).map(|stdout|super::process::QueryOutput{stdout,uncertain:false}))
}
fn query_with_diagnostics(manager:&str,primary:&Path,request:ManagerQuery,mut runner:impl FnMut(&str,&[String],bool)->Result<super::process::QueryOutput,String>)->Result<QueryResult,String>{
    let exact=|output:super::process::QueryOutput|->Result<String,String>{
        if output.uncertain{return Err("Package manager metadata observation is incomplete.".into());}
        Ok(output.stdout)
    };
    let name=primary.file_name().and_then(|v|v.to_str()).ok_or("Invalid manager executable name.")?;
    let major=if manager=="chocolatey" && matches!(&request,ManagerQuery::Installed) {
        let output=exact(runner(name,&["--version".into()],false)?)?;
        output.trim().split('.').next().and_then(|v|v.parse::<u32>().ok())
    }else if manager=="dnf"&&!matches!(&request,ManagerQuery::Version){
        let output=exact(runner(name,&["--version".into()],false)?)?;
        Some(rpm_major(&output).ok_or("Unsupported DNF version.")?)
    }else{None};
    let plans=adapters::plans(manager,primary,&request,major)?;
    let flatpak_arch=if manager=="flatpak"&&matches!(&request,ManagerQuery::Search{..}){Some(exact(runner(name,&["--default-arch".into()],false)?)?.trim().to_owned())}else{None};
    let mut packages=Vec::new(); let mut version=None; let mut truncated=false;let mut scoop_baseline=Vec::new();let mut aur_baseline=Vec::new();
    for plan in plans {
        let empty_ok=matches!(manager,"pacman"|"aur")&&matches!(&request,ManagerQuery::Installed|ManagerQuery::Updates)||manager=="aur"&&matches!(&request,ManagerQuery::Search{..});
        // Optional origin evidence must never hide the independently observed RPM database.
        let output=match runner(plan.executable,&plan.args,empty_ok){
            Ok(output)=>output,Err(_) if matches!(plan.output,Output::RpmOrigin)=>continue,Err(error)=>return Err(error),
        };
        if matches!(plan.output,Output::RpmOrigin)&&output.uncertain{continue;}
        if matches!(plan.output,Output::Version)&&output.uncertain{return Err("Package manager version observation is incomplete.".into());}
        truncated|=output.uncertain;
        let output=output.stdout;
        if matches!(plan.output,Output::Version) {
            version=output.lines().map(str::trim).find(|line|!line.is_empty()).filter(|line|line.len()<=256&&!line.chars().any(char::is_control)).map(str::to_owned);
            if version.is_none() {return Err("Package manager returned missing or invalid version evidence.".into());}
        } else {
            let mut rows=match plan.output {
                Output::RpmOrigin=>{if let Ok(rows)=rpm_repo_rows(&output,true){merge_rpm_origin(&mut packages,&rows);}continue;},
                Output::RpmRepository=>rpm_repo_rows(&output,false)?,
                Output::Macports=>macports_inventory(&output,&plan)?,
                Output::AurSearch=>{let (rows,partial)=aur_search_rows(&output)?;truncated|=partial;rows},
                Output::Winget|Output::WingetUpdates=>{let (rows,partial)=parse_winget(&output,&plan)?;truncated|=partial;rows},
                Output::Scoop=>{let (rows,partial)=parse_scoop(&output)?;truncated|=partial;rows},
                Output::ScoopBaseline=>{let (rows,partial)=parse_scoop(&output)?;scoop_baseline=rows;truncated|=partial;continue;},
                Output::ScoopUpdates|Output::ScoopSearch=>{let (rows,partial)=scoop_structured(&output,if matches!(plan.output,Output::ScoopUpdates){Some(&scoop_baseline)}else{None})?;truncated|=partial;rows},
                Output::AptResolve|Output::BrewResolve=>{
                    let ManagerQuery::Resolve{id,source}=&request else{return Err("Invalid resolution request.".into());};
                    if matches!(plan.output,Output::AptResolve){parse_apt_resolve(&output,id)?}else{parse_brew_resolve(&output,id,source)?}
                },
                Output::BrewInventory|Output::BrewUpdates=>{let (rows,partial)=parse_brew(&output,matches!(plan.output,Output::BrewUpdates))?;truncated|=partial;rows},
                Output::AurBaseline=>{
                    aur_baseline=parse(&output,&plan);
                    if output.lines().filter(|line|!line.trim().is_empty()).count()!=aur_baseline.len(){return Err("Foreign package inventory is incomplete.".into());}
                    if aur_baseline.is_empty(){return Ok(QueryResult{manager:manager.into(),version:None,packages:vec![],truncated});}
                    continue;
                },
                Output::AurUpdates=>{
                    // Only local foreign identities may receive helper-reported update hints.
                    let mut counts=std::collections::HashMap::new();
                    for row in &aur_baseline{*counts.entry(row.id.as_str()).or_insert(0usize)+=1;}
                    parse(&output,&plan).into_iter().filter(|row|counts.get(row.id.as_str())==Some(&1)).collect()
                },
                _=>parse(&output,&plan),
            };
            if matches!(plan.output,Output::AurUpdates|Output::BrewSearch|Output::MacportsSearch|Output::FlatpakSearch){truncated=true;}
            if matches!(plan.output,Output::Flatpak|Output::Tabs|Output::Pipe|Output::Words|Output::AptInstalled|Output::RpmInventory|Output::ArrowUpdates|Output::Snap|Output::SnapUpdates|Output::SnapSearch|Output::AptUpdates|Output::AurUpdates|Output::FlatpakSearch|Output::BrewSearch|Output::MacportsSearch|Output::ChocolateyUpdates|Output::AptSearch|Output::PacmanSearch){
                let non_data=|line:&str|line.trim().is_empty()||match plan.output {
                    Output::Flatpak=>line.starts_with("Ref\t")||line.starts_with("Reference\t"),
                    Output::Snap|Output::SnapUpdates|Output::SnapSearch=>line.starts_with("Name ")||line.trim()=="All snaps up to date."||line.trim()=="No snaps are installed yet.",
                    Output::AptUpdates=>line.trim()=="Listing...",
                    Output::PacmanSearch=>line.starts_with(char::is_whitespace),
                    Output::ChocolateyUpdates=>{let fields:Vec<_>=line.split('|').collect();matches!(fields.as_slice(),[id,current,new,pinned] if !id.is_empty()&&!current.is_empty()&&!new.is_empty()&&pinned.eq_ignore_ascii_case("true"))},
                    Output::AptInstalled=>{let fields:Vec<_>=line.split('\t').collect();matches!(fields.as_slice(),[_,_,state] if matches!(state.as_bytes(),[b'u'|b'i'|b'h'|b'r'|b'p', b'n'|b'c', b' ']))},
                    Output::ArrowUpdates=>line.starts_with("The following installed ports")||line.trim()=="No installed ports are outdated.",
                    _=>false,
                };
                if output.lines().filter(|line|!non_data(line)).count()>rows.len(){truncated=true;}
            }
            if matches!(plan.output,Output::FlatpakSearch){if let Some(arch)=&flatpak_arch{for row in &mut rows{flatpak_search_arch(row,arch);}}}
            // Cache-only RPM queries cannot prove there are no updates when repositories have no cached metadata.
            if manager=="dnf"&&matches!(&request,ManagerQuery::Updates)&&rows.is_empty(){truncated=true;}
            packages.extend(rows);
            if packages.len()>MAX_ROWS {packages.truncate(MAX_ROWS);truncated=true;break;}
        }
    }
    Ok(QueryResult {manager:manager.into(),version,packages,truncated})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn winget_no_match_is_distinct_from_unparseable_output(){
        let plan=Plan{executable:"winget.exe",args:vec![],output:Output::Winget,source:Some("winget"),scope:Some("user")};
        assert_eq!(parse_winget("\0winget-no-applications",&plan).unwrap(),(vec![],false));
        assert!(parse_winget("localized output",&plan).is_err());
    }
    fn winget_table(russian:bool,id:&str,version:&str,source:&str)->String{
        let headings=if russian{["Имя","ИД","Версия","Источник"]}else{["Name","Id","Version","Source"]};
        format!("{:<24}{:<24}{:<16}{}\n{}\n{:<24}{:<24}{:<16}{}\n",headings[0],headings[1],headings[2],headings[3],"-".repeat(75),if russian{"Текстовый редактор"}else{"Text editor"},id,version,source)
    }
    #[test] fn winget_global_slot_never_confuses_absence_and_scope(){
        let table=winget_table(false,"Vendor.App","1.2","winget");
        assert!(winget_slot_evidence(&table,"winget","Vendor.App",Some("1.2")).is_ok());
        assert!(winget_slot_evidence(&table,"winget","Vendor.App",None).is_err());
        assert!(winget_slot_evidence(&table,"winget","Vendor.App",Some("2.0")).is_err());
        assert!(winget_slot_evidence("\0winget-no-applications","winget","Vendor.App",None).is_ok());
        assert!(winget_slot_evidence("unrecognized output","winget","Vendor.App",None).is_err());
        let no_source=format!("{:<24}{:<24}{:<16}\n{}\n{:<24}{:<24}{:<16}\n","Name","Id","Version","-".repeat(64),"Example","Vendor.App","1.2");
        assert!(winget_slot_evidence(&no_source,"winget","Vendor.App",Some("1.2")).is_err());
        assert!(winget_slot_evidence(&winget_table(false,"Vendor.App","1.2","msstore"),"winget","Vendor.App",Some("1.2")).is_err());
    }
    #[test] fn aur_search_preserves_only_literal_catalog_rows_and_reports_partial(){
        let (rows,partial)=aur_search_rows("aur/example-git 1.0.r2-1 (+1 0.00)\n    Description").unwrap();
        assert_eq!(rows.len(),1);assert!(!partial);assert_eq!(rows[0].source.as_deref(),Some("aur"));
        for malformed in ["core/example 1","aur/example","aur/../x 1","unexpected diagnostic"]{
            let (rows,partial)=aur_search_rows(malformed).unwrap();assert!(partial);assert!(rows.is_empty());
        }
        let (rows,partial)=aur_search_rows("aur/example 1\nunknown diagnostic").unwrap();
        assert_eq!(rows.len(),1);assert!(partial);
    }
    #[test] fn macports_inventory_projects_active_version_without_losing_inactive_slots(){
        let plan=Plan{executable:"port",args:vec![],output:Output::Macports,source:Some("macports"),scope:Some("prefix")};
        let rows=macports_inventory("The following ports are currently installed:\n  curl @1.0_0\n  curl @2.0_0+ssl (active)\n  git @1.0_0\n  wget @1.0_0 (active)\n  wget @2.0_0 (active)",&plan).unwrap();
        assert_eq!(rows.len(),3);
        assert_eq!(rows[0].version.as_deref(),Some("2.0_0+ssl"));
        assert_eq!(rows[1].id,"git");assert!(rows[1].version.is_none());
        assert_eq!(rows[2].id,"wget");assert!(rows[2].version.is_none());
        assert!(macports_inventory("curl garbage",&plan).is_err());
    }
    #[test] fn winget_localized_inventory_and_unknown_versions(){
        let plan=Plan{executable:"winget.exe",args:vec![],output:Output::Winget,source:Some("winget"),scope:Some("user")};
        for russian in [false,true]{
            let (rows,partial)=parse_winget(&winget_table(russian,"Vendor.Editor","1.2","winget"),&plan).unwrap();
            assert!(!partial);assert_eq!(rows[0].id,"Vendor.Editor");assert_eq!(rows[0].version.as_deref(),Some("1.2"));
        }
        let (rows,partial)=parse_winget(&winget_table(true,"Vendor.Editor","Неизвестно","winget"),&plan).unwrap();
        assert!(partial);assert_eq!(rows.len(),1);assert!(rows[0].version.is_none());
        for (id,source) in [("Vendor.Edi…","winget"),("Vendor.Editor","msstore")]{
            let (rows,partial)=parse_winget(&winget_table(true,id,"1.2",source),&plan).unwrap();
            assert!(partial);assert!(rows.is_empty());
        }
        let input=format!("{:<24}{:<24}{:<16}{:<16}{}\n{}\n{:<24}{:<24}{:<16}{:<16}{}\nДоступны обновления: 1.", "Имя","ИД","Версия","Доступно","Источник","-".repeat(90),"Редактор","Vendor.Editor","1.2","2.0","winget");
        let (rows,partial)=parse_winget(&input,&Plan{output:Output::WingetUpdates,..plan}).unwrap();
        assert!(!partial);assert_eq!(rows[0].version.as_deref(),Some("2.0"));
    }
    #[test] fn successful_diagnostics_and_winget_footer_do_not_prove_absence(){
        use super::super::process::{diagnostic_uncertain,QueryOutput};
        let result=query_with_diagnostics("winget",Path::new("winget.exe"),ManagerQuery::Installed,|_,_,_|Ok(QueryOutput{
            stdout:winget_table(false,"Vendor.App","1.2","winget"),
            uncertain:diagnostic_uncertain(Path::new("winget.exe"),"Source failed to update")
        })).unwrap();
        assert!(result.truncated);assert_eq!(result.packages.len(),2);
        let apt=query_with_diagnostics("apt",Path::new("apt-get"),ManagerQuery::Updates,|_,_,_|Ok(QueryOutput{
            stdout:"Listing...".into(),uncertain:diagnostic_uncertain(Path::new("apt"),"\nWARNING: apt does not have a stable CLI interface. Use with caution in scripts.\n")
        })).unwrap();
        assert!(!apt.truncated);assert!(apt.packages.is_empty());
        assert!(diagnostic_uncertain(Path::new("apt"),"WARNING: apt does not have a stable CLI interface. Use with caution in scripts.\nW: Failed to fetch repository"));
        let plan=Plan{executable:"winget.exe",args:vec![],output:Output::WingetUpdates,source:Some("winget"),scope:Some("user")};
        let heading=format!("{:<24}{:<24}{:<16}{:<16}{}\n{}\n","Name","Id","Version","Available","Source","-".repeat(90));
        let row=format!("{:<24}{:<24}{:<16}{:<16}{}\n","Example","Vendor.App","1","2","winget");
        for (footer,partial) in [("1 upgrade available.",false),("2 upgrades available.",true),("0 upgrades available.",true),("1 upgrade available.\n1 upgrade available.",true)]{
            let (rows,incomplete)=parse_winget(&format!("{heading}{row}{footer}"),&plan).unwrap();
            assert_eq!(rows.len(),1);assert_eq!(incomplete,partial);
        }
        let (rows,partial)=parse_winget(&format!("{heading}0 upgrades available."),&plan).unwrap();
        assert!(rows.is_empty()&&!partial);
        let (rows,partial)=parse_winget(&format!("Repository unavailable\n{heading}{row}1 upgrade available."),&plan).unwrap();
        assert_eq!(rows.len(),1);assert!(partial);
    }
    #[test] fn runner_preserves_scopes_and_propagates_second_query_error(){
        let mut calls=0;
        let result=query_with_runner("winget",Path::new("winget.exe"),ManagerQuery::Installed,|name,args,_|{
            assert_eq!(name,"winget.exe");calls+=1;
            let scope=args.windows(2).find(|v|v[0]=="--scope").unwrap()[1].as_str();
            assert_eq!(scope,if calls==1{"user"}else{"machine"});
            Ok(winget_table(calls==1,"Vendor.Editor","1.2","winget"))
        }).unwrap();
        assert_eq!(calls,2);assert!(!result.truncated);
        assert_eq!(result.packages.iter().map(|p|p.scope.as_deref().unwrap()).collect::<Vec<_>>(),["user","machine"]);
        let mut calls=0;
        let err=query_with_runner("winget",Path::new("winget.exe"),ManagerQuery::Installed,|_,_,_|{
            calls+=1;if calls==1{Ok(winget_table(false,"Vendor.Editor","1.2","winget"))}else{Err("Package query cancelled.".into())}
        }).unwrap_err();
        assert_eq!(calls,2);assert_eq!(err,"Package query cancelled.");
    }
    #[test] fn aur_foreign_inventory_and_helper_updates_never_infer_provenance(){
        let result=query_with_runner("aur",Path::new("yay"),ManagerQuery::Installed,|name,args,_|{
            assert_eq!(name,"pacman");assert_eq!(args,["-Qm"]);Ok("example-git 1.0\nlocally-built 2.0".into())
        }).unwrap();
        assert!(!result.truncated);assert_eq!(result.packages.len(),2);assert!(result.packages.iter().all(|row|row.source.as_deref()==Some("foreign")));
        let result=query_with_runner("aur",Path::new("paru"),ManagerQuery::Updates,|name,args,_|{
            if name=="pacman"{assert_eq!(args,["-Qm"]);Ok("example-git 1.0\nlocally-built 2.0".into())}
            else{assert_eq!(name,"paru");assert_eq!(args,["-Qua","--color","never"]);Ok("example-git 1.0 -> 1.1\nnot-installed 1.0 -> 2.0".into())}
        }).unwrap();
        assert!(result.truncated);assert_eq!(result.packages.len(),1);assert_eq!(result.packages[0].id,"example-git");assert_eq!(result.packages[0].source.as_deref(),Some("foreign"));
        let mut calls=0;
        let result=query_with_runner("aur",Path::new("yay"),ManagerQuery::Updates,|name,_,_|{calls+=1;assert_eq!(name,"pacman");Ok("".into())}).unwrap();
        assert_eq!(calls,1);assert!(result.packages.is_empty()&&!result.truncated);
    }
    #[test] fn runner_chocolatey_incomplete_updates_do_not_imply_absence(){
        for (output,partial) in [("git|1|2|false\nheld|1|2|true",false),("git|1|2|false\nbroken row",true)]{
            let result=query_with_runner("chocolatey",Path::new("choco.exe"),ManagerQuery::Updates,|_,_,_|Ok(output.into())).unwrap();
            assert_eq!(result.truncated,partial);assert_eq!(result.packages.len(),1);assert_eq!(result.packages[0].id,"git");
        }
    }
    #[test] fn scoop_export_distinguishes_global_and_local(){
        let (rows,partial)=parse_scoop(r#"{"apps":[{"Name":"git","Version":"2","Source":"main","Info":""},{"Name":"git","Version":"3","Source":"main","Info":"Global install"},{"Name":"unsafe","Source":"https://example.com/manifest.json"}]}"#).unwrap();assert!(partial);
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0].scope.as_deref(),Some("user"));
        assert_eq!(rows[1].scope.as_deref(),Some("machine"));
    }
    #[test] fn scoop_updates_require_unique_scope_and_skip_held(){
        let (baseline,partial)=parse_scoop(r#"{"apps":[{"Name":"git","Version":"2","Source":"main"},{"Name":"git","Version":"2","Source":"main","Info":"Global install"},{"Name":"curl","Version":"1","Source":"main"}]}"#).unwrap();assert!(!partial);
        let (rows,partial)=scoop_structured(r#"[{"Name":"git","Installed Version":"2","Latest Version":"3"},{"Name":"curl","Installed Version":"1","Latest Version":"2"}]"#,Some(&baseline)).unwrap();
        assert!(partial);assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"curl");
    }
    #[test] fn malformed_scoop_observations_do_not_imply_absence_or_scope(){
        let (rows,partial)=parse_scoop(r#"{"apps":[{"Name":"git","Version":"2","Source":"main","Info":true},{"Name":"curl","Version":"1","Source":"main","Info":""}]}"#).unwrap();
        assert!(partial);assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"curl");
        for raw in [
            r#"[{"Name":"curl","Installed Version":"1","Latest Version":42}]"#,
            r#"[{"Name":"curl","Installed Version":"1"}]"#,
            r#"[{"Name":"curl","Installed Version":"1","Latest Version":"2","Info":false}]"#,
        ]{
            let (updates,partial)=scoop_structured(raw,Some(&rows)).unwrap();
            assert!(partial);assert!(updates.is_empty());
        }
    }
    #[test] fn brew_updates_never_invent_revision_or_ignore_malformed_pin(){
        let base=serde_json::json!({"name":"git","tap":"homebrew/core","outdated":true,"pinned":false,"versions":{"stable":"2"},"revision":3});
        let run=|row:serde_json::Value|parse_brew(&serde_json::json!({"formulae":[row],"casks":[]}).to_string(),true).unwrap();
        let (rows,partial)=run(base.clone());assert!(!partial);assert_eq!(rows[0].version.as_deref(),Some("2_3"));
        for (key,value) in [("revision",serde_json::json!(null)),("revision",serde_json::json!("3")),("pinned",serde_json::json!("true"))]{
            let mut row=base.clone();row[key]=value;
            let (rows,partial)=run(row);assert!(partial);assert!(rows.is_empty());
        }
        let mut row=base;row["pinned"]=true.into();
        let (rows,partial)=run(row);assert!(!partial);assert!(rows.is_empty());
    }
    #[test] fn brew_complete_inventory_and_rpm_zero_epoch(){
        let (rows,partial)=parse_brew(r#"{"formulae":[],"casks":[]}"#,false).unwrap();assert!(rows.is_empty()&&!partial);
        let (_,partial)=parse_brew(r#"{"formulae":[{"name":"curl","installed":[]}],"casks":[]}"#,false).unwrap();assert!(partial);
        let plan=Plan{executable:"dnf",args:vec![],output:Output::RpmInventory,source:Some("rpm"),scope:Some("system")};
        let rows=parse("curl.x86_64\t8.1-1\ncurl.i686\t2:8.1-1",&plan);assert_eq!(rows[0].version.as_deref(),Some("0:8.1-1"));assert_eq!(rows[1].version.as_deref(),Some("2:8.1-1"));
    }
    #[test] fn flatpak_search_preserves_candidate_reference(){
        let plan=Plan{executable:"flatpak",args:vec![],output:Output::FlatpakSearch,source:None,scope:Some("user")};
        let mut rows=parse("org.example.App\t1.2\tstable\tflathub",&plan);flatpak_search_arch(&mut rows[0],"x86_64");assert_eq!(rows[0].variant.as_deref(),Some("x86_64/stable"));
        let mut rows=parse("org.example.App\t1.2\tstable\tbad:remote",&plan);flatpak_search_arch(&mut rows[0],"x86_64");assert!(rows[0].variant.is_none());
    }
    #[test] fn snap_inventory_preserves_tracking_channel(){
        let plan=Plan{executable:"snap",args:vec![],output:Output::Snap,source:Some("snap"),scope:Some("system")};
        let rows=parse("Name Version Rev Tracking Publisher Notes\nfirefox 120.0 123 latest/stable mozilla -",&plan);
        assert_eq!(rows.len(),1);assert_eq!(rows[0].channel.as_deref(),Some("latest/stable"));assert_eq!(rows[0].revision.as_deref(),Some("123"));
        assert!(parse("All snaps up to date.",&Plan{output:Output::SnapUpdates,..plan}).is_empty());
    }
    #[test] fn resolves_apt_and_brew_without_guessing_identity(){
        let result=query_with_runner("apt",Path::new("apt-get"),ManagerQuery::Resolve{id:"curl".into(),source:"apt".into()},|name,args,_|{
            assert_eq!(name,"apt-cache");assert_eq!(args,["--no-all-versions","show","curl"]);
            Ok("Package: curl\nArchitecture: amd64\nVersion: 8.1\n\nPackage: curl\nArchitecture: arm64\nVersion: 8.1\n".into())
        }).unwrap();
        assert_eq!(result.packages.iter().map(|p|p.id.as_str()).collect::<Vec<_>>(),["curl:amd64","curl:arm64"]);
        assert!(parse_apt_resolve("Package: other\nArchitecture: amd64\nVersion: 1","curl").is_err());
        assert!(parse_apt_resolve("Package: curl\nVersion: 1","curl").is_err());
        let result=query_with_runner("homebrew",Path::new("brew"),ManagerQuery::Resolve{id:"git".into(),source:"formula".into()},|name,args,_|{
            assert_eq!(name,"brew");assert_eq!(args,["info","--json=v2","--formula","git"]);
            Ok(r#"{"formulae":[{"name":"git","tap":"homebrew/core","versions":{"stable":"2.50"}}],"casks":[]}"#.into())
        }).unwrap();
        assert_eq!(result.packages[0].id,"homebrew/core/git");
        let cask=parse_brew_resolve(r#"{"formulae":[],"casks":[{"token":"firefox","tap":"homebrew/cask","version":"130"}]}"#,"firefox","cask").unwrap();
        assert_eq!(cask[0].id,"homebrew/cask/firefox");assert_eq!(cask[0].source.as_deref(),Some("cask"));
        assert!(parse_brew_resolve(r#"{"formulae":[{"name":"git","tap":"other/tools"}]}"#,"homebrew/core/git","formula").is_err());
        assert!(parse_brew_resolve(r#"{"formulae":[{"name":"other","tap":"homebrew/core"}]}"#,"git","formula").is_err());
        for id in ["--help","../git","https://example.com/a","git;ls"]{assert!(!valid_resolve_id("homebrew",id));assert!(!valid_resolve_id("apt",id));}
        assert!(adapters::plans("winget",Path::new("winget.exe"),&ManagerQuery::Resolve{id:"git".into(),source:"winget".into()},None).is_err());
    }
    #[test] fn rejects_search_flags_and_shell_syntax() {
        for input in ["--help","-x","foo;bar","$(id)","x\n"," x","x|y","x\\y"] { assert!(!valid_search(input),"{input}"); }
        assert!(valid_search("visual-studio code"));
    }
    #[test] fn parses_installed_scope_and_rejects_malformed_rows() {
        let plan=Plan{executable:"flatpak",args:vec![],output:Output::Flatpak,source:None,scope:Some("user")};
        let rows=parse("app/org.example.App/x86_64/stable\t1.2\tflathub\napp/org.example.App/x86_64/beta\t2\tflathub\nbad id\t1\tflathub",&plan);
        assert_eq!(rows.len(),2);assert_eq!(rows[0].scope.as_deref(),Some("user"));assert_eq!(rows[0].variant.as_deref(),Some("x86_64/stable"));assert_eq!(rows[1].variant.as_deref(),Some("x86_64/beta"));
    }
    #[test] fn apt_inventory_preserves_held_packages_and_reports_uncertain_dpkg_states() {
        let run=|output:&str|query_with_runner("apt",Path::new("apt-get"),ManagerQuery::Installed,|_,_,_|Ok(output.to_owned())).unwrap();
        let complete=run("curl:amd64\t8.1\tii \nheld:amd64\t2\thi \nremoved:amd64\t1\trc \n");
        assert!(!complete.truncated);
        assert_eq!(complete.packages.iter().map(|row|row.id.as_str()).collect::<Vec<_>>(),["curl:amd64","held:amd64"]);
        for state in ["iiR","iU ","ri ","xx ","ii"]{
            let result=run(&format!("curl:amd64\t8.1\t{state}\n"));
            assert!(result.truncated,"{state}");
            assert!(result.packages.is_empty());
        }
    }
    #[test] fn malformed_native_search_and_word_inventory_are_partial(){
        let apt=query_with_runner("apt",Path::new("apt-get"),ManagerQuery::Search{query:"curl".into()},|_,_,_|Ok("curl - transfer tool\nunexpected diagnostic".into())).unwrap();
        assert!(apt.truncated);assert_eq!(apt.packages.len(),1);
        let pacman=query_with_runner("pacman",Path::new("pacman"),ManagerQuery::Search{query:"curl".into()},|_,_,_|Ok("core/curl 8.1\n    description\nunexpected diagnostic".into())).unwrap();
        assert!(pacman.truncated);assert_eq!(pacman.packages.len(),1);
        let installed=query_with_runner("pacman",Path::new("pacman"),ManagerQuery::Installed,|_,_,_|Ok("curl 8.1\nnot a package".into())).unwrap();
        assert!(installed.truncated);assert_eq!(installed.packages.len(),1);
        assert!(query_with_runner("aur",Path::new("yay"),ManagerQuery::Updates,|_,_,_|Ok("not a package".into())).is_err());
        assert!(query_with_runner("winget",Path::new("winget.exe"),ManagerQuery::Version,|_,_,_|Ok("é".repeat(129))).is_err());
    }
    #[test] fn apt_ignores_non_installed_and_pacman_preserves_repo() {
        let plan=Plan{executable:"dpkg-query",args:vec![],output:Output::AptInstalled,source:None,scope:Some("system")};
        let rows=parse("curl:amd64\t8.1\tii \nold\t1\trc \nmalformed",&plan);
        assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"curl:amd64");
        let plan=Plan{output:Output::PacmanSearch,..plan};
        let rows=parse("extra/firefox 120 [installed]\n    description\ncore/curl 8.1",&plan);
        assert_eq!(rows.len(),2);assert_eq!(rows[0].source.as_deref(),Some("extra"));
    }
}

#[cfg(test)]
#[test]
fn expired_or_cancelled_batch_query_never_discovers_or_launches_a_manager(){
    let now=Instant::now();
    assert!(query_until("not-a-manager",ManagerQuery::Installed,None,now).err().unwrap().contains("deadline"));
    let flag=AtomicBool::new(true);
    assert!(query_until("not-a-manager",ManagerQuery::Installed,Some(&flag),now+std::time::Duration::from_secs(10)).err().unwrap().contains("cancelled"));
}

#[cfg(test)]
#[test]
fn rpm_origin_is_independent_and_repository_selection_filters_only_offers(){
    let plan=Plan{executable:"rpm",args:vec![],output:Output::RpmInventory,source:Some("rpm"),scope:Some("system")};
    let mut rows=parse("foo.x86_64\t0:1-1\nbar.x86_64\t0:1-1",&plan);
    let origin=rpm_repo_rows("foo.x86_64\t1-1\tupdates\nbar.x86_64\t2-1\tupdates",true).unwrap();
    merge_rpm_origin(&mut rows,&origin);
    assert_eq!(rows[0].repository.as_deref(),Some("updates"));assert!(rows[1].repository.is_none());
    let result=QueryResult{manager:"dnf".into(),version:None,packages:rows,truncated:false};
    assert!(rpm_repository_observation(&result,"foo.x86_64","other",false).is_err());
    assert!(rpm_repository_observation(&result,"bar.x86_64","updates",false).is_err());
    assert!(rpm_repository_observation(&result,"foo.x86_64","updates",false).is_ok());
    let updates=QueryResult{manager:"dnf".into(),version:None,packages:rpm_repo_rows("foo.x86_64\t2-1\tupdates\nfoo.x86_64\t3-1\tother",false).unwrap(),truncated:false};
    let exact=rpm_repository_observation(&updates,"foo.x86_64","updates",true).unwrap();
    assert_eq!(exact.packages.len(),1);assert_eq!(exact.packages[0].version.as_deref(),Some("0:2-1"));
    assert!(rpm_repository_observation(&updates,"foo.x86_64","unknown",true).unwrap().truncated);
    assert!(rpm_repo_rows("foo.x86_64\t1-1\t*",false).is_err());
    let mut invalid=result.packages[0].clone();invalid.scope=Some("user".into());
    let invalid=QueryResult{manager:"dnf".into(),version:None,packages:vec![invalid],truncated:false};
    assert!(rpm_repository_observation(&invalid,"foo.x86_64","updates",false).is_err());
    let mut duplicate=updates.packages[0].clone();duplicate.version=Some("0:4-1".into());
    let duplicated=QueryResult{manager:"dnf".into(),version:None,packages:vec![updates.packages[0].clone(),duplicate],truncated:false};
    assert!(rpm_repository_observation(&duplicated,"foo.x86_64","updates",true).is_err());
    assert!(!rpm_repository_valid("updates\n"));assert!(!rpm_repository_valid("updates*"));
    assert_eq!(rpm_major("dnf5 version 5.2.0"),Some(5));assert_eq!(rpm_major("4.21.1"),Some(4));
}
