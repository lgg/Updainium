//! Exact bounded package observations and direct removal without automatic dependency removal.
use std::{path::{Path,PathBuf},process::Command,time::{Duration,Instant}};
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Manager{Debian,Rpm}
#[derive(Debug,PartialEq,Eq)]
struct Installed{manager:Manager,id:String,version:String}
type Reply=(Option<i32>,String,String);
fn executable(names:&[&str])->Option<PathBuf>{names.iter().map(|name|PathBuf::from(*name)).find(|p|p.is_file())}
fn dpkg()->Option<PathBuf>{executable(&["/usr/bin/dpkg-query","/bin/dpkg-query"])}
fn rpm()->Option<PathBuf>{executable(&["/usr/bin/rpm","/bin/rpm"])}
fn query(exe:&Path,args:&[&str],deadline:Instant)->Result<Reply,String>{
    crate::package_managers::query::run_raw(exe,&args.iter().map(|v|v.to_string()).collect::<Vec<_>>(),deadline)
}
fn field(value:&str)->bool{!value.is_empty()&&value.len()<=256&&!value.chars().any(char::is_control)}
fn package_name(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b))
}
fn absent(reply:&Reply,expected:&str)->bool{
    reply.0==Some(1)&&((reply.1.trim()==expected&&reply.2.trim().is_empty())||(reply.2.trim()==expected&&reply.1.trim().is_empty()))
}
fn debian_observation(id:&str,reply:Reply)->Result<Option<Installed>,String>{
    if absent(&reply,&format!("dpkg-query: no packages found matching {id}")){return Ok(None);}
    if reply.0!=Some(0)||!reply.2.trim().is_empty(){return Err("Debian package query failed; installation state is unknown.".into());}
    let mut found=None;let mut seen=false;
    for line in reply.1.lines().filter(|v|!v.is_empty()){
        let parts=line.split('\t').collect::<Vec<_>>();
        let [binary,arch,status,version]=parts.as_slice()else{return Err("Invalid Debian package metadata.".into());};
        seen=true;
        let name=binary.split(':').next().ok_or("Missing Debian package name.")?;
        if !package_name(name)||!package_name(arch){return Err("Invalid Debian package identity.".into());}
        let full=format!("{name}:{arch}");
        if (*binary!=name&&*binary!=full.as_str())||id!=name&&id!=full.as_str(){return Err("Debian query returned a different package identity.".into());}
        match *status{
            "not-installed"|"config-files"=>continue,
            "installed"=>{},
            _=>return Err("Debian package is in a partial installation state.".into())
        }
        if !field(version)||found.is_some(){return Err("Ambiguous or invalid Debian installed version.".into());}
        found=Some(Installed{manager:Manager::Debian,id:full,version:(*version).into()});
    }
    if !seen{return Err("Debian returned no exact package metadata.".into());}
    Ok(found)
}
fn rpm_observation(id:&str,reply:Reply)->Result<Option<Installed>,String>{
    if absent(&reply,&format!("package {id} is not installed")){return Ok(None);}
    if reply.0!=Some(0)||!reply.2.trim().is_empty(){return Err("RPM package query failed; installation state is unknown.".into());}
    let mut found=None;
    for line in reply.1.lines().filter(|v|!v.is_empty()){
        let parts=line.split('\t').collect::<Vec<_>>();
        let [name,arch,version]=parts.as_slice()else{return Err("Invalid RPM package metadata.".into());};
        let full=format!("{name}.{arch}");
        if !package_name(name)||!package_name(arch)||id!=*name&&id!=full.as_str()||!field(version)||found.is_some(){return Err("Ambiguous or invalid RPM package identity.".into());}
        found=Some(Installed{manager:Manager::Rpm,id:full,version:(*version).into()});
    }
    if found.is_none(){return Err("RPM returned no exact package metadata.".into());}
    Ok(found)
}
fn observe(id:&str,debian_only:bool,deadline:Instant)->Result<Option<Installed>,String>{
    crate::validate_identifier(id)?;
    if !(package_name(id)||id.split_once(':').is_some_and(|(name,arch)|package_name(name)&&package_name(arch))){return Err("Unsupported native package identifier.".into());}
    let mut available=false;let mut found=None;
    if let Some(exe)=dpkg(){
        available=true;
        found=debian_observation(id,query(&exe,&["--show","--showformat=${binary:Package}\t${Architecture}\t${db:Status-Status}\t${Version}\n","--",id],deadline)?)?;
    }
    if !debian_only{if let Some(exe)=rpm(){
        available=true;
        let other=rpm_observation(id,query(&exe,&["-q","--qf","%{NAME}\t%{ARCH}\t%{VERSION}\n","--",id],deadline)?)?;
        if found.is_some()&&other.is_some(){return Err("Multiple native package databases match this identifier.".into());}
        if found.is_none(){found=other;}
    }}
    if !available{return Err("No supported native package database is available.".into());}
    Ok(found)
}
pub(crate) fn suggest_by_name(name:&str)->Result<Option<String>,String>{
    let id=name.to_ascii_lowercase();
    if !package_name(&id){return Ok(None);}
    Ok(observe(&id,false,Instant::now()+Duration::from_secs(30))?.map(|v|v.id))
}
pub(crate) fn canonical_installed_id(id:&str,deadline:Instant)->Result<String,String>{
    observe(id,false,deadline)?.map(|v|v.id).ok_or("Native package is not installed.".into())
}
pub(crate) fn rpm_migration_version(id:&str)->Result<Option<String>,String>{
    if !package_name(id){return Err("Invalid RPM migration identifier.".into());}
    // A direct record does not encode which package database supplied it.
    if dpkg().is_some(){return Err("RPM migration is unavailable on mixed package-database hosts.".into());}
    let exe=rpm().ok_or("RPM database reader is not installed.")?;
    let reply=query(&exe,&["-q","--qf","%{NAME}\t%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n","--",id],Instant::now()+Duration::from_secs(30))?;
    Ok(rpm_observation(id,reply)?.map(|v|v.version))
}
pub(crate) fn version(id:&str,debian_only:bool)->Result<Option<String>,String>{
    Ok(observe(id,debian_only,Instant::now()+Duration::from_secs(30))?.map(|v|v.version))
}
fn debian_owner(path:&str,reply:Reply)->Result<Option<String>,String>{
    if absent(&reply,&format!("dpkg-query: no path found matching pattern {path}")){return Ok(None);}
    if reply.0!=Some(0)||!reply.2.trim().is_empty(){return Err("Debian file ownership query failed.".into());}
    let mut found=None;
    for line in reply.1.lines(){
        let (owner,observed)=line.split_once(": ").ok_or("Invalid Debian file ownership record.")?;
        if observed!=path||owner.contains(',')||crate::validate_identifier(owner).is_err()||found.is_some(){return Err("File ownership is not exact or is ambiguous.".into());}
        found=Some(owner.to_owned());
    }
    if found.is_none(){return Err("Debian returned no exact file ownership.".into());}Ok(found)
}
fn rpm_owner(path:&str,reply:Reply)->Result<Option<String>,String>{
    if absent(&reply,&format!("file {path} is not owned by any package")){return Ok(None);}
    if reply.0!=Some(0)||!reply.2.trim().is_empty(){return Err("RPM file ownership query failed.".into());}
    let mut lines=reply.1.lines();
    let line=lines.next().ok_or("Missing RPM file ownership.")?;
    let (name,arch)=line.split_once('\t').ok_or("Invalid RPM file ownership.")?;
    if !package_name(name)||!package_name(arch)||lines.next().is_some(){return Err("RPM file ownership is ambiguous.".into());}
    Ok(Some(format!("{name}.{arch}")))
}
pub(crate) fn identify_path(path:&Path)->Result<String,String>{
    identify_path_until(path,Instant::now()+Duration::from_secs(30))
}
pub(crate) fn identify_path_until(path:&Path,deadline:Instant)->Result<String,String>{
    let canonical=std::fs::canonicalize(path).map_err(|e|e.to_string())?;
    if !canonical.is_file(){return Err("Select an exact package-owned executable.".into());}
    let path=canonical.to_str().ok_or("Invalid executable path.")?;
    if path.chars().any(|c|c.is_control()||"*?[]\\".contains(c)){return Err("Pattern-like paths are not eligible for native file ownership queries.".into());}
    let deb=if let Some(exe)=dpkg(){debian_owner(path,query(&exe,&["--search","--",path],deadline)?)?}else{None};
    let rpm=if let Some(exe)=rpm(){rpm_owner(path,query(&exe,&["-qf","--qf","%{NAME}\t%{ARCH}\n","--",path],deadline)?)?}else{None};
    let (id,manager)=match (deb,rpm){(Some(id),None)=>(id,Manager::Debian),(None,Some(id))=>(id,Manager::Rpm),_=>return Err("File is not owned by one exact supported native package.".into())};
    let installed=observe(&id,false,deadline)?.filter(|v|v.manager==manager).ok_or("File owner is not a confirmed installed package.")?;
    Ok(installed.id)
}
fn ensure_removable(installed:&Installed)->Result<(),String>{
    if installed.manager==Manager::Rpm{
        let (name,_)=installed.id.rsplit_once('.').ok_or("RPM identity requires architecture.")?;
        if crate::package_managers::rpm_removal_protected(name){return Err("Core RPM packages must be managed using the system package manager.".into());}
    }
    Ok(())
}
pub(crate) fn uninstall_plan(id:&str,expected_version:&str)->Result<(Command,bool,String),String>{
    let deadline=Instant::now()+Duration::from_secs(30);
    let installed=observe(id,false,deadline)?.ok_or("No exact installed native package found.")?;
    crate::tracked_authority::require_reviewed_version(&installed.version,expected_version)?;
    ensure_removable(&installed)?;
    let tool=match installed.manager{
        Manager::Debian=>executable(&["/usr/bin/dpkg","/bin/dpkg"]),
        Manager::Rpm=>rpm(),
    }.ok_or("Native package removal executable unavailable.")?;
    let elevate=executable(&["/usr/bin/pkexec","/bin/pkexec"]).ok_or("Native authorization is unavailable; use your package manager.")?;
    if observe(id,false,deadline)?.as_ref()!=Some(&installed){return Err("Installed package identity changed before removal.".into());}
    // Native dpkg/rpm removal refuses dependency violations; do not ask APT to remove unrelated packages.
    let tool=std::fs::canonicalize(tool).map_err(|e|e.to_string())?;
    let elevate=std::fs::canonicalize(elevate).map_err(|e|e.to_string())?;
    let fingerprint=crate::tracked_authority::review_fingerprint(&serde_json::json!([
        "linux",id,match installed.manager{Manager::Debian=>"dpkg",Manager::Rpm=>"rpm"},installed.id,installed.version,tool,elevate
    ]))?;
    let mut command=Command::new(elevate);command.arg(tool);
    match installed.manager{Manager::Debian=>{command.args(["--remove","--"]);},Manager::Rpm=>{command.args(["-e","--"]);}}
    command.arg(&installed.id);
    Ok((command,false,fingerprint))
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn direct_rpm_removal_respects_manager_protection(){
    for id in ["kernel-core.x86_64","glibc.x86_64","systemd-libs.aarch64","dnf5.noarch"]{
        assert!(ensure_removable(&Installed{manager:Manager::Rpm,id:id.into(),version:"1".into()}).is_err());
    }
    assert!(ensure_removable(&Installed{manager:Manager::Rpm,id:"example.app.x86_64".into(),version:"1".into()}).is_ok());
    assert!(ensure_removable(&Installed{manager:Manager::Rpm,id:"invalid".into(),version:"1".into()}).is_err());
 }
 #[test]fn exact_package_observation_distinguishes_absence_failure_and_ambiguity(){
    let row="app:amd64\tamd64\tinstalled\t1.2\n";
    assert_eq!(debian_observation("app",(Some(0),row.into(),"".into())).unwrap().unwrap().id,"app:amd64");
    assert!(debian_observation("app:arm64",(Some(0),row.into(),"".into())).is_err());
    assert!(debian_observation("app",(Some(0),format!("{row}app:arm64\tarm64\tinstalled\t1.2\n"),"".into())).is_err());
    assert!(debian_observation("app",(Some(1),"".into(),"dpkg-query: no packages found matching app\n".into())).unwrap().is_none());
    assert!(debian_observation("app",(Some(1),"".into(),"database unavailable".into())).is_err());
    assert!(debian_observation("app",(Some(0),"".into(),"".into())).is_err());
    assert!(debian_observation("app",(Some(0),row.into(),"database warning".into())).is_err());
    assert!(debian_observation("app",(Some(0),"app\tamd64\tconfig-files\t1.2\n".into(),"".into())).unwrap().is_none());
    assert!(rpm_observation("app",(Some(0),"app\tx86_64\t1.2\napp\taarch64\t1.2\n".into(),"".into())).is_err());
    assert_eq!(rpm_observation("app",(Some(0),"app\tx86_64\t1.2\n".into(),"".into())).unwrap().unwrap().id,"app.x86_64");
 }
 #[test]fn native_debian_probe_is_read_only_and_distinguishes_absence(){
    if dpkg().is_none()||!Path::new("/var/lib/dpkg/status").is_file(){return;}
    let actual=version("dpkg",true).expect("native dpkg query must work");
    assert!(actual.as_deref().is_some_and(|v|!v.is_empty()));
    let unknown=format!("updainium-test-missing-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    assert_eq!(version(&unknown,true).unwrap(),None);
 }
 #[test]fn file_owner_must_match_exact_path_and_architecture(){
    assert_eq!(debian_owner("/usr/bin/app",(Some(0),"app:amd64: /usr/bin/app\n".into(),"".into())).unwrap().as_deref(),Some("app:amd64"));
    assert!(debian_owner("/usr/bin/app",(Some(0),"app: /usr/bin/other\n".into(),"".into())).is_err());
    assert!(debian_owner("/usr/bin/app",(Some(0),"app, other: /usr/bin/app\n".into(),"".into())).is_err());
    assert_eq!(rpm_owner("/usr/bin/app",(Some(0),"app\tx86_64\n".into(),"".into())).unwrap().as_deref(),Some("app.x86_64"));
 }
}
