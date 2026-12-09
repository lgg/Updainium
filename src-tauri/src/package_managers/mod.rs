mod runner;
mod operations;
mod winget;
mod scoop;
mod chocolatey;
mod brew;
mod flatpak;
mod snap;
mod apt;
mod dnf;
mod pacman;
mod aur;
mod macports;
use serde::{Deserialize,Serialize};
use std::{path::Path,time::Duration};
use tauri::Manager;

pub const CONTRACT_VERSION:u32=1;
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq,Hash)]
#[serde(deny_unknown_fields)]
pub struct PackageIdentity{pub manager:String,pub source:String,pub scope:String,pub id:String}
#[derive(Clone,Debug,Serialize,Deserialize)]
#[serde(rename_all="camelCase")]
pub struct InstalledPackage{pub identity:PackageIdentity,pub version:String}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct ManagerInfo{pub id:&'static str,pub name:&'static str,pub available:bool,pub enabled:bool,pub inventory:bool,pub search:bool,pub contract_version:u32}
pub struct Adapter{pub id:&'static str,pub name:&'static str,pub os:&'static str,pub executables:&'static [&'static str],pub inventory:Option<fn(&Path)->Result<Vec<InstalledPackage>,String>>}
fn adapters()->Vec<Adapter>{vec![winget::ADAPTER,winget::STORE,scoop::ADAPTER,chocolatey::ADAPTER,brew::ADAPTER,flatpak::ADAPTER,snap::ADAPTER,apt::ADAPTER,dnf::ADAPTER,pacman::ADAPTER,aur::ADAPTER,macports::ADAPTER]}
fn atom(s:&str)->bool{!s.is_empty()&&s.len()<=256&&s.as_bytes()[0].is_ascii_alphanumeric()&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+:/@".contains(&b))&&!s.contains("..")&&!s.contains("://")}
pub fn valid_identity(p:&PackageIdentity)->bool{
    adapters().iter().any(|a|a.id==p.manager)&&atom(&p.source)&&atom(&p.id)&&matches!(p.scope.as_str(),"user"|"system"|"unknown")
}
pub fn package(manager:&str,source:&str,scope:&str,id:&str,version:&str)->Option<InstalledPackage>{
    let identity=PackageIdentity{manager:manager.into(),source:source.into(),scope:scope.into(),id:id.into()};
    if !valid_identity(&identity)||version.is_empty()||version.len()>256||version.chars().any(char::is_control){return None;}
    Some(InstalledPackage{identity,version:version.into()})
}
fn args(items:&[&str])->Vec<String>{items.iter().map(|s|s.to_string()).collect()}
fn query(exe:&Path,items:&[&str])->Result<String,String>{runner::run(exe,&args(items),Duration::from_secs(60))}
pub fn enabled_from_settings(dir:&Path)->Result<Vec<String>,String>{
    let Some(text)=crate::external_store::read_settings(dir)? else{return Ok(vec![])};
    let root:serde_json::Value=serde_json::from_str(&text).map_err(|_|"Invalid settings.")?;
    Ok(root["plugins"]["packageManagers"]["enabled"].as_array().into_iter().flatten().filter_map(|v|v.as_str().map(str::to_owned)).collect())
}
pub fn discover(enabled:&[String])->Vec<ManagerInfo>{
    adapters().into_iter().filter(|a|a.os==std::env::consts::OS).map(|a|ManagerInfo{id:a.id,name:a.name,available:runner::find(a.executables).is_some(),enabled:enabled.iter().any(|id|id==a.id),inventory:a.inventory.is_some(),search:a.id=="flatpak",contract_version:CONTRACT_VERSION}).collect()
}
pub fn inventory(manager:&str,enabled:&[String])->Result<Vec<InstalledPackage>,String>{
    if !enabled.iter().any(|s|s==manager){return Err("Enable this package manager on this device first.".into());}
    let adapter=adapters().into_iter().find(|a|a.id==manager&&a.os==std::env::consts::OS).ok_or("Package manager is not supported on this platform.")?;
    let list=adapter.inventory.ok_or("Reliable inventory is not implemented for this manager.")?;
    let exe=runner::find(adapter.executables).ok_or("Package manager executable is not available.")?;
    let mut result=list(&exe)?;
    if result.len()>20_000{return Err("Package inventory exceeds the limit.".into());}
    result.sort_by(|a,b|(&a.identity.source,&a.identity.scope,&a.identity.id).cmp(&(&b.identity.source,&b.identity.scope,&b.identity.id)));
    // Conflicting records must not be reduced to an arbitrary version.
    if result.windows(2).any(|p|p[0].identity==p[1].identity&&p[0].version!=p[1].version){return Err("Package inventory has conflicting identities.".into());}
    result.dedup_by(|a,b|a.identity==b.identity);
    Ok(result)
}
#[tauri::command]
pub fn package_manager_discover(app:tauri::AppHandle)->Result<Vec<ManagerInfo>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    Ok(discover(&enabled_from_settings(&dir)?))
}
#[tauri::command]
pub async fn package_manager_inventory(app:tauri::AppHandle,manager:String)->Result<Vec<InstalledPackage>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    tauri::async_runtime::spawn_blocking(move||inventory(&manager,&enabled)).await.map_err(|_|"Package inventory task failed.")?
}
#[tauri::command]
pub async fn package_manager_installed(app:tauri::AppHandle,identity:PackageIdentity)->Result<Option<String>,String>{
    if !valid_identity(&identity){return Err("Invalid package identity.".into());}
    let items=package_manager_inventory(app,identity.manager.clone()).await?;
    Ok(items.into_iter().find(|item|item.identity==identity).map(|item|item.version))
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn registry_is_unique(){let a=adapters();let ids:std::collections::HashSet<_>=a.iter().map(|a|a.id).collect();assert_eq!(ids.len(),12);assert_eq!(a.len(),12);}
    #[test]fn identifiers_reject_command_arguments_and_urls(){for id in ["-x","foo bar","x;cmd","https://u@h/x?token=secret","../foo"]{assert!(package("apt","dpkg","system",id,"1").is_none());}assert!(package("apt","dpkg","system","libc6:amd64","2:1.0").is_some());}
    #[test]fn disabled_inventory_does_not_execute(){assert!(inventory("apt",&[]).unwrap_err().contains("Enable"));}
}

pub use operations::{package_manager_plan,package_manager_apply,PackageOperations};
#[tauri::command]
pub async fn package_manager_search(app:tauri::AppHandle,manager:String,query:String)->Result<Vec<InstalledPackage>,String>{
    let dir=app.path().app_config_dir().map_err(|_|"Cannot locate settings.")?;
    let enabled=enabled_from_settings(&dir)?;
    if !enabled.iter().any(|id|id==&manager){return Err("Enable the package manager on this device first.".into());}
    if manager!="flatpak"||std::env::consts::OS!="linux"{return Err("Search is not available for this adapter.".into());}
    let query=query.trim().to_ascii_lowercase();
    if query.len()<2||query.len()>128||query.chars().any(char::is_control){return Err("Enter a search term of 2–128 bytes.".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let exe=runner::find(&["flatpak"]).ok_or("Flatpak executable is not available.")?;
        flatpak::search(&exe,&query)
    }).await.map_err(|_|"Package search task failed.")?
}
