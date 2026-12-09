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
    let mut result=args(&[cmd,"--id",&p.id,"--exact","--source","winget","--scope",scope,"--disable-interactivity"]);
    if action=="install"{result.push("--no-upgrade".into());}
    Ok(result)
}
fn store_mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !valid_identity(p)||p.manager!="msstore"||p.source!="msstore"||p.scope!="user"||
        p.id.len()<3||!p.id.bytes().all(|b|b.is_ascii_alphanumeric()){
        return Err("Microsoft Store actions require an exact Store product ID and explicit user scope.".into());
    }
    let cmd=match action{"install"=>"install","update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported Microsoft Store action.".into())};
    // Agreements and account authentication are never silently accepted or substituted.
    let mut result=args(&[cmd,"--id",&p.id,"--exact","--source","msstore","--scope","user","--disable-interactivity"]);
    if action=="install"{result.push("--no-upgrade".into());}
    Ok(result)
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
    let raw=runner::powershell7_query(QUERY,&args(&[source,term,mode,target]))?;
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
const NO_APPLICATIONS:i32=0x8A150014u32 as i32;
fn probe(exe:&Path,id:&str,source:Option<&str>,scope:Option<&str>)->Result<bool,String>{
    let mut command=args(&["list","--id",id,"--exact","--disable-interactivity"]);
    if let Some(source)=source{command.extend(args(&["--source",source]));}
    if let Some(scope)=scope{command.extend(args(&["--scope",scope]));}
    let (code,output)=runner::run_status(exe,&command,Duration::from_secs(60),&[0,NO_APPLICATIONS])?;
    probe_result(code,&output,id)
}
fn probe_result(code:i32,output:&str,id:&str)->Result<bool,String>{
    if code==NO_APPLICATIONS{return Ok(false);}
    if code!=0||!output.lines().any(|line|line.split_whitespace().any(|part|part.eq_ignore_ascii_case(id))){
        return Err("WinGet did not return an exact installed package row.".into());
    }
    Ok(true)
}
fn verify_scope(requested:&str,user:bool,machine:bool)->Result<(),String>{
    match (requested,user,machine){
        ("user",true,false)|("system",false,true)=>Ok(()),
        _=>Err("WinGet installation scope is different, unknown or ambiguous.".into())
    }
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if p.manager!=p.source||!matches!(p.manager.as_str(),"winget"|"msstore")||!valid_identity(p){return Err("Invalid WinGet identity.".into());}
    let Some(row)=installed_row(p)? else{
        // A missing catalog correlation alone is not proof of absence.
        if probe(exe,&p.id,None,None)?{return Err("An installed package matches this ID but its selected source could not be established.".into());}
        return Ok(None);
    };
    let id=row["id"].as_str().ok_or("WinGet installed package ID is unavailable.")?;
    let version=row["version"].as_str().filter(|v|!v.is_empty()&&!v.eq_ignore_ascii_case("unknown")&&v.len()<=256&&!v.chars().any(char::is_control)).ok_or("WinGet installed version is unknown.")?;
    if p.scope!="unknown"{
        let user=probe(exe,id,Some(&p.source),Some("user"))?;
        let machine=probe(exe,id,Some(&p.source),Some("machine"))?;
        verify_scope(&p.scope,user,machine)?;
    }
    Ok(Some(version.to_owned()))
}
pub(super) fn verified_scope(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if p.scope!="unknown"||p.manager!=p.source||!matches!(p.manager.as_str(),"winget"|"msstore"){return Err("Scope resolution requires an unknown-scope WinGet record.".into());}
    let row=installed_row(p)?.ok_or("WinGet installed identity is unavailable.")?;
    let id=row["id"].as_str().ok_or("WinGet installed ID is unavailable.")?;
    let user=probe(exe,id,Some(&p.source),Some("user"))?;
    let machine=probe(exe,id,Some(&p.source),Some("machine"))?;
    Ok(match (user,machine){(true,false)=>Some("user".into()),(false,true)=>Some("system".into()),_=>None})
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
        assert_eq!(store_mutation_args(&p,"install").unwrap(),args(&["install","--id","9ABC123","--exact","--source","msstore","--scope","user","--disable-interactivity","--no-upgrade"]));
        assert!(store_mutation_args(&PackageIdentity{scope:"unknown".into(),..p.clone()},"update").is_err());
        assert!(store_mutation_args(&PackageIdentity{scope:"system".into(),..p},"uninstall").is_err());
    }
    #[test]fn exact_scope_probes_do_not_guess_from_export(){
        assert_eq!(probe_result(NO_APPLICATIONS,"No package","Vendor.App").unwrap(),false);
        assert!(probe_result(0,"Example Vendor.App 1.2 winget","Vendor.App").unwrap());
        assert!(probe_result(0,"Vendor.App.Other","Vendor.App").is_err());
        assert!(probe_result(1,"Vendor.App","Vendor.App").is_err());
        assert!(verify_scope("user",true,false).is_ok());
        assert!(verify_scope("system",false,true).is_ok());
        assert!(verify_scope("user",true,true).is_err());
        assert!(verify_scope("user",false,false).is_err());
        assert!(verify_scope("system",true,false).is_err());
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
