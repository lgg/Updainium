use super::*;
pub const ADAPTER:Adapter=Adapter{id:"snap",name:"Snap",os:"linux",executables:&["snap"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["list"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split_whitespace();let id=c.next()?;let version=c.next()?;let _revision=c.next()?;let channel=c.next()?;let _publisher=c.next()?;if id=="Name"||channel=="-" {return None;}package("snap",&format!("store:{channel}"),"system",id,version)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn channel(){let p=parse("Name Version Rev Tracking Publisher Notes\nfoo 1.0 12 latest/stable foo -");assert_eq!(p[0].identity.source,"store:latest/stable");}}

fn name_valid(name:&str)->bool{!name.is_empty()&&name.len()<=128&&name.as_bytes()[0].is_ascii_alphanumeric()&&name.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-')}
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !name_valid(term){return Err("Snap search requires a literal snap name.".into());}
    let raw=query(exe,&["find",term])?;
    let mut result=vec![];
    for line in raw.lines().filter(|l|!l.trim().is_empty()){
        let mut cols=line.split_whitespace();
        let name=cols.next().unwrap_or("");
        if name=="Name"{continue;}
        let version=cols.next().ok_or("Unexpected Snap search output.")?;
        if !name_valid(name)||!name.contains(term){continue;}
        if let Some(row)=package("snap","store:latest/stable","system",name,version){result.push(row);}
    }
    Ok(result)
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="snap"||p.scope!="system"||!p.source.starts_with("store:")||!name_valid(&p.id){return Err("Invalid Snap identity.".into());}
    let rows=list(exe)?;
    let mut matching=rows.into_iter().filter(|r|r.identity.id==p.id);
    let installed=matching.next().ok_or("Snap installed state is unknown.")?;
    if installed.identity!=*p||matching.next().is_some(){return Err("Snap channel changed or installation is ambiguous.".into());}
    // Native refresh listing queries without applying changes; channels stay owned by snapd.
    let output=query(exe,&["refresh","--list"])?;
    update_listing(&output,p,installed.version)
}
fn update_listing(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let mut version=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let cols:Vec<_>=line.split_whitespace().collect();
        if cols.first()==Some(&"Name")||line.trim()=="All snaps up to date."{continue;}
        if cols.len()<4{return Err("Unexpected Snap refresh listing.".into());}
        if cols[0]!=p.id{continue;}
        if version.is_some(){return Err("Ambiguous Snap update listing.".into());}
        version=Some(cols[1].to_owned());
    }
    Ok(UpdateCheck{state:if version.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:version})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn native_refresh_listing(){
        let p=package("snap","store:latest/stable","system","foo","1").unwrap().identity;
        assert_eq!(update_listing("Name Version Rev Size Publisher Notes\nfoo 2 14 2MB example -",&p,"1".into()).unwrap().state,"available");
        assert!(update_listing("foo 2 14 2MB example -\nfoo 2 15 2MB example -",&p,"1".into()).is_err());
    }
}

fn exact_identity(p:&PackageIdentity)->bool{
    valid_identity(p)&&p.manager=="snap"&&p.scope=="system"&&name_valid(&p.id)&&
    p.source.strip_prefix("store:").is_some_and(|c|!c.is_empty()&&c.split('/').count()<=3&&c.split('/').all(|part|atom(part)&&part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))))
}
fn installed_record(output:&str,p:&PackageIdentity)->Result<Option<(String,String)>,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.first()==Some(&"Name")||line.starts_with("No snaps are installed"){continue;}
        if fields.len()<6{return Err("Unexpected Snap installed inventory.".into());}
        if fields[0]!=p.id{continue;}
        let channel=fields[3];
        let source=format!("store:{channel}");
        if source!=p.source||matched.is_some(){return Err("Snap installation channel or identity is ambiguous.".into());}
        if !fields[2].bytes().all(|b|b.is_ascii_digit()){return Err("Snap revision is not a store revision.".into());}
        matched=Some((fields[1].to_owned(),fields[2].to_owned()));
    }
    Ok(matched)
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !exact_identity(p){return Err("Invalid Snap identity.".into());}
    Ok(installed_record(&query(exe,&["list"])?,p)?.map(|(version,_)|version))
}
pub(super) fn installed_revision(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    if !exact_identity(p){return Err("Invalid Snap identity.".into());}
    installed_record(&query(exe,&["list"])?,p)?.map(|(_,revision)|revision).ok_or("Snap installed revision is unavailable.".into())
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !exact_identity(p){return Err("Invalid Snap identity.".into());}
    match action{
        "install" if p.source=="store:latest/stable"=>Ok(args(&["install",&p.id,"--channel=latest/stable"])),
        "update"=>Ok(args(&["refresh",&p.id])),
        "uninstall"=>Ok(args(&["remove",&p.id])),
        _=>Err("Unsupported Snap action or channel.".into())
    }
}
#[cfg(test)]mod mutation_tests{
    use super::*;
    #[test]fn exact_channel_and_no_purge(){
        let p=package("snap","store:latest/stable","system","foo","1").unwrap().identity;
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["remove","foo"]));
        assert_eq!(installed_record("Name Version Rev Tracking Publisher Notes\nfoo 1 123 latest/stable publisher -",&p).unwrap(),Some(("1".into(),"123".into())));
        assert!(installed_record("foo 1 123 latest/edge publisher -",&p).is_err());
    }
}

pub(super) fn reviewed_update_revision(exe:&Path,p:&PackageIdentity,expected:&str)->Result<String,String>{
    if !exact_identity(p){return Err("Invalid exact Snap identity.".into());}
    update_revision_from_rows(&query(exe,&["refresh","--list"])?,p,expected)
}
fn update_revision_from_rows(output:&str,p:&PackageIdentity,expected:&str)->Result<String,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let cols:Vec<_>=line.split_whitespace().collect();
        if cols.first()==Some(&"Name")||line.trim()=="All snaps up to date."{continue;}
        if cols.len()<4{return Err("Unexpected Snap refresh listing.".into());}
        if cols[0]!=p.id{continue;}
        if cols[1]!=expected||cols[2].is_empty()||!cols[2].bytes().all(|b|b.is_ascii_digit())||matched.is_some(){
            return Err("Snap update version or revision is ambiguous.".into());
        }
        matched=Some(cols[2].to_owned());
    }
    matched.ok_or("Exact Snap update revision is unavailable.".into())
}
#[cfg(test)]mod revision_tests{
    use super::*;
    #[test]fn exact_store_revision_matches_reviewed_version(){
        let p=package("snap","store:latest/stable","system","foo","1").unwrap().identity;
        assert_eq!(update_revision_from_rows("foo 2 14 2MB example -",&p,"2").unwrap(),"14");
        assert!(update_revision_from_rows("foo 2 x14 2MB example -",&p,"2").is_err());
        assert!(update_revision_from_rows("foo 3 14 2MB example -",&p,"2").is_err());
        assert!(update_revision_from_rows("foo 2 14 2MB example -\nfoo 2 15 2MB example -",&p,"2").is_err());
    }
}
