use super::*;
pub const ADAPTER:Adapter=Adapter{id:"winget",name:"WinGet",os:"windows",executables:&["winget.exe"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
pub const STORE:Adapter=Adapter{id:"msstore",name:"Microsoft Store",os:"windows",executables:&["winget.exe"],inventory:Some(store),search:Some(search_store),observe:Some(observed),update_check:Some(check_store_update),mutation:Some(store_mutation_args)};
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
fn store_mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !valid_identity(p)||p.manager!="msstore"||p.source!="msstore"||p.scope!="user"||
        p.id.len()<3||!p.id.bytes().all(|b|b.is_ascii_alphanumeric()){
        return Err("Microsoft Store actions require an exact Store product ID and explicit user scope.".into());
    }
    let cmd=match action{"install"=>"install","update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported Microsoft Store action.".into())};
    // Agreements and account authentication are never silently accepted or substituted.
    Ok(args(&[cmd,"--id",&p.id,"--exact","--source","msstore","--scope","user","--disable-interactivity"]))
}
#[cfg(test)]mod mutation_tests{use super::*;#[test]fn exact_source_scope(){let p=package("winget","winget","user","Vendor.App","1").unwrap().identity;assert_eq!(mutation_args(&p,"update").unwrap(),args(&["upgrade","--id","Vendor.App","--exact","--source","winget","--scope","user","--disable-interactivity"]));assert!(mutation_args(&PackageIdentity{scope:"unknown".into(),..p},"update").is_err());}}

const QUERY:&str=r#"
param([string]$Source,[string]$Term,[string]$Mode,[string]$Target='')
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
if (!(Get-Module -ListAvailable -Name Microsoft.WinGet.Client)) { throw 'Microsoft.WinGet.Client is not installed' }
Import-Module Microsoft.WinGet.Client -ErrorAction Stop
if ($Mode -eq 'search' -or $Mode -eq 'search-exact') {
    $match=if ($Mode -eq 'search-exact') {'EqualsCaseInsensitive'} else {'ContainsCaseInsensitive'}
    $items=@(Find-WinGetPackage -Source $Source -Id $Term -MatchOption $match -Count 101)
    $rows=@($items | ForEach-Object { [pscustomobject]@{id=[string]$_.Id;version=[string]$_.Version;source=[string]$_.Source} })
} else {
    $items=@(Get-WinGetPackage -Source $Source -Id $Term -MatchOption EqualsCaseInsensitive -Count 10)
    $rows=@($items | ForEach-Object { $comparison=if ($Mode -eq 'compare') {[string]$_.CompareToVersion($Target)} else {''}; [pscustomobject]@{id=[string]$_.Id;version=[string]$_.InstalledVersion;source=[string]$_.Source;update=[bool]$_.IsUpdateAvailable;comparison=$comparison} })
}
ConvertTo-Json -InputObject $rows -Compress -Depth 3
"#;
fn module_query(source:&str,term:&str,mode:&str)->Result<Vec<serde_json::Value>,String>{
    if !matches!(source,"winget"|"msstore")||!atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){
        return Err("WinGet requires a literal identifier.".into());
    }
    query_target(source,term,mode,"")
}
fn query_target(source:&str,term:&str,mode:&str,target:&str)->Result<Vec<serde_json::Value>,String>{
    let raw=runner::powershell_query(QUERY,&args(&[source,term,mode,target]))?;
    serde_json::from_str(&raw).map_err(|_|"WinGet structured query unavailable. Install the official Microsoft.WinGet.Client module manually if needed.".into())
}
pub(super) fn validate_upgrade_version(p:&PackageIdentity,installed:&str,target:&str)->Result<(),String>{
    if p.manager!="winget"||p.source!="winget"||!valid_identity(p){return Err("Invalid WinGet upgrade identity.".into());}
    let rows=query_target(&p.source,&p.id,"compare",target)?;
    validate_comparison(&rows,p,installed)
}
fn validate_comparison(rows:&[serde_json::Value],p:&PackageIdentity,installed:&str)->Result<(),String>{
    if rows.len()!=1||!rows[0]["id"].as_str().is_some_and(|id|id.eq_ignore_ascii_case(&p.id))||
        rows[0]["source"].as_str()!=Some(p.source.as_str())||rows[0]["version"].as_str()!=Some(installed)||
        rows[0]["comparison"].as_str()!=Some("Lesser"){
        return Err("The selected WinGet release is not a verified upgrade of the installed version.".into());
    }
    Ok(())
}
fn search_source(source:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    catalog_rows(source,term,"search")
}
fn catalog_rows(source:&str,term:&str,mode:&str)->Result<Vec<InstalledPackage>,String>{
    let rows=module_query(source,term,mode)?;
    if rows.len()>100{return Err("Too many WinGet results. Narrow the identifier search.".into());}
    rows.into_iter().map(|row|{
        let id=row["id"].as_str().ok_or("WinGet returned an invalid ID.")?;
        let version=row["version"].as_str().filter(|v|!v.trim().is_empty()).unwrap_or("Unknown");
        if row["source"].as_str()!=Some(source){return Err("WinGet returned an unexpected source.".into());}
        package(source,source,"unknown",id,version).ok_or("WinGet returned an invalid package.".into())
    }).collect()
}
pub(super) fn exact_candidate(p:&PackageIdentity)->Result<String,String>{
    let mut rows=catalog_rows(&p.source,&p.id,"search-exact")?.into_iter();
    let row=rows.next().ok_or("Exact WinGet package not found.")?;
    if rows.next().is_some()||!row.identity.id.eq_ignore_ascii_case(&p.id)||row.identity.manager!=p.manager||row.identity.source!=p.source{return Err("Ambiguous WinGet candidate.".into());}
    if p.manager=="winget"&&row.version.eq_ignore_ascii_case("unknown"){return Err("Exact WinGet version is unavailable.".into());}
    Ok(row.version)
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
    if p.manager!=p.source||!matches!(p.manager.as_str(),"winget"|"msstore")||!valid_identity(p){return Err("Invalid WinGet identity.".into());}
    let exported=read(exe,&p.manager)?;
    observed_export(&exported,p,||installed_row(p))
}
fn observed_export(exported:&[InstalledPackage],p:&PackageIdentity,lookup:impl FnOnce()->Result<Option<serde_json::Value>,String>)->Result<Option<String>,String>{
    let matches:Vec<_>=exported.iter().filter(|row|row.identity.manager==p.manager&&row.identity.source==p.source&&row.identity.id.eq_ignore_ascii_case(&p.id)).collect();
    if let Some(row)=matches.iter().find(|row|row.identity.scope==p.scope){
        if matches.len()!=1{return Err("WinGet package is present in multiple scopes.".into());}
        if row.version.eq_ignore_ascii_case("unknown"){return Err("WinGet installed version is unknown.".into());}
        // A scoped export can be stale or partial; confirm the same exact installed ID and version.
        let current=lookup()?.ok_or("WinGet installed state changed.")?;
        if current["version"].as_str()!=Some(row.version.as_str()){return Err("WinGet installed version is ambiguous.".into());}
        return Ok(Some(row.version.clone()));
    }
    if !matches.is_empty(){return Err("WinGet package exists in a different or unknown scope.".into());}
    // An export is partial. An exact native module query must also establish absence.
    if lookup()?.is_some(){return Err("WinGet found an installed package but could not establish its scope.".into());}
    Ok(None)
}
fn update_status(p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let row=installed_row(p)?.ok_or("WinGet installed state is unknown.")?;
    if row["version"].as_str()!=Some(installed.as_str()){return Err("WinGet installed version changed or is ambiguous.".into());}
    let update=row["update"].as_bool().ok_or("WinGet did not report update availability.")?;
    let candidate=if update{
        let candidate=exact_candidate(p)?;
        if candidate.eq_ignore_ascii_case("unknown"){None}else{Some(candidate)}
    }else{None};
    Ok(UpdateCheck{state:if update{"available"}else{"current"},installed_version:Some(installed),candidate_version:candidate})
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    let installed=observed(exe,p)?.ok_or("WinGet package is not installed.")?;
    update_status(p,installed)
}
fn check_store_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="msstore"||p.source!="msstore"{return Err("Invalid Microsoft Store identity.".into());}
    check_update(exe,p)
}
#[cfg(test)]mod store_tests{
    use super::*;
    #[test]fn exact_source_user_scope_only(){
        let p=package("msstore","msstore","user","9ABC123","1").unwrap().identity;
        assert_eq!(store_mutation_args(&p,"install").unwrap(),args(&["install","--id","9ABC123","--exact","--source","msstore","--scope","user","--disable-interactivity"]));
        assert!(store_mutation_args(&PackageIdentity{scope:"unknown".into(),..p.clone()},"update").is_err());
        assert!(store_mutation_args(&PackageIdentity{scope:"system".into(),..p.clone()},"uninstall").is_err());
        let rows=vec![InstalledPackage{identity:p.clone(),version:"1".into()}];
        assert_eq!(observed_export(&rows,&p,||Ok(Some(serde_json::json!({"version":"1"})))).unwrap(),Some("1".into()));
        assert!(observed_export(&rows,&p,||Ok(None)).is_err());
        assert!(observed_export(&[InstalledPackage{identity:PackageIdentity{scope:"unknown".into(),..p.clone()},version:"1".into()}],&p,||Ok(None)).is_err());
        assert_eq!(observed_export(&[],&p,||Ok(None)).unwrap(),None);
        assert!(observed_export(&[],&p,||Ok(Some(serde_json::json!({"version":"1"})))).is_err());
    }
}

#[cfg(test)]mod comparison_tests{
    use super::*;
    #[test]fn only_verified_newer_versions_are_upgrades(){
        let p=package("winget","winget","user","Vendor.App","1").unwrap().identity;
        let row=|comparison:&str|serde_json::json!({"id":"vendor.app","source":"winget","version":"1","comparison":comparison});
        assert!(validate_comparison(&[row("Lesser")],&p,"1").is_ok());
        for v in ["Greater","Equal","Unknown",""]{assert!(validate_comparison(&[row(v)],&p,"1").is_err());}
        assert!(validate_comparison(&[row("Lesser")],&p,"2").is_err());
        assert!(validate_comparison(&[row("Lesser"),row("Lesser")],&p,"1").is_err());
    }
}
