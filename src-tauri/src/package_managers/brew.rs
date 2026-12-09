use super::*;
pub const ADAPTER:Adapter=Adapter{id:"brew",name:"Homebrew",os:"macos",executables:&["brew"],inventory:Some(list),search:Some(search),observe:None,update_check:Some(check_update),mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{parse(&query(exe,&["info","--json=v2","--installed"])? )}
fn parse(text:&str)->Result<Vec<InstalledPackage>,String>{
    let root:serde_json::Value=serde_json::from_str(text).map_err(|_|"Invalid Homebrew inventory JSON.")?;
    let mut result=vec![];
    for f in root["formulae"].as_array().ok_or("Missing formulae inventory.")?{
        let Some(id)=f["full_name"].as_str() else{continue};
        let Some(tap)=f["tap"].as_str() else{continue};
        let active=f["linked_keg"].as_str().filter(|s|!s.is_empty());
        let installed=f["installed"].as_array().ok_or("Invalid formula inventory.")?;
        let version=active.or_else(||if installed.len()==1{installed[0]["version"].as_str()}else{None});
        if let Some(p)=version.and_then(|v|package("brew",&format!("formula:{tap}"),"unknown",id,v)){result.push(p);}
    }
    for c in root["casks"].as_array().ok_or("Missing cask inventory.")?{
        let (Some(id),Some(tap),Some(v))=(c["full_token"].as_str().or_else(||c["token"].as_str()),c["tap"].as_str(),c["installed"].as_str()) else{continue};
        if let Some(p)=package("brew",&format!("cask:{tap}"),"unknown",id,v){result.push(p);}
    }
    Ok(result)
}
#[cfg(test)]mod tests{use super::*;#[test]fn formula_and_cask(){let a=parse(r#"{"formulae":[{"full_name":"foo","tap":"homebrew/core","linked_keg":"1","installed":[{"version":"1"}]}],"casks":[{"token":"bar","tap":"homebrew/cask","installed":"2"}]}"#).unwrap();assert_eq!(a.len(),2);assert_ne!(a[0].identity.source,a[1].identity.source);}}

fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !term.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-".contains(&b)){
        return Err("Homebrew search requires a literal package-name fragment.".into());
    }
    let pattern=format!("/{}/",term.replace('.',r"\.").replace('+',r"\+"));
    let mut result=vec![];
    for kind in ["formula","cask"]{
        let flag=format!("--{kind}");
        let names=parse_search_names(&query(exe,&["search",&flag,&pattern])?)?;
        if names.is_empty(){continue;}
        let mut args=args(&["info","--json=v2",&flag]);args.extend(names);
        result.extend(parse_available(&runner::run(exe,&args,Duration::from_secs(60))?,kind,term)?);
    }
    Ok(result)
}
fn parse_search_names(output:&str)->Result<Vec<String>,String>{
    let mut names=std::collections::BTreeSet::new();
    for name in output.split_whitespace(){
        if name=="✔"{continue;}
        if !atom(name)||!name.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+-/@".contains(&b)){
            return Err("Unexpected Homebrew search output.".into());
        }
        names.insert(name.to_owned());
        if names.len()>50{return Err("Too many Homebrew matches. Narrow the search.".into());}
    }
    Ok(names.into_iter().collect())
}
fn parse_available(text:&str,kind:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    let root:serde_json::Value=serde_json::from_str(text).map_err(|_|"Invalid Homebrew metadata JSON.")?;
    let key=if kind=="formula"{"formulae"}else{"casks"};
    let mut result=vec![];
    for value in root[key].as_array().ok_or("Missing Homebrew package metadata.")?{
        let id=if kind=="formula"{value["full_name"].as_str()}else{value["full_token"].as_str().or_else(||value["token"].as_str())};
        let version=if kind=="formula"{value["versions"]["stable"].as_str()}else{value["version"].as_str()};
        let (Some(id),Some(tap),Some(version))=(id,value["tap"].as_str(),version) else{continue};
        if !id.to_ascii_lowercase().contains(term){continue;}
        if let Some(row)=package("brew",&format!("{kind}:{tap}"),"unknown",id,version){result.push(row);}
    }
    Ok(result)
}
#[cfg(test)]
mod search_tests{
    use super::*;
    #[test]fn exact_tap_and_kind(){
        let text=r#"{"formulae":[{"full_name":"foo","tap":"homebrew/core","versions":{"stable":"2.0"}},{"full_name":"acme/tools/foo","tap":"acme/tools","versions":{"stable":"3.0"}}]}"#;
        let result=parse_available(text,"formula","foo").unwrap();
        assert_eq!(result.len(),2);assert_eq!(result[1].identity.source,"formula:acme/tools");
        assert!(parse_search_names("--help").is_err());
        assert_eq!(parse_search_names("foo\nacme/tools/foo\n").unwrap().len(),2);
    }
}

fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="brew"||p.scope!="unknown"{return Err("Invalid Homebrew identity.".into());}
    let rows=list(exe)?;
    let mut matched=rows.iter().filter(|r|r.identity==*p);
    let installed=matched.next().ok_or("Homebrew installation is unknown.")?.version.clone();
    if matched.next().is_some(){return Err("Ambiguous Homebrew installation.".into());}
    let output=query(exe,&["outdated","--json=v2"])?;
    outdated(&output,p,installed)
}
fn outdated(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let root:serde_json::Value=serde_json::from_str(output).map_err(|_|"Invalid Homebrew outdated JSON.")?;
    let (kind,tap)=p.source.split_once(':').ok_or("Invalid Homebrew source.")?;
    let key=match kind{"formula"=>"formulae","cask"=>"casks",_=>return Err("Unknown Homebrew package kind.".into())};
    let rows=root[key].as_array().ok_or("Missing Homebrew outdated array.")?;
    let short=p.id.rsplit('/').next().unwrap_or(&p.id);
    let mut candidate=None;
    let mut ambiguous=false;
    for row in rows{
        let name=row["name"].as_str().ok_or("Invalid Homebrew outdated identity.")?;
        if name!=p.id&&name!=short{continue;}
        let explicit_tap=row["tap"].as_str();
        // Bare names in native output cannot establish ownership of a third-party tap.
        if explicit_tap.is_some_and(|t|t!=tap)||(explicit_tap.is_none()&&!name.contains('/')&&tap!="homebrew/core"&&tap!="homebrew/cask"){ambiguous=true;continue;}
        if candidate.is_some(){return Err("Ambiguous Homebrew update.".into());}
        if row["pinned"].as_bool()==Some(true){return Ok(UpdateCheck{state:"unknown",installed_version:Some(installed),candidate_version:None});}
        let version=row["current_version"].as_str().filter(|v|!v.is_empty()).ok_or("Missing Homebrew candidate version.")?;
        candidate=Some(version.to_owned());
    }
    Ok(UpdateCheck{state:if candidate.is_some()&&!ambiguous{"available"}else{"unknown"},installed_version:Some(installed),candidate_version:if ambiguous{None}else{candidate}})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn ambiguous_tap_is_unknown(){
        let p=package("brew","formula:other/tap","unknown","other/tap/foo","1").unwrap().identity;
        let output=r#"{"formulae":[{"name":"foo","current_version":"2"}],"casks":[]}"#;
        assert_eq!(outdated(output,&p,"1".into()).unwrap().state,"unknown");
        let p=package("brew","formula:homebrew/core","unknown","foo","1").unwrap().identity;
        assert_eq!(outdated(output,&p,"1".into()).unwrap().state,"available");
    }
}
