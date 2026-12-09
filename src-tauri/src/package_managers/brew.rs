use super::*;
pub const ADAPTER:Adapter=Adapter{id:"brew",name:"Homebrew",os:"macos",executables:&["brew"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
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

fn target(p:&PackageIdentity)->Result<(String,String),String>{
    if !valid_identity(p)||p.manager!="brew"||p.scope!="unknown"{return Err("Invalid Homebrew identity.".into());}
    let (kind,tap)=p.source.split_once(':').ok_or("Homebrew tap identity is missing.")?;
    if !matches!(kind,"formula"|"cask")||tap.split('/').count()!=2||
        !tap.split('/').all(|part|atom(part)&&part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))){
        return Err("Invalid Homebrew tap.".into());
    }
    let short=p.id.rsplit('/').next().ok_or("Invalid Homebrew package name.")?;
    if !atom(short)||!short.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+@".contains(&b)){
        return Err("Invalid Homebrew package name.".into());
    }
    let full=format!("{tap}/{short}");
    if p.id!=short&&p.id!=full{return Err("Homebrew package does not belong to the selected tap.".into());}
    Ok((format!("--{kind}"),full))
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    let (flag,full)=target(p)?;
    let raw=query(exe,&["info","--json=v2",&flag,&full])?;
    observe_metadata(&raw,p)
}
fn observe_metadata(raw:&str,p:&PackageIdentity)->Result<Option<String>,String>{
    let root:serde_json::Value=serde_json::from_str(raw).map_err(|_|"Invalid Homebrew package JSON.")?;
    let (kind,tap)=p.source.split_once(':').ok_or("Invalid Homebrew source.")?;
    let key=if kind=="formula"{"formulae"}else{"casks"};
    let rows=root[key].as_array().ok_or("Missing Homebrew package metadata.")?;
    if rows.len()!=1{return Err("Homebrew returned an ambiguous package.".into());}
    let row=&rows[0];
    let id=if kind=="formula"{row["full_name"].as_str()}else{row["full_token"].as_str().or_else(||row["token"].as_str())};
    if id!=Some(p.id.as_str())||row["tap"].as_str()!=Some(tap){return Err("Homebrew package tap or identity changed.".into());}
    if kind=="formula"{
        let installed=row["installed"].as_array().ok_or("Homebrew installed versions are unavailable.")?;
        if installed.is_empty(){return Ok(None);}
        let linked=row["linked_keg"].as_str().filter(|v|!v.is_empty());
        if installed.len()>1&&linked.is_none(){return Err("Homebrew has multiple unlinked installed versions.".into());}
        let version=linked.or_else(||installed.first().and_then(|v|v["version"].as_str())).filter(|v|!v.is_empty()).ok_or("Homebrew installed version is unknown.")?;
        Ok(Some(version.to_owned()))
    }else{
        match row.get("installed"){
            Some(serde_json::Value::Null)=>Ok(None),
            Some(serde_json::Value::String(v)) if !v.is_empty()=>Ok(Some(v.clone())),
            _=>Err("Homebrew cask installation state is unknown.".into())
        }
    }
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    let (flag,full)=target(p)?;
    let cmd=match action{"install"=>"install","update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported Homebrew action.".into())};
    Ok(args(&[cmd,&flag,&full]))
}
#[cfg(test)]mod native_tests{
    use super::*;
    #[test]fn no_tap_switch_or_data_wipe(){
        let p=package("brew","formula:homebrew/core","unknown","foo","1").unwrap().identity;
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["uninstall","--formula","homebrew/core/foo"]));
        assert!(target(&PackageIdentity{id:"other/tap/foo".into(),..p.clone()}).is_err());
        assert_eq!(observe_metadata(r#"{"formulae":[{"full_name":"foo","tap":"homebrew/core","installed":[]}]}"#,&p).unwrap(),None);
        assert!(observe_metadata(r#"{"formulae":[{"full_name":"foo","tap":"other/tap","installed":[]}]}"#,&p).is_err());
    }
}
