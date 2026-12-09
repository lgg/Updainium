use super::*;
pub const ADAPTER:Adapter=Adapter{id:"brew",name:"Homebrew",os:"macos",executables:&["brew"],inventory:Some(list),search:None,observe:None,mutation:None};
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
