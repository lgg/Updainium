use super::*;
pub const ADAPTER:Adapter=Adapter{id:"chocolatey",name:"Chocolatey",os:"windows",executables:&["choco.exe"],inventory:Some(list),search:Some(search),observe:None,update_check:Some(check_update),mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{
    let version=query(exe,&["--version"])?;
    let major=version.trim().split('.').next().and_then(|v|v.parse::<u32>().ok()).ok_or("Unknown Chocolatey version.")?;
    let output=if major>=2{query(exe,&["list","--limit-output"])?}else{query(exe,&["list","--local-only","--limit-output"])?};
    Ok(parse(&output))
}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let (id,v)=line.trim().split_once('|')?;package("chocolatey","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn local_inventory(){assert_eq!(parse("foo|1.2\nbar|2.0\n2 packages installed").len(),2);}}

fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="chocolatey"||p.source!="local"||p.scope!="system"{return Err("Invalid Chocolatey installation identity.".into());}
    let rows=list(exe)?;
    let mut found=rows.iter().filter(|r|r.identity.id.eq_ignore_ascii_case(&p.id));
    let installed=found.next().ok_or("Chocolatey installation is unknown.")?.version.clone();
    if found.next().is_some(){return Err("Ambiguous Chocolatey installation.".into());}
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
    let output=query(exe,&["search",term,"--limit-output","--source","https://community.chocolatey.org/api/v2/"])?;
    parse_search(&output)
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
