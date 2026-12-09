use super::*;
pub const ADAPTER:Adapter=Adapter{id:"scoop",name:"Scoop",os:"windows",executables:&["scoop.ps1"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{parse(&query(exe,&["export"])? )}
fn parse(text:&str)->Result<Vec<InstalledPackage>,String>{
    let root:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Scoop export JSON.")?;
    let apps=root["apps"].as_array().ok_or("Scoop export has no apps array.")?;
    Ok(apps.iter().filter_map(|p|{
        let info=p["Info"].as_str().unwrap_or("");
        if info.contains("Install failed"){return None;}
        let source=p["Source"].as_str()?;
        if source.contains(':')||source.contains('/')||source.starts_with('<'){return None;}
        package("scoop",source,if info.contains("Global install"){"system"}else{"user"},p["Name"].as_str()?,p["Version"].as_str()?)
    }).collect())
}
#[cfg(test)]mod tests{use super::*;#[test]fn buckets(){let a=parse(r#"{"apps":[{"Name":"foo","Version":"1","Source":"extras","Info":"Global install"},{"Name":"bar","Version":"2","Source":"https://example.com/a.json"}]}"#).unwrap();assert_eq!(a.len(),1);assert_eq!(a[0].identity.scope,"system");assert_eq!(a[0].identity.source,"extras");}}
