//! Device-local execution constraints shared by GUI and OS scheduler.
use chrono::{Local,Timelike};
use serde_json::Value;

#[derive(Clone,Copy,Debug,PartialEq,Eq)]
enum Mode{Discovery,Window,Manual}
#[derive(Clone,Copy,Debug,PartialEq,Eq)]
struct Policy{mode:Mode,start:u16,end:u16,require_ac:bool}
impl Default for Policy{
    fn default()->Self{Self{mode:Mode::Discovery,start:22*60,end:6*60,require_ac:false}}
}
fn minutes(value:&Value)->Option<u16>{
    let s=value.as_str()?.as_bytes();
    if s.len()!=5||s[2]!=b':'||![s[0],s[1],s[3],s[4]].iter().all(u8::is_ascii_digit){return None;}
    let hour=u16::from(s[0]-b'0')*10+u16::from(s[1]-b'0');
    let minute=u16::from(s[3]-b'0')*10+u16::from(s[4]-b'0');
    (hour<24&&minute<60).then_some(hour*60+minute)
}
fn apply(policy:&mut Policy,raw:Option<&Value>)->Option<()>{
    let Some(raw)=raw else{return Some(())};
    for (key,value) in raw.as_object()?{
        match key.as_str(){
            "mode"=>policy.mode=match value.as_str()?{"on-discovery"=>Mode::Discovery,"window"=>Mode::Window,"manual"=>Mode::Manual,_=>return None},
            "windowStart"=>policy.start=minutes(value)?,
            "windowEnd"=>policy.end=minutes(value)?,
            "requireAc"=>policy.require_ac=value.as_bool()?,
            _=>return None
        }
    }
    (policy.mode!=Mode::Window||policy.start!=policy.end).then_some(())
}
fn effective(raw:&Value,id:&str)->Option<Policy>{
    if !crate::external::valid_id(id){return None;}
    let cfg=raw.as_object()?;
    let mut policy=Policy::default();
    apply(&mut policy,cfg.get("policy"))?;
    if let Some(apps)=cfg.get("appPolicies"){apply(&mut policy,apps.as_object()?.get(id))?;}
    Some(policy)
}
fn time_allowed(policy:Policy,minute:u16)->bool{
    minute<1440&&match policy.mode{
        Mode::Manual=>false,Mode::Discovery=>true,
        Mode::Window if policy.start<policy.end=>minute>=policy.start&&minute<policy.end,
        Mode::Window if policy.start>policy.end=>minute>=policy.start||minute<policy.end,
        Mode::Window=>false
    }
}
fn enforce(policy:Policy,minute:u16,ac:Option<bool>)->Result<(),String>{
    if !time_allowed(policy,minute){return Err("Automatic update is outside its permitted installation window or is manual-only.".into());}
    if policy.require_ac&&ac!=Some(true){return Err("Automatic update requires confirmed external power.".into());}
    Ok(())
}
#[cfg(windows)]
fn power_status()->Option<bool>{
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus,SYSTEM_POWER_STATUS};
    let mut status:SYSTEM_POWER_STATUS=unsafe{std::mem::zeroed()};
    if unsafe{GetSystemPowerStatus(&mut status)}==0{return None;}
    match status.ACLineStatus{0=>Some(false),1=>Some(true),_=>None}
}
#[cfg(any(target_os="macos",test))]
fn parse_pmset(output:&str)->Option<bool>{
    match output.lines().next()?.trim(){"Now drawing from 'AC Power'"=>Some(true),"Now drawing from 'Battery Power'"=>Some(false),_=>None}
}
#[cfg(target_os="macos")]
fn power_status()->Option<bool>{
    let output=crate::package_managers::process::run(std::path::Path::new("/usr/bin/pmset"),&["-g".into(),"batt".into()],std::time::Instant::now()+std::time::Duration::from_secs(3),false,None).ok()?;
    parse_pmset(&output)
}
#[cfg(target_os="linux")]
fn power_status()->Option<bool>{
    use std::{fs,io::Read,path::Path};
    fn field(path:&Path)->Option<String>{
        let mut value=String::new();
        fs::File::open(path).ok()?.take(129).read_to_string(&mut value).ok()?;
        (value.len()<=128).then(||value.trim().to_owned())
    }
    let mut offline=false;
    for (i,entry) in fs::read_dir("/sys/class/power_supply").ok()?.enumerate(){
        if i>=128{return None;}
        let path=entry.ok()?.path();
        let kind=field(&path.join("type"))?;
        let scope=field(&path.join("scope"));
        if scope.as_deref()==Some("Device"){continue;}
        if kind!="Mains"&&!(scope.as_deref()==Some("System")&&matches!(kind.as_str(),"USB"|"USB_C"|"USB_PD"|"USB_PD_DRP")){continue;}
        match field(&path.join("online")).as_deref(){Some("1")=>return Some(true),Some("0")=>offline=true,_=>return None}
    }
    offline.then_some(false)
}
#[cfg(not(any(windows,target_os="macos",target_os="linux")))]
fn power_status()->Option<bool>{None}
pub(crate) fn authorize(raw:&Value,id:&str)->Result<(),String>{
    let policy=effective(raw,id).ok_or("Invalid automatic update policy.")?;
    let now=Local::now();
    let minute=(now.hour()*60+now.minute()) as u16;
    if !time_allowed(policy,minute){return enforce(policy,minute,None);}
    let ac=if policy.require_ac{power_status()}else{None};
    // Recheck local time after a potentially slow native power probe.
    let now=Local::now();
    enforce(policy,(now.hour()*60+now.minute()) as u16,ac)
}
#[tauri::command]
pub(crate) async fn check_automatic_constraints(app:tauri::AppHandle,source_id:String)->Result<(),String>{
    use tauri::Manager;
    let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
    tauri::async_runtime::spawn_blocking(move||{
        let root:Value=serde_json::from_str(&crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?).map_err(|_|"Invalid catalog.")?;
        let automatic=&root["plugins"]["automaticUpdates"];
        if root["version"]!=1||automatic["enabled"]!=true{return Err("Automatic updates are disabled.".into());}
        authorize(automatic,&source_id)?;
        let row=crate::tracked_authority::source(&config,&source_id)?;
        let directory=row["portableDirectory"].as_str().ok_or("Automatic update requires a managed directory.")?;
        let url=row["url"].as_str().ok_or("Source URL unavailable.")?;
        let from=row["externalStatus"]["installedVersion"].as_str().ok_or("Installed version unavailable.")?;
        crate::portable::automatic_ready(directory,&source_id,url,from)
    }).await.map_err(|e|e.to_string())?
}
#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn window_and_power_constraints(){
        let p=effective(&json!({"policy":{"mode":"window","requireAc":true}}),"app").unwrap();
        for minute in [1320,1439,0,359]{assert!(enforce(p,minute,Some(true)).is_ok());}
        for minute in [360,719,1319]{assert!(enforce(p,minute,Some(true)).is_err());}
        for ac in [None,Some(false)]{assert!(enforce(p,0,ac).is_err());}
        let local=effective(&json!({"policy":{"mode":"manual","requireAc":true},"appPolicies":{"app":{"mode":"window","windowStart":"08:00","windowEnd":"09:00","requireAc":false}}}),"app").unwrap();
        assert!(enforce(local,480,None).is_ok());assert!(enforce(local,540,None).is_err());
    }
    #[test]fn malformed_policy_cannot_authorize(){
        for value in [json!({"policy":null}),json!({"policy":{"mode":"other"}}),json!({"policy":{"windowStart":"24:00"}}),json!({"policy":{"mode":"window","windowStart":"06:00"}}),json!({"appPolicies":{"app":null}}),json!({"appPolicies":[]}),json!({"policy":{"requireAc":"true"}})]{
            assert!(effective(&value,"app").is_none(),"{value}");
        }
        assert!(effective(&json!({}),"app").is_some());
        assert!(!time_allowed(effective(&json!({"policy":{"mode":"manual"}}),"app").unwrap(),0));
    }
    #[test]fn pmset_exact_power_source(){
        assert_eq!(parse_pmset("Now drawing from 'AC Power'\n -InternalBattery"),Some(true));
        assert_eq!(parse_pmset("Now drawing from 'Battery Power'"),Some(false));
        assert_eq!(parse_pmset("Unknown AC Power"),None);
    }
}
