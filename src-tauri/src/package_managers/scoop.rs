use super::*;
pub const ADAPTER:Adapter=Adapter{id:"scoop",name:"Scoop",os:"windows",executables:&["scoop.ps1"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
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

fn valid_local(p:&PackageIdentity)->bool{
    valid_identity(p)&&p.manager=="scoop"&&matches!(p.scope.as_str(),"user"|"system")&&!p.id.eq_ignore_ascii_case("scoop")&&
    p.source.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))&&
    p.id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
const SEARCH_SCRIPT:&str=r#"
param([string]$Scoop,[string]$Term)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
# Only results with a version from a locally configured bucket are trackable.
$items=@(& $Scoop search $Term 6>$null)
if ($LASTEXITCODE -ne 0) { throw 'Scoop search failed' }
$rows=@($items | Where-Object { $_.Name -and $_.Version -and $_.Source } | ForEach-Object {
  [pscustomobject]@{Name=[string]$_.Name;Version=[string]$_.Version;Source=[string]$_.Source}
})
ConvertTo-Json -InputObject $rows -Compress -Depth 3
"#;
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){return Err("Scoop requires a literal package name.".into());}
    let path=exe.to_str().ok_or("Scoop executable path is not Unicode.")?;
    // Escape the regex used by older Scoop versions. Never evaluate caller-provided regex.
    let escaped=term.replace('.',r"\.");
    let raw=runner::powershell_query(SEARCH_SCRIPT,&args(&[path,&escaped]))?;
    let rows:Vec<serde_json::Value>=serde_json::from_str(&raw).map_err(|_|"Invalid Scoop search response.")?;
    if rows.len()>500{return Err("Too many Scoop search results.".into());}
    Ok(rows.iter().filter_map(|row|{
        let name=row["Name"].as_str()?;
        if !name.to_ascii_lowercase().contains(term){return None;}
        let candidate=package("scoop",row["Source"].as_str()?,"user",name,row["Version"].as_str()?)?;
        valid_local(&candidate.identity).then_some(candidate)
    }).collect())
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !valid_local(p){return Err("Scoop requires an exact bucket package and known scope.".into());}
    let raw=query(exe,&["export"])?;
    observe_export(&raw,p)
}
fn observe_export(raw:&str,p:&PackageIdentity)->Result<Option<String>,String>{
    let root:serde_json::Value=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Scoop export JSON.")?;
    let apps=root["apps"].as_array().ok_or("Scoop export has no apps array.")?;
    let mut matched=None;
    for row in apps{
        let name=row["Name"].as_str().ok_or("Scoop export contains an invalid app.")?;
        if !name.eq_ignore_ascii_case(&p.id){continue;}
        let info=row["Info"].as_str().unwrap_or("");
        let scope=if info.contains("Global install"){"system"}else{"user"};
        if scope!=p.scope||info.contains("Install failed")||!row["Source"].as_str().is_some_and(|s|s.eq_ignore_ascii_case(&p.source))||matched.is_some(){
            return Err("Scoop package scope or bucket is ambiguous; no source switch is permitted.".into());
        }
        let version=row["Version"].as_str().filter(|v|!v.is_empty()).ok_or("Scoop installed version is unknown.")?;
        matched=Some(version.to_owned());
    }
    Ok(matched)
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !valid_local(p){return Err("Only exact scoped Scoop operations are supported.".into());}
    let target=format!("{}/{}",p.source,p.id);
    let mut result=match action{
        "install"=>args(&["install",&target]),
        "update"=>args(&["update",&p.id]),
        "uninstall"=>args(&["uninstall",&p.id]),
        _=>return Err("Unsupported Scoop action.".into())
    };
    if p.scope=="system"{result.push("--global".into());}
    Ok(result)
}
const STATUS_SCRIPT:&str=r#"
param([string]$Scoop)
$ErrorActionPreference='Stop'
$ProgressPreference='SilentlyContinue'
[Console]::OutputEncoding=[System.Text.UTF8Encoding]::new($false)
$items=@(& $Scoop status --local 6>$null)
if ($LASTEXITCODE -ne 0) { throw 'Scoop status failed' }
$rows=@($items | Where-Object { $_.Name } | ForEach-Object {
 [pscustomobject]@{Name=[string]$_.Name;Installed=[string]$_.'Installed Version';Latest=[string]$_.'Latest Version';Info=[string]$_.Info}
})
ConvertTo-Json -InputObject $rows -Compress -Depth 3
"#;
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    let installed=observed(exe,p)?.ok_or("Scoop package is not installed.")?;
    let path=exe.to_str().ok_or("Scoop executable path is not Unicode.")?;
    let raw=runner::powershell_query(STATUS_SCRIPT,&args(&[path]))?;
    let rows:Vec<serde_json::Value>=serde_json::from_str(&raw).map_err(|_|"Invalid Scoop status JSON.")?;
    let mut matches=rows.iter().filter(|row|row["Name"].as_str().is_some_and(|v|v.eq_ignore_ascii_case(&p.id)));
    let Some(row)=matches.next()else{return Ok(UpdateCheck{state:"current",installed_version:Some(installed),candidate_version:None});};
    if matches.next().is_some()||row["Installed"].as_str()!=Some(installed.as_str()){return Err("Scoop status is ambiguous.".into());}
    let candidate=row["Latest"].as_str().filter(|v|!v.is_empty()).map(str::to_owned);
    let clear=row["Info"].as_str()==Some("");
    Ok(UpdateCheck{state:if candidate.is_some()&&clear{"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
#[cfg(test)]mod native_tests{
    use super::*;
    #[test]fn exact_bucket_and_scope(){
        let p=package("scoop","main","user","foo","1").unwrap().identity;
        assert_eq!(mutation_args(&p,"install").unwrap(),args(&["install","main/foo"]));
        assert_eq!(observe_export(r#"{"apps":[{"Name":"foo","Source":"main","Version":"1"}]}"#,&p).unwrap(),Some("1".into()));
        assert!(observe_export(r#"{"apps":[{"Name":"foo","Source":"extras","Version":"1"}]}"#,&p).is_err());
        let global=r#"{"apps":[{"Name":"foo","Source":"main","Version":"1","Info":"Global install"}]}"#;
        assert!(observe_export(global,&p).is_err());
        let system=PackageIdentity{scope:"system".into(),..p.clone()};
        assert_eq!(observe_export(global,&system).unwrap(),Some("1".into()));
        assert_eq!(mutation_args(&system,"uninstall").unwrap(),args(&["uninstall","foo","--global"]));
        assert!(mutation_args(&PackageIdentity{id:"scoop".into(),..system},"uninstall").is_err());
        assert_eq!(observe_export(r#"{"apps":[]}"#,&p).unwrap(),None);
    }
}
