use super::*;
pub const ADAPTER:Adapter=Adapter{id:"apt",name:"APT / dpkg",os:"linux",executables:&["dpkg-query"],inventory:Some(list),search:Some(search),observe:None,update_check:Some(check_update),mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["-W","-f=${binary:Package}\t${Version}\t${db:Status-Abbrev}\n"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split('\t');let id=c.next()?;let v=c.next()?;let status=c.next()?;if !status.starts_with("ii"){return None;}package("apt","dpkg","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn installed_only(){let a=parse("foo:amd64\t1:2.0\tii \nbar\t1\trc ");assert_eq!(a.len(),1);assert_eq!(a[0].identity.id,"foo:amd64");}}

fn search(_exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    let cache=runner::find(&["apt-cache"]).ok_or("APT package cache is unavailable.")?;
    let pattern=literal_pattern(term)?;
    let names=search_names(&query(&cache,&["search","--names-only",&pattern])?,term)?;
    if names.is_empty(){return Ok(vec![]);}
    let mut args=vec!["policy".to_owned()];args.extend(names.iter().cloned());
    parse_candidates(&runner::run(&cache,&args,Duration::from_secs(60))?,&names)
}
fn literal_pattern(term:&str)->Result<String,String>{
    if !term.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)||
        !term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b)){
        return Err("APT search requires a literal package-name fragment.".into());
    }
    Ok(term.replace('.',r"\.").replace('+',r"\+"))
}
fn search_names(output:&str,term:&str)->Result<Vec<String>,String>{
    let mut names=std::collections::BTreeSet::new();
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let (id,_)=line.split_once(" - ").ok_or("Unexpected APT search output.")?;
        if !id.is_empty()&&id.as_bytes()[0].is_ascii_alphanumeric()&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b".+-".contains(&b))&&id.contains(term){
            names.insert(id.to_owned());
            if names.len()>100{return Err("Too many APT matches. Narrow the search.".into());}
        }
    }
    Ok(names.into_iter().collect())
}
fn parse_candidates(output:&str,names:&[String])->Result<Vec<InstalledPackage>,String>{
    let mut id:Option<&str>=None;
    let mut seen=std::collections::HashSet::new();
    let mut result=vec![];
    for line in output.lines(){
        if line.is_empty(){continue;}
        if !line.starts_with(char::is_whitespace){
            if id.is_some(){return Err("APT policy is missing a candidate.".into());}
            let name=line.strip_suffix(':').ok_or("Unexpected APT policy output.")?;
            if !names.iter().any(|n|n==name)||!seen.insert(name){return Err("APT returned an ambiguous package identity.".into());}
            id=Some(name);
        }else if let Some(version)=line.trim().strip_prefix("Candidate: "){
            let name=id.take().ok_or("APT returned a candidate without a package.")?;
            if version!="(none)"{
                result.push(package("apt","dpkg","system",name,version).ok_or("Invalid APT candidate.")?);
            }
        }
    }
    if id.is_some(){return Err("APT policy is missing a candidate.".into());}
    Ok(result)
}
#[cfg(test)]
mod search_tests{
    use super::*;
    #[test]fn literal_and_bounded_search(){
        assert_eq!(literal_pattern("libc++").unwrap(),r"libc\+\+");
        assert!(literal_pattern("--help").is_err());
        assert!(literal_pattern(".*").is_err());
        assert_eq!(search_names("foo - description\nfoobar - another\n","foo").unwrap(),vec!["foo","foobar"]);
        let many=(0..101).map(|i|format!("foo{i} - x\n")).collect::<String>();
        assert!(search_names(&many,"foo").is_err());
    }
    #[test]fn candidate_and_absence(){
        let names=vec!["foo".into(),"bar".into()];
        let results=parse_candidates("foo:\n  Installed: (none)\n  Candidate: 2:1.0-1\nbar:\n  Candidate: (none)\n",&names).unwrap();
        assert_eq!(results.len(),1);assert_eq!(results[0].version,"2:1.0-1");
        assert!(parse_candidates("other:\n  Candidate: 1\n",&names).is_err());
        assert!(parse_candidates("foo:\n  Candidate: 1\n  Candidate: 2\n",&names).is_err());
    }
}

fn exact_identity(p:&PackageIdentity)->bool{
    valid_identity(p)&&p.manager=="apt"&&p.source=="dpkg"&&p.scope=="system"&&p.id.split(':').count()<=2&&
    p.id.split(':').all(|part|!part.is_empty()&&part.as_bytes()[0].is_ascii_alphanumeric()&&part.bytes().all(|b|b.is_ascii_alphanumeric()||b".+-".contains(&b)))
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if !exact_identity(p){return Err("APT update query requires an exact installed package identity.".into());}
    let installed=list(exe)?.into_iter().filter(|row|row.identity==*p).map(|row|row.version).collect::<Vec<_>>();
    if installed.len()!=1{return Err("APT installed version could not be established uniquely.".into());}
    let installed=installed.into_iter().next().unwrap();
    let cache=runner::find(&["apt-cache"]).ok_or("APT package cache is unavailable.")?;
    let candidates=parse_candidates(&query(&cache,&["policy",&p.id])?,&[p.id.clone()])?;
    if candidates.is_empty(){return Ok(UpdateCheck{state:"unknown",installed_version:Some(installed),candidate_version:None});}
    let candidate=candidates.into_iter().next().unwrap().version;
    let dpkg=runner::find(&["dpkg"]).ok_or("Native Debian version comparison is unavailable.")?;
    let (code,_)=runner::run_status(&dpkg,&args(&["--compare-versions",&candidate,"gt",&installed]),Duration::from_secs(10),&[0,1])?;
    let state=if code==0{"available"}else if candidate==installed{"current"}else{"unknown"};
    Ok(UpdateCheck{state,installed_version:Some(installed),candidate_version:Some(candidate)})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn identity_is_exact(){
        let p=package("apt","dpkg","system","libc6:amd64","1").unwrap().identity;
        assert!(exact_identity(&p));
        assert!(!exact_identity(&PackageIdentity{id:"foo/bar".into(),..p.clone()}));
        assert!(!exact_identity(&PackageIdentity{scope:"user".into(),..p}));
    }
}
