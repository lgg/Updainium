//! Live native package checks without a webview or installation side effects.
use crate::{external::{CheckScope,API_VERSION,valid_id},external_store,package_managers};
use serde_json::{json,Value};
use std::{path::Path,time::{Duration,Instant,SystemTime},collections::HashSet};

fn response(code:u8,state:&str,reason:&str)->(u8,Value){
    (code,json!({"apiVersion":API_VERSION,"state":state,"reason":reason,"apps":[]}))
}
fn version(value:&str)->bool{
    !value.is_empty()&&value.len()<=128&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b".+~:_-".contains(&b))&&
        !["ghp_","gho_","ghu_","ghs_","ghr_","github_pat_"].iter().any(|p|value.to_ascii_lowercase().contains(*p))
}
fn blocked(row:&Value,target:&str)->bool{
    row["pinnedVersion"].as_str().is_some_and(|pin|pin!=target)||
    row["skippedVersion"].as_str()==Some(target)||
    row["skippedVersions"].as_array().is_some_and(|a|a.iter().any(|v|v.as_str()==Some(target)))
}
fn select(root:&Value,scope:&CheckScope)->Result<Vec<usize>,&'static str>{
    if root["version"]!=1{return Err("invalid-catalog");}
    let sources=root["sources"].as_array().ok_or("invalid-catalog")?;
    if sources.len()>1000{return Err("catalog-limit");}
    let mut ids=HashSet::new();
    if sources.iter().any(|row|!row["id"].as_str().is_some_and(|id|valid_id(id)&&ids.insert(id))){return Err("ambiguous-catalog");}
    let selected:Vec<_>=sources.iter().enumerate().filter(|(_,row)|match scope{
        CheckScope::All=>true,
        CheckScope::Id(id)=>row["id"].as_str()==Some(id.as_str()),
        CheckScope::Favorites=>root["plugins"]["favorites"].as_array().is_some_and(|a|a.iter().any(|v|v==&row["id"])),
    }).map(|(i,_)|i).collect();
    if selected.is_empty()&&matches!(scope,CheckScope::Id(_)){return Err("unknown-id");}
    Ok(selected)
}
fn run_in(directory:&Path,scope:CheckScope)->(u8,Value){
    let _lease=match external_store::CatalogLease::acquire(directory){
        Ok(lease)=>lease,
        Err(e) if e=="Catalog writer is busy."=>return response(6,"busy","catalog-writer"),
        Err(_)=>return response(4,"error","catalog-lease"),
    };
    let original=match external_store::read_settings(directory){
        Ok(Some(raw))=>raw,Ok(None)=>return response(0,"missing","catalog-missing"),Err(_)=>return response(4,"error","catalog-read")
    };
    let mut root:Value=match serde_json::from_str(&original){Ok(v)=>v,Err(_)=>return response(4,"error","invalid-catalog")};
    let selected=match select(&root,&scope){Ok(v)=>v,Err(e)=>return response(4,"error",e)};
    let sources=root["sources"].as_array_mut().expect("validated sources");
    let mut batch=package_managers::NativeCheckBatch::default();
    let deadline=Instant::now()+Duration::from_secs(120);
    let mut rows=Vec::new();
    let mut partial=false;
    let mut changed=false;
    for index in selected{
        let id=sources[index]["id"].as_str().unwrap_or_default().to_owned();
        let identity=sources[index]["packageIdentity"].clone();
        let reason=if identity.is_null(){"source-not-supported"}
            else if sources.iter().enumerate().any(|(i,s)|i!=index&&package_managers::duplicate_identity(&identity,&s["packageIdentity"])){"duplicate-identity"}
            else if Instant::now()>=deadline{"deadline"}
            else {""};
        if !reason.is_empty(){partial=true;changed=true;sources[index]["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});sources[index]["releaseCheckSucceeded"]=json!(false);rows.push(json!({"id":id,"updateState":"unknown","reason":reason}));continue;}
        let result=batch.check(directory,&identity,deadline);
        let row=&mut sources[index];
        let now=external_store::now_ms();
        let (installed,available)=match result {
            Ok((i,a)) if i.as_deref().map_or(true,version)&&a.as_deref().map_or(true,version)=>(i,a),
            _=>{
                partial=true;changed=true;
                row["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});
                row["releaseCheckSucceeded"]=json!(false);
                rows.push(json!({"id":id,"updateState":"unknown","reason":"native-query-incomplete"}));continue;
            }
        };
        let latest=available.as_deref().or(installed.as_deref());
        let state=if installed.is_none(){"not-installed"}
            else if latest==installed.as_deref(){"up-to-date"}
            else if latest.is_some_and(|v|blocked(row,v)){"unknown"}
            else{"update-available"};
        partial|=state=="unknown";
        row["version"]=json!(latest.unwrap_or_default());
        if let Some(value)=installed.as_deref(){
            row["lastKnownInstalledVersion"]=json!(value);
            row["installedVersionSource"]=json!("detected");
        }else{
            row.as_object_mut().unwrap().remove("lastKnownInstalledVersion");
            row.as_object_mut().unwrap().remove("installedVersionSource");
        }
        row.as_object_mut().unwrap().remove("releaseTag");
        row["checkedAt"]=json!(httpdate::fmt_http_date(SystemTime::now()));
        row["releaseCheckSucceeded"]=json!(true);
        row["externalStatus"]=json!({"installedVersion":installed,"latestVersion":latest,"releaseCheckedAt":now,"installedCheckedAt":now,"releaseSucceeded":true,"updateState":state});
        changed=true;
        rows.push(json!({"id":id,"installedVersion":installed,"latestVersion":latest,"updateState":state,"checkedAt":now}));
    }
    if changed{
        if external_store::read_settings(directory).ok().flatten().as_deref()!=Some(original.as_str()){
            return response(6,"busy","catalog-changed");
        }
        if external_store::write_settings_atomic(directory,&root.to_string()).is_err(){return response(4,"error","catalog-write");}
    }
    (if partial{5}else{0},json!({"apiVersion":API_VERSION,"state":if partial{"partial"}else{"ready"},"apps":rows}))
}
pub fn run(scope:CheckScope)->(u8,Value){
    if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some(){return response(4,"error","read-only-override");}
    match external_store::device_config_dir(){Ok(dir)=>run_in(&dir,scope),Err(_)=>response(4,"error","catalog-location")}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn selection_and_policy(){
        let root=json!({"version":1,"sources":[{"id":"a"},{"id":"b"}],"plugins":{"favorites":["b"]}});
        assert_eq!(select(&root,&CheckScope::Favorites),Ok(vec![1]));
        assert_eq!(select(&root,&CheckScope::Id("a".into())),Ok(vec![0]));
        assert!(select(&root,&CheckScope::Id("missing".into())).is_err());
        assert!(select(&json!({"version":1,"sources":[{"id":"a"},{"id":"a"}]}),&CheckScope::All).is_err());
        assert!(blocked(&json!({"skippedVersions":["2.0"]}),"2.0"));
        assert!(!version("ghp_secret"));
    }
    #[test]fn writer_lease_is_exclusive_and_released(){
        let path=std::env::temp_dir().join(format!("updainium-writer-{}-{}",std::process::id(),external_store::now_ms()));
        let lease=external_store::CatalogLease::acquire(&path).unwrap();
        assert_eq!(run_in(&path,CheckScope::All).0,6);
        drop(lease);
        assert_eq!(run_in(&path,CheckScope::All).0,0);
        std::fs::remove_dir_all(path).unwrap();
    }
}
