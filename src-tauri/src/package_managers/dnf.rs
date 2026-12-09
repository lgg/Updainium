use super::*;
pub const ADAPTER:Adapter=Adapter{id:"dnf",name:"DNF / RPM",os:"linux",executables:&["dnf5","dnf"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(_exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(unambiguous_rows(installed_rows()?))}
fn unambiguous_rows(rows:Vec<InstalledPackage>)->Vec<InstalledPackage>{
    let mut counts=std::collections::HashMap::new();
    for row in &rows{*counts.entry(row.identity.id.clone()).or_insert(0usize)+=1;}
    rows.into_iter().filter(|row|counts.get(&row.identity.id)==Some(&1)).collect()
}

pub(super) fn safe_name(value:&str)->bool{atom(value)&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b))}
fn repoquery(exe:&Path,extra:&[&str])->Result<Vec<InstalledPackage>,String>{
    let version=runner::run(exe,&args(&["--version"]),Duration::from_secs(15))?;
    let format=repo_format(&version)?;
    let mut command=args(&["-C","-q","repoquery","--queryformat",format]);
    command.extend(args(extra));
    let output=runner::run(exe,&command,Duration::from_secs(90))?;
    parse_repoquery(&output)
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
fn parse_repoquery(output:&str)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=4||!safe_name(fields[0])||!safe_name(fields[2])||!safe_name(fields[3]){return Err("Unexpected DNF query output.".into());}
        let version=fields[1].replace("(none):","0:");
        let row=package("dnf",&format!("repo:{}",fields[3]),"system",&format!("{}.{}",fields[0],fields[2]),&version).ok_or("Invalid DNF package row.")?;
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
    if p.manager!="dnf"||p.source!="rpmdb"||p.scope!="system"||!safe_name(&p.id){return Err("Invalid RPM package identity.".into());}
    let installed=observed(exe,p)?.ok_or("RPM installation is unknown.")?;
    let mut candidates=repoquery(exe,&["--upgrades","--latest-limit","1",&p.id])?.into_iter().filter(|r|r.identity.id==p.id);
    let candidate=candidates.next().map(|r|r.version);
    if candidates.any(|r|Some(r.version)!=candidate){return Err("DNF returned conflicting upgrade candidates.".into());}
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}

fn exact_local(p:&PackageIdentity)->bool{
    p.manager=="dnf"&&p.source=="rpmdb"&&p.scope=="system"&&p.id.rsplit_once('.').is_some_and(|(name,arch)|safe_name(name)&&safe_name(arch))
}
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
fn observed(_exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !exact_local(p){return Err("Only exact installed RPM identities can be observed.".into());}
    exact_observation(installed_rows()?,p)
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
    if !exact_local(p)||!matches!(action,"update"|"uninstall"){return Err("Only exact installed RPM upgrades or removals are supported.".into());}
    let name=p.id.rsplit_once('.').unwrap().0;
    if name=="kernel"||name.starts_with("kernel-")||matches!(name,"dnf"|"dnf5"|"rpm"|"glibc"|"systemd"){
        return Err("Update core system packages through the native system update workflow.".into());
    }
    if action=="uninstall"{return Ok(args(&["-e",&p.id]));}
    Ok(args(&["--assumeyes","--setopt=allow_vendor_change=False","--setopt=obsoletes=False","upgrade",&p.id]))
}
pub(super) fn version_target(p:&PackageIdentity,version:&str)->Result<String,String>{
    if !exact_local(p){return Err("Invalid RPM upgrade identity.".into());}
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
    unique_repository(repoquery(exe,&["--upgrades","--latest-limit","1",&p.id])?,p,version)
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
