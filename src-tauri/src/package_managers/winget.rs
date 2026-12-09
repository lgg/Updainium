use super::*;
pub const ADAPTER:Adapter=Adapter{id:"winget",name:"WinGet",os:"windows",executables:&["winget.exe"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:Some(mutation_args)};
pub const STORE:Adapter=Adapter{id:"msstore",name:"Microsoft Store",os:"windows",executables:&["winget.exe"],inventory:Some(store),search:None,observe:None,update_check:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{read(exe,"winget")}
fn store(exe:&Path)->Result<Vec<InstalledPackage>,String>{read(exe,"msstore")}
fn read(exe:&Path,manager:&str)->Result<Vec<InstalledPackage>,String>{
    let dir=runner::TempDir::new()?;
    let output=dir.path().join("packages.json");
    runner::run(exe,&vec!["export".into(),"--output".into(),output.to_string_lossy().into_owned(),"--include-versions".into(),"--disable-interactivity".into()],Duration::from_secs(120))?;
    parse(&runner::bounded_read(&output)?,manager)
}
fn parse(text:&str,manager:&str)->Result<Vec<InstalledPackage>,String>{
    let root:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Invalid WinGet export JSON.")?;
    let sources=root["Sources"].as_array().ok_or("WinGet export has no Sources array.")?;
    let mut result=vec![];
    for source in sources{
        if source["SourceDetails"]["Name"].as_str()!=Some(manager){continue;}
        for p in source["Packages"].as_array().ok_or("Invalid WinGet package array.")?{
            let id=p["PackageIdentifier"].as_str().ok_or("WinGet package has no identifier.")?;
            let scope=match p["Scope"].as_str(){Some("user")=>"user",Some("machine")=>"system",_=>"unknown"};
            if let Some(version)=p["Version"].as_str(){if let Some(row)=package(manager,manager,scope,id,version){result.push(row);}}
        }
    }
    Ok(result)
}
#[cfg(test)]mod tests{use super::*;#[test]fn source_and_scope(){let json=r#"{"Sources":[{"SourceDetails":{"Name":"winget"},"Packages":[{"PackageIdentifier":"A.B","Version":"1","Scope":"machine"}]},{"SourceDetails":{"Name":"msstore"},"Packages":[{"PackageIdentifier":"9ABC","Version":"2"}]}]}"#;assert_eq!(parse(json,"winget").unwrap()[0].identity.scope,"system");assert_eq!(parse(json,"msstore").unwrap()[0].identity.scope,"unknown");}}

pub fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !valid_identity(p)||p.manager!="winget"||p.source!="winget"||!p.id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){return Err("WinGet action requires an exact package ID and source.".into());}
    let scope=match p.scope.as_str(){"user"=>"user","system"=>"machine",_=>return Err("WinGet installation scope is not known.".into())};
    let cmd=match action{"update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported WinGet action.".into())};
    Ok(args(&[cmd,"--id",&p.id,"--exact","--source","winget","--scope",scope,"--disable-interactivity"]))
}
#[cfg(test)]mod mutation_tests{use super::*;#[test]fn exact_source_scope(){let p=package("winget","winget","user","Vendor.App","1").unwrap().identity;assert_eq!(mutation_args(&p,"update").unwrap(),args(&["upgrade","--id","Vendor.App","--exact","--source","winget","--scope","user","--disable-interactivity"]));assert!(mutation_args(&PackageIdentity{scope:"unknown".into(),..p},"update").is_err());}}
