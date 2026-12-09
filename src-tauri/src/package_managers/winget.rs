use super::*;
pub const ADAPTER:Adapter=Adapter{id:"winget",name:"WinGet",os:"windows",executables:&["winget.exe"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
pub const STORE:Adapter=Adapter{id:"msstore",name:"Microsoft Store",os:"windows",executables:&["winget.exe"],inventory:Some(store),search:Some(search_store),observe:None,update_check:Some(check_store_update),mutation:None};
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
    let cmd=match action{"install"=>"install","update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported WinGet action.".into())};
    Ok(args(&[cmd,"--id",&p.id,"--exact","--source","winget","--scope",scope,"--disable-interactivity"]))
}
#[cfg(test)]mod mutation_tests{use super::*;#[test]fn exact_source_scope(){let p=package("winget","winget","user","Vendor.App","1").unwrap().identity;assert_eq!(mutation_args(&p,"update").unwrap(),args(&["upgrade","--id","Vendor.App","--exact","--source","winget","--scope","user","--disable-interactivity"]));assert!(mutation_args(&PackageIdentity{scope:"unknown".into(),..p},"update").is_err());}}

const QUERY:&str=r#"
param([string]$Source,[string]$Term,[string]$Mode)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
if (!(Get-Module -ListAvailable -Name Microsoft.WinGet.Client)) { throw 'Microsoft.WinGet.Client is not installed' }
Import-Module Microsoft.WinGet.Client -ErrorAction Stop
if ($Mode -eq 'search') {
    $items=@(Find-WinGetPackage -Source $Source -Id $Term -MatchOption ContainsCaseInsensitive -Count 101)
    $rows=@($items | ForEach-Object { [pscustomobject]@{id=[string]$_.Id;version=[string]$_.Version;source=[string]$_.Source} })
} else {
    $items=@(Get-WinGetPackage -Source $Source -Id $Term -MatchOption EqualsCaseInsensitive -Count 10)
    $rows=@($items | ForEach-Object { [pscustomobject]@{id=[string]$_.Id;version=[string]$_.InstalledVersion;source=[string]$_.Source;update=[bool]$_.IsUpdateAvailable} })
}
ConvertTo-Json -InputObject $rows -Compress -Depth 3
"#;
fn module_query(source:&str,term:&str,mode:&str)->Result<Vec<serde_json::Value>,String>{
    if !matches!(source,"winget"|"msstore")||!atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){
        return Err("WinGet requires a literal identifier.".into());
    }
    let raw=runner::powershell_query(QUERY,&args(&[source,term,mode]))?;
    serde_json::from_str(&raw).map_err(|_|"WinGet structured query unavailable. Install the official Microsoft.WinGet.Client module manually if needed.".into())
}
fn search_source(source:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    let rows=module_query(source,term,"search")?;
    if rows.len()>100{return Err("Too many WinGet results. Narrow the identifier search.".into());}
    rows.into_iter().map(|row|{
        let id=row["id"].as_str().ok_or("WinGet returned an invalid ID.")?;
        let version=row["version"].as_str().ok_or("WinGet returned an invalid version.")?;
        if row["source"].as_str()!=Some(source){return Err("WinGet returned an unexpected source.".into());}
        package(source,source,"unknown",id,version).ok_or("WinGet returned an invalid package.".into())
    }).collect()
}
fn search(_exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{search_source("winget",term)}
fn search_store(_exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{search_source("msstore",term)}
fn installed_row(p:&PackageIdentity)->Result<Option<serde_json::Value>,String>{
    if p.manager!=p.source||!matches!(p.manager.as_str(),"winget"|"msstore"){return Err("Invalid WinGet source.".into());}
    let rows=module_query(&p.source,&p.id,"installed")?;
    if rows.iter().any(|r|!r["id"].as_str().is_some_and(|id|id.eq_ignore_ascii_case(&p.id))||r["source"].as_str()!=Some(p.source.as_str()))||rows.len()>1{
        return Err("WinGet installed package identity is ambiguous.".into());
    }
    Ok(rows.into_iter().next())
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if p.manager!="winget"||p.source!="winget"||!valid_identity(p){return Err("Invalid WinGet identity.".into());}
    let exported=list(exe)?;
    let matches:Vec<_>=exported.iter().filter(|row|row.identity.id.eq_ignore_ascii_case(&p.id)).collect();
    if let Some(row)=matches.iter().find(|row|row.identity.scope==p.scope){
        if matches.len()!=1{return Err("WinGet package is present in multiple scopes.".into());}
        return Ok(Some(row.version.clone()));
    }
    if !matches.is_empty(){return Err("WinGet package exists in a different or unknown scope.".into());}
    // An export is partial. An exact native module query must also establish absence.
    if installed_row(p)?.is_some(){return Err("WinGet found an installed package but could not establish its scope.".into());}
    Ok(None)
}
fn update_status(p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let row=installed_row(p)?.ok_or("WinGet installed state is unknown.")?;
    if row["version"].as_str()!=Some(installed.as_str()){return Err("WinGet installed version changed or is ambiguous.".into());}
    let update=row["update"].as_bool().ok_or("WinGet did not report update availability.")?;
    let candidate=if update{
        let rows=search_source(&p.source,&p.id)?;
        let mut found=rows.iter().filter(|row|row.identity.id.eq_ignore_ascii_case(&p.id)&&row.identity.source==p.source);
        let candidate=found.next().map(|row|row.version.clone());
        if found.next().is_some(){return Err("WinGet returned an ambiguous update candidate.".into());}
        candidate
    }else{None};
    Ok(UpdateCheck{state:if update{"available"}else{"current"},installed_version:Some(installed),candidate_version:candidate})
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    let installed=observed(exe,p)?.ok_or("WinGet package is not installed.")?;
    update_status(p,installed)
}
fn check_store_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="msstore"||p.source!="msstore"{return Err("Invalid Microsoft Store identity.".into());}
    let rows=store(exe)?;
    let mut matching=rows.into_iter().filter(|row|row.identity==*p);
    let installed=matching.next().ok_or("Microsoft Store installation is unknown.")?.version;
    if matching.next().is_some(){return Err("Microsoft Store installation is ambiguous.".into());}
    update_status(p,installed)
}
