use super::*;
pub const ADAPTER:Adapter=Adapter{id:"dnf",name:"DNF / RPM",os:"linux",executables:&["dnf5","dnf"],inventory:Some(list),search:Some(search),observe:None,update_check:Some(check_update),mutation:None};
fn list(_exe:&Path)->Result<Vec<InstalledPackage>,String>{let rpm=runner::find(&["rpm"]).ok_or("RPM database reader is not available.")?;Ok(parse(&query(&rpm,&["-qa","--qf","%{NAME}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\t%{ARCH}\n"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split('\t');let id=c.next()?;let v=c.next()?;let arch=c.next()?;package("dnf","rpmdb","system",&format!("{id}.{arch}"),v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn architecture(){assert_eq!(parse("foo\t0:1.0-1\tx86_64")[0].identity.id,"foo.x86_64");}}

fn safe_name(value:&str)->bool{atom(value)&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b))}
fn repoquery(exe:&Path,extra:&[&str])->Result<Vec<InstalledPackage>,String>{
    // Query only existing configured repositories; no refresh or package mutation.
    let mut command=args(&["-C","repoquery","--queryformat","%{name}\t%{epoch}:%{version}-%{release}\t%{arch}\t%{repoid}"]);
    command.extend(args(extra));
    let output=runner::run(exe,&command,Duration::from_secs(90))?;
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=4||!safe_name(fields[0])||!safe_name(fields[2])||!safe_name(fields[3]){return Err("Unexpected DNF query output.".into());}
        let version=fields[1].replace("(none):","0:");
        if let Some(row)=package("dnf",&format!("repo:{}",fields[3]),"system",&format!("{}.{}",fields[0],fields[2]),&version){result.push(row);}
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
    let mut matching=list(exe)?.into_iter().filter(|r|r.identity==*p);
    let installed=matching.next().ok_or("RPM installation is unknown.")?.version;
    if matching.next().is_some(){return Err("Multiple installed RPM versions are ambiguous.".into());}
    let mut candidates=repoquery(exe,&["--upgrades","--latest-limit","1",&p.id])?.into_iter().filter(|r|r.identity.id==p.id);
    let candidate=candidates.next().map(|r|r.version);
    if candidates.any(|r|Some(r.version)!=candidate){return Err("DNF returned conflicting upgrade candidates.".into());}
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
