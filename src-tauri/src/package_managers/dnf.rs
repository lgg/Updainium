use super::*;
pub const ADAPTER:Adapter=Adapter{id:"dnf",name:"DNF / RPM",os:"linux",executables:&["dnf5","dnf"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(_exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(unambiguous_rows(installed_rows()?))}
fn unambiguous_rows(rows:Vec<InstalledPackage>)->Vec<InstalledPackage>{
    let mut counts=std::collections::HashMap::new();
    for row in &rows{*counts.entry(row.identity.id.clone()).or_insert(0usize)+=1;}
    rows.into_iter().filter(|row|counts.get(&row.identity.id)==Some(&1)).collect()
}

pub(super) fn safe_name(value:&str)->bool{atom(value)&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b))}
fn query_rows(exe:&Path,extra:&[&str],repository:Option<&str>,installed_origin:bool)->Result<Vec<InstalledPackage>,String>{
    let version=runner::run(exe,&args(&["--version"]),Duration::from_secs(15))?;
    let format=repo_format(&version)?;
    let format=if installed_origin{format.replace("%{repoid}","%{from_repo}")}else{format.to_owned()};
    let mut command=args(&["-C","-q"]);
    if let Some(repo)=repository{
        if !safe_name(repo){return Err("Invalid RPM repository.".into());}
        command.push(format!("--repo={repo}"));
    }
    command.extend(args(&["repoquery","--queryformat",&format]));
    command.extend(args(extra));
    let output=runner::run(exe,&command,Duration::from_secs(90))?;
    parse_query_rows(&output,installed_origin)
}
fn repoquery(exe:&Path,extra:&[&str])->Result<Vec<InstalledPackage>,String>{
    query_rows(exe,extra,None,false)
}
fn repo_format(version:&str)->Result<&'static str,String>{
    const FORMAT:&str="%{name}\t%{epoch}:%{version}-%{release}\t%{arch}\t%{repoid}";
    const FORMAT5:&str="%{name}\t%{epoch}:%{version}-%{release}\t%{arch}\t%{repoid}\\n";
    for line in version.lines().take(8){
        let line=line.trim();
        if line.starts_with("dnf5 version ")||line.starts_with("dnf5 version:")||line.starts_with("5."){return Ok(FORMAT5);}
        if line.starts_with("4.")||line.starts_with("dnf version: 4."){return Ok(FORMAT);}
    }
    Err("Unsupported DNF version.".into())
}
#[cfg(test)]
fn parse_repoquery(output:&str)->Result<Vec<InstalledPackage>,String>{parse_query_rows(output,false)}
fn parse_query_rows(output:&str,installed_origin:bool)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=4||!safe_name(fields[0])||!safe_name(fields[2]){return Err("Unexpected DNF query output.".into());}
        let source=if safe_name(fields[3]){format!("repo:{}",fields[3])}
            else if installed_origin&&matches!(fields[3],""|"@System"|"(none)"|"<unknown>"|"@commandline"){ "rpmdb".to_owned() }
            else{return Err("Unexpected DNF repository identity.".into());};
        let version=fields[1].replace("(none):","0:");
        let row=package("dnf",&source,"system",&format!("{}.{}",fields[0],fields[2]),&version).ok_or("Invalid DNF package row.")?;
        result.push(row);
        if result.len()>20_000{return Err("DNF query exceeds its result limit.".into());}
    }
    Ok(result)
}
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !safe_name(term){return Err("DNF search requires a literal package-name fragment.".into());}
    let pattern=format!("*{term}*");
    let rows=repoquery(exe,&["--available","--latest-limit","1",&pattern])?;
    Ok(rows.into_iter().filter(|r|r.identity.id.to_ascii_lowercase().contains(term)).collect())
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if !exact_identity(p){return Err("Invalid RPM package identity.".into());}
    let installed=observed(exe,p)?.ok_or("RPM installation is unknown.")?;
    let mut candidates=query_rows(exe,&["--upgrades","--latest-limit","1",&p.id],repo_id(p),false)?.into_iter().filter(|r|r.identity.id==p.id&&repo_id(p).is_none_or(|repo|r.identity.source==format!("repo:{repo}")));
    let candidate=candidates.next().map(|r|r.version);
    if candidates.any(|r|Some(r.version)!=candidate){return Err("DNF returned conflicting upgrade candidates.".into());}
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}

fn repo_id(p:&PackageIdentity)->Option<&str>{p.source.strip_prefix("repo:").filter(|repo|safe_name(repo))}
fn exact_identity(p:&PackageIdentity)->bool{
    valid_identity(p)&&p.manager=="dnf"&&(p.source=="rpmdb"||repo_id(p).is_some())&&p.scope=="system"&&p.id.rsplit_once('.').is_some_and(|(name,arch)|safe_name(name)&&safe_name(arch))
}
fn exact_local(p:&PackageIdentity)->bool{exact_identity(p)&&p.source=="rpmdb"}
fn strict_rows(text:&str)->Result<Vec<InstalledPackage>,String>{
    let mut rows=Vec::new();
    for line in text.lines(){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=3||!safe_name(fields[0])||!safe_name(fields[2]){
            return Err("Unexpected installed RPM metadata.".into());
        }
        let row=package("dnf","rpmdb","system",&format!("{}.{}",fields[0],fields[2]),fields[1]).ok_or("Invalid installed RPM metadata.")?;
        rows.push(row);
        if rows.len()>20_000{return Err("RPM inventory exceeds the limit.".into());}
    }
    Ok(rows)
}
fn installed_rows()->Result<Vec<InstalledPackage>,String>{
    let rpm=runner::find(&["rpm"]).ok_or("RPM database reader is not available.")?;
    strict_rows(&query(&rpm,&["-qa","--qf","%{NAME}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\t%{ARCH}\n"])?)
}
fn exact_observation(rows:Vec<InstalledPackage>,p:&PackageIdentity)->Result<Option<String>,String>{
    let mut matches=rows.into_iter().filter(|row|row.identity==*p);
    let version=matches.next().map(|row|row.version);
    if matches.next().is_some(){return Err("Multiple installed RPM versions are ambiguous.".into());}
    Ok(version)
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !exact_identity(p){return Err("Only exact RPM identities can be observed.".into());}
    let local=PackageIdentity{source:"rpmdb".into(),..p.clone()};
    let version=exact_observation(installed_rows()?,&local)?;
    let Some(version)=version else{return Ok(None);};
    if repo_id(p).is_some(){
        verify_origin(query_rows(exe,&["--installed",&p.id],None,true)?,p,&version)?;
    }
    Ok(Some(version))
}
fn verify_origin(rows:Vec<InstalledPackage>,p:&PackageIdentity,version:&str)->Result<(),String>{
    let mut found=rows.into_iter().filter(|row|row.identity.id==p.id);
    let row=found.next().ok_or("DNF installed repository ownership is unavailable.")?;
    if found.next().is_some()||row.identity!=*p||row.version!=version{
        return Err("The installed RPM belongs to another or unknown repository. Source switching is blocked.".into());
    }
    Ok(())
}
pub(super) fn install_candidate(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    let repo=repo_id(p).filter(|_|exact_identity(p)).ok_or("Select an exact RPM repository for installation.")?;
    let rows=query_rows(exe,&["--available","--latest-limit","1",&p.id],Some(repo),false)?;
    let mut matching=rows.into_iter().filter(|row|row.identity==*p);
    let row=matching.next().ok_or("Exact RPM candidate not found in the selected repository.")?;
    if matching.next().is_some(){return Err("Ambiguous RPM candidate.".into());}
    version_target(p,&row.version)?;
    Ok(row.version)
}
pub(super) fn migration_version(p:&PackageIdentity,identifier:&str)->Result<Option<String>,String>{
    if !exact_local(p)||p.id.rsplit_once('.').map(|(name,_)|name)!=Some(identifier){return Ok(None);}
    // Direct Linux detection tries dpkg first. On mixed-manager hosts the direct
    // record cannot establish RPM ownership reliably, so keep the records separate.
    if runner::find(&["dpkg-query"]).is_some(){return Ok(None);}
    let rows=installed_rows()?;
    let mut matches=rows.into_iter().filter(|r|r.identity.id.rsplit_once('.').map(|(name,_)|name)==Some(identifier));
    let first=matches.next();
    if matches.next().is_some(){return Ok(None);}
    Ok(first.filter(|row|row.identity==*p).map(|row|row.version))
}
#[cfg(test)]mod exact_tests{
    use super::*;
    #[test]fn multi_version_kernel_does_not_hide_other_packages(){
        let rows=strict_rows("kernel\t0:1-1\tx86_64\nkernel\t0:2-1\tx86_64\nexample\t0:1-1\tx86_64\nexample\t0:1-1\ti686\n").unwrap();
        let unique=unambiguous_rows(rows);
        assert_eq!(unique.len(),2);
        assert_eq!(unique[0].identity.id,"example.x86_64");
        assert_eq!(unique[1].identity.id,"example.i686");
    }
    #[test]fn exact_observation_requires_unambiguous_complete_inventory(){
        let p=PackageIdentity{manager:"dnf".into(),source:"rpmdb".into(),scope:"system".into(),id:"example.x86_64".into()};
        let rows=strict_rows("example\t0:1.0-1\tx86_64\n").unwrap();
        assert_eq!(exact_observation(rows,&p).unwrap(),Some("0:1.0-1".into()));
        assert!(strict_rows("bad\trow\n").is_err());
        assert!(exact_observation(strict_rows("example\t0:1-1\tx86_64\nexample\t0:2-1\tx86_64\n").unwrap(),&p).is_err());
        assert_eq!(exact_observation(vec![],&p).unwrap(),None);
    }
}

fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !exact_identity(p)||!matches!(action,"install"|"update"|"uninstall")||action=="install"&&repo_id(p).is_none(){return Err("RPM operations require exact identity; new installations require a selected repository.".into());}
    let name=p.id.rsplit_once('.').unwrap().0;
    if name=="kernel"||name.starts_with("kernel-")||matches!(name,"dnf"|"dnf5"|"rpm"|"glibc"|"systemd"){
        return Err("Update core system packages through the native system update workflow.".into());
    }
    if action=="uninstall"{return Ok(args(&["-e",&p.id]));}
    Ok(args(&["--assumeyes","--setopt=allow_vendor_change=False","--setopt=obsoletes=False",if action=="install"{"install"}else{"upgrade"},&p.id]))
}
pub(super) fn version_target(p:&PackageIdentity,version:&str)->Result<String,String>{
    if !exact_identity(p){return Err("Invalid RPM operation identity.".into());}
    let (name,arch)=p.id.rsplit_once('.').unwrap();
    let (epoch,vr)=version.split_once(':').ok_or("RPM candidate epoch is missing.")?;
    let (v,release)=vr.rsplit_once('-').ok_or("RPM candidate release is missing.")?;
    if epoch.is_empty()||!epoch.bytes().all(|b|b.is_ascii_digit())||epoch.parse::<u32>().is_err()||
        [v,release].iter().any(|s|s.is_empty()||!s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+~^".contains(&b))){
        return Err("Invalid exact RPM version.".into());
    }
    Ok(format!("{name}-{epoch}:{v}-{release}.{arch}"))
}
fn unique_repository(rows:Vec<InstalledPackage>,p:&PackageIdentity,version:&str)->Result<String,String>{
    let mut repos=std::collections::BTreeSet::new();
    for row in rows.into_iter().filter(|row|row.identity.id==p.id){
        if row.version!=version{return Err("DNF upgrade candidate changed.".into());}
        let repo=row.identity.source.strip_prefix("repo:").filter(|r|safe_name(r)).ok_or("Unknown DNF candidate repository.")?;
        repos.insert(repo.to_owned());
    }
    if repos.len()!=1{return Err("DNF candidate repository is absent or ambiguous.".into());}
    Ok(repos.into_iter().next().unwrap())
}
pub(super) fn upgrade_repository(exe:&Path,p:&PackageIdentity,version:&str)->Result<String,String>{
    let repo=unique_repository(query_rows(exe,&["--upgrades","--latest-limit","1",&p.id],repo_id(p),false)?,p,version)?;
    if repo_id(p).is_some_and(|id|id!=repo){return Err("The selected RPM repository changed.".into());}
    Ok(repo)
}
pub(super) fn mutation_repository(exe:&Path,p:&PackageIdentity,action:&str,version:&str)->Result<String,String>{
    if action=="install"{
        let repo=repo_id(p).ok_or("Select an RPM repository.")?;
        if install_candidate(exe,p)?!=version{return Err("RPM install candidate changed.".into());}
        return Ok(repo.to_owned());
    }
    upgrade_repository(exe,p,version)
}
#[cfg(test)]mod mutation_tests{
    use super::*;
    #[test]fn exact_nevra_and_repository(){
        let p=package("dnf","rpmdb","system","example.x86_64","0:1-1").unwrap().identity;
        assert_eq!(version_target(&p,"2:1.0~rc-4.fc43").unwrap(),"example-2:1.0~rc-4.fc43.x86_64");
        assert!(version_target(&p,"2:--bad").is_err());
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["-e","example.x86_64"]));
        assert!(mutation_args(&PackageIdentity{id:"kernel.x86_64".into(),..p.clone()},"uninstall").is_err());
        assert_eq!(repo_format("4.21.1\n").unwrap().ends_with("\\n"),false);
        assert!(repo_format("dnf5 version 5.2.1\n").unwrap().ends_with("\\n"));
        assert!(repo_format("unknown").is_err());
        let rows=parse_repoquery("example\t2:1-2\tx86_64\tupdates\nother\t0:3-1\tnoarch\tfedora\n").unwrap();
        assert_eq!(unique_repository(rows,&p,"2:1-2").unwrap(),"updates");
        let rows=parse_repoquery("example\t2:1-2\tx86_64\tupdates\nexample\t2:1-2\tx86_64\tthirdparty\n").unwrap();
        assert!(unique_repository(rows,&p,"2:1-2").is_err());
    }
}

#[cfg(test)]mod origin_tests{
    use super::*;
    #[test]fn catalog_and_local_origin_are_not_interchangeable(){
        let p=package("dnf","repo:updates","system","example.x86_64","1").unwrap().identity;
        let local=PackageIdentity{source:"rpmdb".into(),..p.clone()};
        assert!(mutation_args(&local,"install").is_err());
        assert!(mutation_args(&p,"install").is_ok());
        let installed=parse_query_rows("example\t0:1-1\tx86_64\tupdates\n",true).unwrap();
        assert!(verify_origin(installed,&p,"0:1-1").is_ok());
        let unknown=parse_query_rows("example\t0:1-1\tx86_64\t\n",true).unwrap();
        assert!(verify_origin(unknown,&p,"0:1-1").is_err());
        let other=parse_query_rows("example\t0:1-1\tx86_64\tthirdparty\n",true).unwrap();
        assert!(verify_origin(other,&p,"0:1-1").is_err());
    }
}
