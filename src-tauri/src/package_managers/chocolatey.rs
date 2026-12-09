use super::*;
const COMMUNITY:&str="https://community.chocolatey.org/api/v2/";
pub const ADAPTER:Adapter=Adapter{id:"chocolatey",name:"Chocolatey",os:"windows",executables:&["choco.exe"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{
    Ok(parse(&local_output(exe)?))
}
fn local_output(exe:&Path)->Result<String,String>{
    let version=query(exe,&["--version"])?;
    let major=version.trim().split('.').next().and_then(|v|v.parse::<u32>().ok()).ok_or("Unknown Chocolatey version.")?;
    let output=if major>=2{query(exe,&["list","--limit-output"])?}else{query(exe,&["list","--local-only","--limit-output"])?};
    Ok(output)
}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let (id,v)=line.trim().split_once('|')?;package("chocolatey","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn local_inventory(){assert_eq!(parse("foo|1.2\nbar|2.0\n2 packages installed").len(),2);}}

fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="chocolatey"||p.source!="local"||p.scope!="system"{return Err("Invalid Chocolatey installation identity.".into());}
    let installed=observed(exe,p)?.ok_or("Chocolatey installation is unknown.")?;
    let (_,output)=runner::run_status(exe,&args(&["outdated","--limit-output"]),Duration::from_secs(90),&[0,2])?;
    parse_outdated(&output,p,installed)
}
fn parse_outdated(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let mut candidate=None;
    let mut pinned=false;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.trim().split('|').collect();
        if fields.len()!=4{return Err("Unexpected Chocolatey outdated output.".into());}
        if !fields[0].eq_ignore_ascii_case(&p.id){continue;}
        if fields[1]!=installed||candidate.is_some(){return Err("Chocolatey installed version changed or is ambiguous.".into());}
        if !fields[3].eq_ignore_ascii_case("true")&&!fields[3].eq_ignore_ascii_case("false"){return Err("Chocolatey pin state is unknown.".into());}
        pinned=fields[3].eq_ignore_ascii_case("true");
        if fields[2].is_empty()||fields[2]==installed||package("chocolatey","local","system",&p.id,fields[2]).is_none(){return Err("Invalid Chocolatey upgrade candidate.".into());}
        candidate=Some(fields[2].to_owned());
    }
    // Configured source selection is native; absence does not prove a package is current.
    Ok(UpdateCheck{state:if candidate.is_some()&&!pinned{"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn pinned_is_not_eligible(){
        let p=package("chocolatey","local","system","foo","1").unwrap().identity;
        assert_eq!(parse_outdated("foo|1|2|false",&p,"1".into()).unwrap().state,"available");
        assert_eq!(parse_outdated("foo|1|2|true",&p,"1".into()).unwrap().state,"unknown");
        assert!(parse_outdated("foo|0|2|false",&p,"1".into()).is_err());
    }
}

fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    // Explicit public catalog only; never infer that a local package came from it.
    let output=query(exe,&["search",term,"--limit-output","--source",COMMUNITY])?;
    parse_search(&output)
}
pub(super) fn exact_install_candidate(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    if !local_identity(p)||reserved(&p.id){return Err("Invalid exact Chocolatey installation target.".into());}
    let output=query(exe,&["search",&p.id,"--exact","--limit-output","--source",COMMUNITY])?;
    exact_community_candidate(&output,p)
}
fn exact_community_candidate(output:&str,p:&PackageIdentity)->Result<String,String>{
    let rows=parse_search(output)?;
    if rows.len()!=1||!rows[0].identity.id.eq_ignore_ascii_case(&p.id){return Err("Exact community catalog candidate is absent or ambiguous.".into());}
    Ok(rows[0].version.clone())
}
fn parse_search(output:&str)->Result<Vec<InstalledPackage>,String>{
    let mut rows=Vec::new();
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let (id,version)=line.trim().split_once('|').ok_or("Unexpected Chocolatey search output.")?;
        let row=package("chocolatey","community","system",id,version).filter(|r|!r.version.contains('|')).ok_or("Invalid Chocolatey search result.")?;
        rows.push(row);
        if rows.len()>500{return Err("Too many search results; narrow the query.".into());}
    }
    Ok(rows)
}
#[cfg(test)]mod search_tests{
    use super::*;
    #[test]fn community_source_is_not_local_ownership(){
        let result=parse_search("foo|2.0\nbar|1.0").unwrap();
        assert_eq!(result[0].identity.source,"community");
        assert_ne!(result[0].identity,package("chocolatey","local","system","foo","2.0").unwrap().identity);
        assert!(parse_search("foo|2.0|extra").is_err());
        assert!(parse_search("unexpected diagnostic").is_err());
    }
}

fn local_identity(p:&PackageIdentity)->bool{valid_identity(p)&&p.manager=="chocolatey"&&p.source=="local"&&p.scope=="system"&&p.id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !local_identity(p){return Err("Chocolatey requires an exact local installation identity.".into());}
    observe_rows(&local_output(exe)?,p)
}
fn observe_rows(output:&str,p:&PackageIdentity)->Result<Option<String>,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let (id,version)=line.trim().split_once('|').ok_or("Unexpected Chocolatey local inventory.")?;
        if !id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||version.contains('|')||package("chocolatey","local","system",id,version).is_none(){return Err("Invalid Chocolatey local inventory.".into());}
        if id.eq_ignore_ascii_case(&p.id)&&matched.replace(version.to_owned()).is_some(){return Err("Ambiguous Chocolatey installation.".into());}
    }
    Ok(matched)
}
fn reserved(id:&str)->bool{
    id.eq_ignore_ascii_case("all")||id.eq_ignore_ascii_case("chocolatey")
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !local_identity(p)||reserved(&p.id){return Err("Chocolatey requires an exact local package ID; bulk and manager-self operations are unavailable.".into());}
    match action{
        "install"=>Ok(args(&["install",&p.id,"--yes","--source",COMMUNITY])),
        "update"=>Ok(args(&["upgrade",&p.id,"--yes","--fail-on-unfound","--fail-on-not-installed"])),
        "uninstall"=>Ok(args(&["uninstall",&p.id,"--yes"])),
        _=>Err("Unsupported Chocolatey action.".into())
    }
}
#[cfg(test)]mod mutation_tests{
    use super::*;
    #[test]fn removal_is_exact_and_no_dependency_cascade(){
        let p=package("chocolatey","local","system","foo","1").unwrap().identity;
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["uninstall","foo","--yes"]));
        assert_eq!(mutation_args(&p,"update").unwrap(),args(&["upgrade","foo","--yes","--fail-on-unfound","--fail-on-not-installed"]));
        assert_eq!(mutation_args(&p,"install").unwrap(),args(&["install","foo","--yes","--source",COMMUNITY]));
        for name in ["all","ALL","chocolatey"]{
            let reserved=PackageIdentity{id:name.into(),..p.clone()};
            for action in ["install","update","uninstall"]{assert!(mutation_args(&reserved,action).is_err());}
        }
        assert_eq!(exact_community_candidate("Foo|2",&p).unwrap(),"2");
        assert!(exact_community_candidate("foo|2\nfoo|3",&p).is_err());
        assert!(exact_community_candidate("other|2",&p).is_err());
        assert!(observe_rows("foo|1\nFoo|2",&p).is_err());
        assert_eq!(observe_rows("bar|1",&p).unwrap(),None);
    }
}
