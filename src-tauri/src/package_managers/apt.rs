use super::*;
pub const ADAPTER:Adapter=Adapter{id:"apt",name:"APT / dpkg",os:"linux",executables:&["dpkg-query"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["-W","-f=${binary:Package}\t${Version}\t${db:Status-Abbrev}\n"])?))}
fn installed_status(status:&str)->bool{matches!(status.as_bytes(),[b'i'|b'h',b'i',b' '])}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split('\t');let id=c.next()?;let v=c.next()?;let status=c.next()?;if !installed_status(status){return None;}package("apt","dpkg","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn installed_only(){let a=parse("foo:amd64\t1:2.0\tii \nbar\t1\trc ");assert_eq!(a.len(),1);assert_eq!(a[0].identity.id,"foo:amd64");}}

fn search(_exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    let cache=runner::find(&["apt-cache"]).ok_or("APT package cache is unavailable.")?;
    let pattern=literal_pattern(term)?;
    let names=search_names(&query(&cache,&["search","--names-only",&pattern])?,term)?;
    if names.is_empty(){return Ok(vec![]);}
    let mut args=vec!["policy".to_owned()];args.extend(names.iter().cloned());
    let rows=parse_candidates(&runner::run(&cache,&args,Duration::from_secs(60))?,&names)?;
    if rows.is_empty(){return Ok(rows);}
    let mut command=vec!["show".to_owned(),"--no-all-versions".to_owned()];
    command.extend(rows.iter().map(|row|format!("{}={}",row.identity.id,row.version)));
    let metadata=runner::run(&cache,&command,Duration::from_secs(60))?;
    qualify_candidates(rows,&metadata)
}
fn qualify_candidates(rows:Vec<InstalledPackage>,metadata:&str)->Result<Vec<InstalledPackage>,String>{
    let mut identities:std::collections::HashMap<(String,String),std::collections::BTreeSet<String>>=std::collections::HashMap::new();
    for paragraph in metadata.split("\n\n"){
        let mut name=None;let mut version=None;let mut arch=None;let mut multi=None;
        for line in paragraph.lines(){
            if let Some(value)=line.strip_prefix("Package: "){name=Some(value);}
            if let Some(value)=line.strip_prefix("Version: "){version=Some(value);}
            if let Some(value)=line.strip_prefix("Architecture: "){arch=Some(value);}
            if let Some(value)=line.strip_prefix("Multi-Arch: "){multi=Some(value);}
        }
        let (Some(name),Some(version),Some(arch))=(name,version,arch) else{continue};
        if !atom(name)||!atom(arch){return Err("Invalid APT candidate package or architecture.".into());}
        let id=if multi==Some("same"){format!("{name}:{arch}")}else{name.to_owned()};
        identities.entry((name.to_owned(),version.to_owned())).or_default().insert(id);
    }
    let mut result=vec![];
    for row in rows{
        let ids=identities.remove(&(row.identity.id.clone(),row.version.clone())).ok_or("APT candidate metadata is missing.")?;
        for id in ids{
            let mut identity=row.identity.clone();identity.id=id;
            if !exact_identity(&identity){return Err("Invalid qualified APT identity.".into());}
            result.push(InstalledPackage{identity,version:row.version.clone()});
        }
    }
    Ok(result)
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
    #[test]fn search_qualifies_multiarch_candidates(){
        let rows=vec![package("apt","dpkg","system","foo","2").unwrap(),package("apt","dpkg","system","bar","1").unwrap()];
        let metadata="Package: foo\nVersion: 2\nArchitecture: amd64\nMulti-Arch: same\n\nPackage: bar\nVersion: 1\nArchitecture: all\n";
        let result=qualify_candidates(rows.clone(),metadata).unwrap();
        assert_eq!(result[0].identity.id,"foo:amd64");
        assert_eq!(result[1].identity.id,"bar");
        assert!(qualify_candidates(rows,"Package: other\nVersion: 1\nArchitecture: all\n").is_err());
    }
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
    let (installed,held)=installed_record(exe,p)?.ok_or("APT installed version could not be established.")?;
    if held{return Ok(UpdateCheck{state:"unknown",installed_version:Some(installed),candidate_version:None});}
    let Some(candidate)=exact_candidate(p)? else{return Ok(UpdateCheck{state:"unknown",installed_version:Some(installed),candidate_version:None});};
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

fn installed_record(exe:&Path,p:&PackageIdentity)->Result<Option<(String,bool)>,String>{
    if !exact_identity(p){return Err("Invalid exact dpkg identity.".into());}
    installed_from_rows(&query(exe,&["-W","-f=${binary:Package}\t${Version}\t${db:Status-Abbrev}\n"])?,p)
}
fn installed_from_rows(output:&str,p:&PackageIdentity)->Result<Option<(String,bool)>,String>{
    let mut matched=None;
    let base=p.id.split(':').next().unwrap_or(&p.id);
    for line in output.lines().filter(|l|!l.is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=3||fields[2].len()!=3{return Err("Unexpected dpkg inventory output.".into());}
        let (id,version,status)=(fields[0],fields[1],fields[2]);
        if id!=p.id{
            if !p.id.contains(':')&&id.split(':').next()==Some(base)&&installed_status(status){
                return Err("A qualified architecture is installed; import its exact identity.".into());
            }
            continue;
        }
        if installed_status(status){
            if matched.is_some()||package("apt","dpkg","system",id,version).is_none(){return Err("Ambiguous installed dpkg package.".into());}
            matched=Some((version.to_owned(),status.starts_with('h')));
        }else if status.as_bytes()[1]!=b'c'&&status.as_bytes()[1]!=b'n'{
            return Err("Package is in an intermediate dpkg state; finish native recovery first.".into());
        }
    }
    Ok(matched)
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{Ok(installed_record(exe,p)?.map(|(version,_)|version))}
pub(super) fn exact_candidate(p:&PackageIdentity)->Result<Option<String>,String>{
    if !exact_identity(p){return Err("Invalid exact APT package identity.".into());}
    let cache=runner::find(&["apt-cache"]).ok_or("APT package cache is unavailable.")?;
    candidate_from_policy(&query(&cache,&["policy",&p.id])?,&p.id)
}
fn candidate_from_policy(output:&str,id:&str)->Result<Option<String>,String>{
    if output.trim().is_empty(){return Ok(None);}
    let header=output.lines().next().and_then(|line|line.strip_suffix(':')).ok_or("Invalid APT policy header.")?;
    let base=id.split(':').next().unwrap_or(id);
    if header!=id&&header!=base{return Err("APT policy returned another package.".into());}
    let rows=parse_candidates(output,&[header.to_owned()])?;
    if rows.len()>1{return Err("Ambiguous APT candidate.".into());}
    Ok(rows.into_iter().next().map(|r|r.version))
}
pub(super) fn validate_new_install(p:&PackageIdentity,version:&str)->Result<(),String>{
    let cache=runner::find(&["apt-cache"]).ok_or("APT package cache is unavailable.")?;
    let spec=format!("{}={version}",p.id);
    let output=query(&cache,&["show","--no-all-versions",&spec])?;
    let mut found=false;
    for paragraph in output.split("\n\n"){
        let mut name=None;let mut v=None;let mut arch=None;let mut multi=None;
        for line in paragraph.lines(){
            if let Some(value)=line.strip_prefix("Package: "){name=Some(value);}
            if let Some(value)=line.strip_prefix("Version: "){v=Some(value);}
            if let Some(value)=line.strip_prefix("Architecture: "){arch=Some(value);}
            if let Some(value)=line.strip_prefix("Multi-Arch: "){multi=Some(value);}
        }
        if name!=p.id.split(':').next()||v!=Some(version){continue;}
        let canonical=if multi==Some("same"){format!("{}:{}",name.unwrap_or(""),arch.ok_or("APT candidate architecture is unknown.")?)}else{name.unwrap_or("").to_owned()};
        if canonical!=p.id{return Err("Use the exact architecture-qualified package identity from the native manager.".into());}
        found=true;
    }
    if !found{return Err("Exact APT candidate metadata is unavailable.".into());}
    Ok(())
}
pub(super) fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !exact_identity(p){return Err("Invalid exact APT package identity.".into());}
    match action{
        "install"=>Ok(args(&["--assume-yes","--no-remove","--no-upgrade","install",&p.id])),
        "update"=>Ok(args(&["--assume-yes","--no-remove","--only-upgrade","install",&p.id])),
        "uninstall"=>Ok(args(&["--remove","--",&p.id])),
        _=>Err("Unsupported APT action.".into())
    }
}
pub(super) fn protect_remove(exe:&Path,p:&PackageIdentity)->Result<(),String>{
    let (_,held)=installed_record(exe,p)?.ok_or("Package is not installed.")?;
    if held{return Err("Package is held by dpkg; release the native hold explicitly.".into());}
    let output=query(exe,&["-W","-f=${Essential}\t${Priority}\n","--",&p.id])?;
    let line=output.trim_end_matches(['\r','\n']);
    let (essential,priority)=line.split_once('\t').ok_or("Cannot establish package removal safety.")?;
    if line.contains('\n')||!matches!(essential,""|"no")||!matches!(priority,"optional"|"extra"|"standard"){return Err("Essential or system-critical packages cannot be removed through Updainium.".into());}
    Ok(())
}
#[cfg(test)]mod mutation_tests{
    use super::*;
    #[test]fn exact_architecture_hold_and_candidate(){
        let p=package("apt","dpkg","system","foo:amd64","1").unwrap().identity;
        assert_eq!(candidate_from_policy("foo:\n  Candidate: 2:1.0-1\n",&p.id).unwrap(),Some("2:1.0-1".into()));
        assert!(candidate_from_policy("other:\n  Candidate: 1\n",&p.id).is_err());
        assert_eq!(installed_from_rows("foo:amd64\t1\thi \n",&p).unwrap(),Some(("1".into(),true)));
        assert!(installed_from_rows("foo:amd64\t1\tiU \n",&p).is_err());
        assert_eq!(installed_from_rows("foo:amd64\t1\trc \n",&p).unwrap(),None);
        assert!(installed_from_rows("foo:amd64\t1\tii \n",&PackageIdentity{id:"foo".into(),..p.clone()}).is_err());
        assert!(mutation_args(&p,"update").unwrap().contains(&"--no-remove".into()));
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["--remove","--","foo:amd64"]));
    }
}
