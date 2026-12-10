//! Closed-GUI execution. The catalog writer lease covers claim, observation,
 //! download, native transaction and persisted result. An external tick is not consent.
use crate::{automation_schedule as schedule,external::{API_VERSION,CheckScope},external_store,headless_check,portable,release_native};
use serde_json::{json,Value};
use std::path::Path;
fn result(code:u8,state:&str,rows:Vec<Value>)->(u8,Value){(code,json!({"apiVersion":API_VERSION,"state":state,"jobs":rows}))}
fn save(config:&Path,root:&Value)->Result<(),String>{external_store::write_settings_atomic(config,&root.to_string())}
fn field<'a>(row:&'a Value,key:&str)->Result<&'a str,String>{row[key].as_str().filter(|s|!s.is_empty()).ok_or_else(||"Incomplete managed source binding.".into())}
fn history_source(row:&Value)->Option<String>{
    let url=crate::external::repository_url(row["url"].as_str()?).ok()?;
    let host=url.host_str()?;
    let authority=match url.port(){Some(port)=>format!("{host}:{port}"),None=>host.to_owned()};
    let name=format!("{authority}{}",url.path().strip_suffix('/').unwrap_or(url.path()));
    let name=match row["privateProvider"].as_str(){
        Some(provider @ ("github"|"gitlab"|"gitea"))=>format!("{provider} / {name}"),
        None if row["privateProvider"].is_null()=>name,
        _=>return None,
    };
    let lower=name.to_ascii_lowercase();
    if name.is_empty()||name.encode_utf16().count()>1024||name.chars().any(|c|c.is_control())||
        ["http:","https:","ghp_","gho_","ghu_","ghs_","ghr_","github_pat_","bearer ","token=","secret=","password=","token:","secret:","password:"].iter().any(|part|lower.contains(*part)){
        return None;
    }
    Some(name)
}
fn ignored(row:&Value,now:u64)->bool{
    row["ignoreIndefinitely"].as_bool()==Some(true)||row["ignoredUntil"].as_str().and_then(crate::version_semantics::timestamp_ms).is_some_and(|until|until>now)
}
fn install(config:&Path,cache:&Path,root:&mut Value,id:&str,run_id:&str)->Result<(),String>{
    let row=root["sources"].as_array().and_then(|rows|rows.iter().find(|r|r["id"].as_str()==Some(id))).ok_or("Source disappeared.")?.clone();
    let from=field(&row["externalStatus"],"installedVersion")?;
    let version=field(&row,"version")?;
    let directory=field(&row,"portableDirectory")?;
    let url=field(&row,"url")?;
    let digest=field(&row,"sha256")?;
    let asset=field(&row,"assetName")?;
    let asset_url=field(&row,"assetUrl")?;
    if row["externalStatus"]["updateState"]!="update-available"||row["externalStatus"]["installedCheckedAt"].as_u64().is_none_or(|at|external_store::now_ms().checked_sub(at).is_none_or(|age|age>300_000)){return Err("Installed version is not freshly confirmed.".into());}
    let expected=crate::verified_cache_name(asset_url,asset,digest,Some(id))?;
    let expected_path=cache.join(expected);
    let request=crate::automatic_updates::Request{id,url,directory,executable:row["portableExecutable"].as_str(),from,version,digest,archive:&expected_path};
    crate::automatic_updates::authorize(config,&request)?;
    portable::ensure_not_current_directory(directory)?;
    let state=portable::observed_state(directory,id,url)?;
    if state.version.as_deref()!=Some(from)||state.executable.is_none()||state.running==Some(true){return Err("Installed application must be stopped and intact.".into());}
    let tokens=crate::github::ApiTokenState::default();
    let access=release_native::access(&row)?;
    let asset_result=tauri::async_runtime::block_on(async{tokio::time::timeout(std::time::Duration::from_secs(180),crate::prefetch_verified(cache,&tokens,asset_url.into(),asset.into(),digest.into(),id.into(),access)).await}).map_err(|_|"Automatic download deadline exceeded.")??;
    let retention=root["portableRollbackRetention"].as_u64().and_then(|v|u8::try_from(v).ok());
    let budget=root["portableRollbackBudgetGiB"].as_u64().and_then(|v|u16::try_from(v).ok());
    // Persist an uncertain outcome before entering the native transaction. A crash
    // must not erase the attempt or allow the next tick to report success.
    let history=&mut root["operationHistory"];
    if history.is_null(){*history=json!([]);}
    let entries=history.as_array_mut().ok_or("Invalid operation history.")?;
    let attempt=format!("{run_id}-install");
    if entries.iter().any(|entry|entry["id"].as_str()==Some(attempt.as_str())){return Err("Duplicate installation attempt.".into());}
    let reference=history_source(&row).ok_or("Cannot bind automatic installation history to its repository.")?;
    entries.push(json!({"id":attempt,"sourceId":id,"sourceRef":reference,"operation":"update","outcome":"reconciliation-required","at":external_store::now_ms(),"from":from,"to":version}));
    if entries.len()>200{entries.drain(..entries.len()-200);}
    save(config,root)?;
    let transaction=(||->Result<(),String>{
    let actual=portable::install_cached(config,cache,directory.into(),id.into(),url.into(),asset_result.path.clone(),version.into(),asset_result.sha256.clone(),row["portableExecutable"].as_str().map(str::to_owned),retention,None,budget,Some(from.into()),Some(asset.into()),Some(asset_url.into()),Some(digest.into()),false)?;
    if actual.version.as_deref()!=Some(version)||actual.executable.is_none(){return Err("Managed installation needs reconciliation.".into());}
    let readback=portable::observed_state(directory,id,url)?;
    if readback.version.as_deref()!=Some(version)||readback.executable.is_none(){return Err("Managed installation read-back failed.".into());}
    let target=root["sources"].as_array_mut().and_then(|rows|rows.iter_mut().find(|r|r["id"].as_str()==Some(id))).ok_or("Source disappeared.")?;
    target["downloadPath"]=json!(asset_result.path);target["downloadedSha256"]=json!(asset_result.sha256);
    target["hashVerified"]=json!(true);target["verificationStatus"]=json!("verified");
    target["externalStatus"]["installedVersion"]=json!(version);target["externalStatus"]["installedCheckedAt"]=json!(external_store::now_ms());target["externalStatus"]["updateState"]=json!("up-to-date");
    Ok(())
    })();
    if transaction.is_err(){
        if let Some(target)=root["sources"].as_array_mut().and_then(|rows|rows.iter_mut().find(|r|r["id"].as_str()==Some(id))){
            target["externalStatus"]["installedVersion"]=Value::Null;
            target["externalStatus"]["installedCheckedAt"]=Value::Null;
            target["externalStatus"]["updateState"]=json!("unknown");
        }
    }else if let Some(entry)=root["operationHistory"].as_array_mut().and_then(|entries|entries.iter_mut().find(|entry|entry["id"].as_str()==Some(attempt.as_str()))){
        entry["outcome"]=json!("completed");
    }
    save(config,root)?;
    transaction
}
pub(crate) fn execute(config:&Path,cache:&Path,root:&mut Value)->Result<Vec<Value>,String>{
    let mut jobs=schedule::jobs(&root["plugins"]["automationJobs"])?;
    // A minute tick with no due or interrupted job is read-only. Only actual
    // recovery and claims need durable settings writes.
    if jobs.iter().any(|job|job.last_run.as_ref().is_some_and(|run|run.outcome=="running")){
        schedule::recover(&mut jobs);
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root)?;
    }
    let mut results=Vec::new();
    // Bound a tick to one weekly claim, so simultaneous OS invocations cannot queue an unlimited batch.
    let now=external_store::now_ms();
    if let Some(index)=schedule::next_due_index(&jobs,now){
        let run_id=format!("os-{}-{}",std::process::id(),now);
        if !schedule::claim(&mut jobs[index],&run_id,now,false){return Ok(results);}
        let job=jobs[index].clone();
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root)?;
        let bound=root["sources"].as_array().is_some_and(|rows|rows.iter().any(|row|row["id"].as_str()==Some(&job.source_id)&&row["url"].as_str()==Some(&job.url)));
        let ignored=root["sources"].as_array().and_then(|rows|rows.iter().find(|row|row["id"].as_str()==Some(&job.source_id))).is_some_and(|row|ignored(row,now));
        let outcome=if !bound{"cancelled"}else if ignored{"partial"}else{
            match headless_check::check_root(config,root,CheckScope::Id(job.source_id.clone())){
                Ok((partial,_,rows))=>{
                    save(config,root)?;
                    let update=rows.first().is_some_and(|row|row["updateState"]=="update-available");
                    if job.install&&update{
                        if install(config,cache,root,&job.source_id,&run_id).is_ok(){"completed"}else{"review-required"}
                    }else if partial{"partial"}else{"completed"}
                },Err(_)=>"partial",
            }
        };
        if let Some(run)=jobs[index].last_run.as_mut(){run.outcome=outcome.into();}
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root)?;
        results.push(json!({"id":job.id,"sourceId":job.source_id,"outcome":outcome}));
    }
    Ok(results)
}
pub fn tick()->(u8,Value){
    if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some(){return result(4,"read-only-override",vec![]);}
    let Ok(config)=external_store::device_config_dir()else{return result(4,"catalog-location",vec![])};
    let _lease=match external_store::CatalogLease::acquire(&config){Ok(v)=>v,Err(e) if e=="Catalog writer is busy."=>return result(6,"busy",vec![]),Err(_)=>return result(4,"catalog-lease",vec![])};
    let cache=match super::os_scheduler::authorized_cache(&config){Ok(Some(v))=>v,Ok(None)=>return result(0,"disabled",vec![]),Err(_)=>return result(4,"registration-conflict",vec![])};
    let mut root:Value=match external_store::read_settings(&config).ok().flatten().and_then(|s|serde_json::from_str(&s).ok()){
        Some(v)=>v,None=>return result(4,"invalid-catalog",vec![]),
    };
    if root["version"]!=1||!root["sources"].is_array()||!root["plugins"].is_object(){return result(4,"invalid-catalog",vec![]);}
    match execute(&config,&cache,&mut root){Ok(rows)=>result(if rows.iter().any(|v|v["outcome"]!="completed"){5}else{0},"ready",rows),Err(_)=>result(4,"execution-incomplete",vec![])}
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn idle_tick_does_not_rewrite_catalog(){
        let mut root=json!({"version":1,"sources":[],"plugins":{"automationJobs":[]}});
        let before=root.clone();
        let unavailable=std::env::temp_dir().join(format!("updainium-idle-test-{}-{}",std::process::id(),external_store::now_ms()));
        assert!(!unavailable.exists());
        assert!(execute(&unavailable,&unavailable,&mut root).unwrap().is_empty());
        assert_eq!(root,before);
        assert!(!unavailable.exists());
    }
    #[test]fn unattended_history_is_bound_to_the_exact_repository(){
        assert_eq!(history_source(&json!({"url":"https://github.com/Owner/App/"})).as_deref(),Some("github.com/Owner/App"));
        assert_eq!(history_source(&json!({"url":"https://git.example:8443/group/app","privateProvider":"gitlab"})).as_deref(),Some("gitlab / git.example:8443/group/app"));
        for url in ["https://user:pass@git.example/a/b","https://git.example/a/b?token=secret","https://git.example/a/ghp_secret"]{
            assert!(history_source(&json!({"url":url})).is_none());
        }
    }
    #[test]fn ignored_sources_respect_indefinite_and_expiring_policy(){
        let now=crate::version_semantics::timestamp_ms("2026-12-10T00:00:00Z").unwrap();
        assert!(ignored(&json!({"ignoreIndefinitely":true}),now));
        assert!(ignored(&json!({"ignoredUntil":"2026-12-11T00:00:00Z"}),now));
        assert!(!ignored(&json!({"ignoredUntil":"2026-12-09T00:00:00Z"}),now));
        assert!(!ignored(&json!({}),now));
    }
}
