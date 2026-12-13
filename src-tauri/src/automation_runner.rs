//! Closed-GUI execution. The catalog writer lease covers claim, observation,
 //! download, native transaction and persisted result. An external tick is not consent.
use crate::{automation_schedule as schedule,external::{API_VERSION,CheckScope},external_store,headless_check,portable,release_native};
use serde_json::{json,Value};
use std::path::Path;
fn result(code:u8,state:&str,rows:Vec<Value>)->(u8,Value){(code,json!({"apiVersion":API_VERSION,"state":state,"jobs":rows}))}
fn require_current(config:&Path,expected:&str)->Result<(),String>{
    if external_store::read_settings(config)?.as_deref()!=Some(expected){return Err("Catalog changed during the scheduled operation; review before retrying.".into());}
    Ok(())
}
fn save(config:&Path,root:&Value,expected:&mut String)->Result<(),String>{
    require_current(config,expected)?;
    let next=root.to_string();
    external_store::write_settings_checked(config,&next,&external_store::content_revision(expected))?;
    *expected=next;
    Ok(())
}
fn field<'a>(row:&'a Value,key:&str)->Result<&'a str,String>{row[key].as_str().filter(|s|!s.is_empty()).ok_or_else(||"Incomplete managed source binding.".into())}
fn prune_history(entries:&mut Vec<Value>)->Result<(),String>{
    if entries.len()<=200{return Ok(());}
    let mut latest=std::collections::HashMap::new();
    for (i,row) in entries.iter().enumerate(){if row["operation"]!="predownload"{if let Some(id)=row["sourceId"].as_str(){latest.insert(id.to_owned(),i);}}}
    let mut keep=std::collections::HashSet::new();
    for (i,row) in entries.iter().enumerate(){
        if row["outcome"]=="reconciliation-required"||row["sourceId"].as_str().and_then(|id|latest.get(id))==Some(&i)&&
            (row["outcome"]=="installer-opened"||row["operation"]=="self-update"&&row["outcome"]=="downloaded"){keep.insert(i);}
    }
    if keep.len()>200{return Err("Operation history is full of unresolved attempts.".into());}
    for i in (0..entries.len()).rev(){if keep.len()>=200{break;}keep.insert(i);}
    let mut index=0usize;
    entries.retain(|_|{let selected=keep.contains(&index);index+=1;selected});
    Ok(())
}
#[cfg(test)]
#[test]
fn prune_history_preserves_unresolved_installers(){
    let pending=json!({"id":"pending","sourceId":"a","operation":"install","outcome":"installer-opened"});
    let uncertain=json!({"id":"uncertain","sourceId":"b","operation":"install","outcome":"reconciliation-required"});
    let mut entries=vec![pending.clone(),uncertain.clone()];
    for i in 0..250{entries.push(json!({"id":i,"sourceId":"other","operation":"predownload","outcome":"downloaded"}));}
    prune_history(&mut entries).unwrap();
    assert_eq!(entries.len(),200);assert!(entries.contains(&pending)&&entries.contains(&uncertain));
    let mut saturated=vec![uncertain;201];assert!(prune_history(&mut saturated).is_err());assert_eq!(saturated.len(),201);
}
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
    crate::version_semantics::policy_ignored(row,now)
}
fn install(config:&Path,cache:&Path,root:&mut Value,expected_catalog:&mut String,id:&str,run_id:&str)->Result<(),String>{
    require_current(config,expected_catalog)?;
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
    let request=crate::automatic_updates::Request{id,url,directory,executable:row["portableExecutable"].as_str(),from,version,digest,asset_url,asset_name:asset,archive:&expected_path};
    crate::automatic_updates::authorize(config,&request)?;
    portable::automatic_ready(directory,id,url,from)?;
    let tokens=crate::github::ApiTokenState::default();
    let access=release_native::access(&row)?;
    let asset_result={
        // This synchronous scheduled worker owns the catalog lease for the
        // entire transfer. Use the same bounded verified cache path as the GUI,
        // with unattended-install consent (not optional GUI prefetch consent).
        let deadline=std::time::Instant::now()+crate::download_budget::configured_limit(root,true);
        let check=||crate::prefetch_deadline(deadline);
        let commit_check=||->Result<(),String>{
            check()?;
            super::os_scheduler::require_registration(config,cache)?;
            require_current(config,expected_catalog)?;
            crate::automatic_updates::authorize(config,&request)?;
            portable::automatic_ready(directory,id,url,from)?;
            check()
        };
        tauri::async_runtime::block_on(async{
            tokio::select!{
                result=crate::prefetch_verified_inner(cache,&tokens,asset_url.into(),asset.into(),digest.into(),id.into(),access,&check,&commit_check)=>result,
                _=tokio::time::sleep_until(tokio::time::Instant::from_std(deadline))=>Err("Automatic download deadline exceeded.".into())
            }
        })?
    };
    // The download may have taken minutes. Recheck both the durable catalog
    // and local registration before recording or entering a native mutation.
    super::os_scheduler::require_registration(config,cache)?;
    require_current(config,expected_catalog)?;
    let retention=root["portableRollbackRetention"].as_u64().and_then(|v|u8::try_from(v).ok());
    let budget=root["portableRollbackBudgetGiB"].as_u64().and_then(|v|u16::try_from(v).ok());
    // Persist an uncertain outcome before entering the native transaction. A crash
    // must not erase the attempt or allow the next tick to report success.
    let mut claimed=root.clone();
    let history=&mut claimed["operationHistory"];
    if history.is_null(){*history=json!([]);}
    let entries=history.as_array_mut().ok_or("Invalid operation history.")?;
    let attempt=format!("{run_id}-install");
    if entries.iter().any(|entry|entry["id"].as_str()==Some(attempt.as_str())){return Err("Duplicate installation attempt.".into());}
    let reference=history_source(&row).ok_or("Cannot bind automatic installation history to its repository.")?;
    entries.push(json!({"id":attempt,"sourceId":id,"sourceRef":reference,"operation":"update","outcome":"reconciliation-required","at":external_store::now_ms(),"from":from,"to":version}));
    prune_history(entries)?;
    crate::automatic_updates::begin_attempt(&mut claimed,&request,&attempt)?;
    save(config,&claimed,expected_catalog)?;
    *root=claimed;
    let transaction=(||->Result<(),String>{
    require_current(config,expected_catalog)?;
    let actual=portable::install_cached(config,cache,directory.into(),id.into(),url.into(),asset_result.path.clone(),version.into(),asset_result.sha256.clone(),row["portableExecutable"].as_str().map(str::to_owned),retention,None,budget,Some(from.into()),Some(attempt.clone()),Some(asset.into()),Some(asset_url.into()),Some(digest.into()),None)?;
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
        crate::automatic_updates::finish_attempt(root,&request,&attempt)?;
    }
    save(config,root,expected_catalog)?;
    transaction
}
fn execute(config:&Path,cache:&Path,root:&mut Value,expected_catalog:&mut String,authorize_due:impl Fn()->Result<(),String>)->Result<Vec<Value>,String>{
    let mut jobs=schedule::jobs(&root["plugins"]["automationJobs"])?;
    // A minute tick with no due or interrupted job is read-only. Only actual
    // recovery and claims need durable settings writes.
    if jobs.iter().any(|job|job.last_run.as_ref().is_some_and(|run|run.outcome=="running")){
        schedule::recover(&mut jobs);
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root,expected_catalog)?;
    }
    let mut results=Vec::new();
    // Bound a tick to one weekly claim, so simultaneous OS invocations cannot queue an unlimited batch.
    let now=external_store::now_ms();
    if schedule::next_due_index(&jobs,now).is_some(){
        authorize_due()?;
        require_current(config,expected_catalog)?;
        // A native registration probe can outlast the remaining grace period.
        let now=external_store::now_ms();
        let Some(index)=schedule::next_due_index(&jobs,now)else{return Ok(results);};
        let run_id=format!("os-{}-{}",std::process::id(),now);
        if !schedule::claim(&mut jobs[index],&run_id,now,false){return Ok(results);}
        let job=jobs[index].clone();
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root,expected_catalog)?;
        let bound=root["sources"].as_array().is_some_and(|rows|rows.iter().any(|row|row["id"].as_str()==Some(&job.source_id)&&row["url"].as_str()==Some(&job.url)));
        let ignored=root["sources"].as_array().and_then(|rows|rows.iter().find(|row|row["id"].as_str()==Some(&job.source_id))).is_some_and(|row|ignored(row,now));
        let outcome=if !bound{"cancelled"}else if ignored{"partial"}else{
            match headless_check::check_root(config,root,CheckScope::Id(job.source_id.clone())){
                Ok((partial,_,rows))=>{
                    save(config,root,expected_catalog)?;
                    let update=rows.first().is_some_and(|row|row["updateState"]=="update-available");
                    if job.install&&crate::automatic_updates::review_required(root,&job.source_id){"review-required"}else if partial{"partial"}else if job.install&&update{
                        if install(config,cache,root,expected_catalog,&job.source_id,&run_id).is_ok(){"completed"}else{"review-required"}
                    }else{"completed"}
                },Err(_) if job.install&&crate::automatic_updates::review_required(root,&job.source_id)=>"review-required",Err(_)=>"partial",
            }
        };
        if let Some(run)=jobs[index].last_run.as_mut(){run.outcome=outcome.into();}
        root["plugins"]["automationJobs"]=json!(jobs);save(config,root,expected_catalog)?;
        results.push(json!({"id":job.id,"sourceId":job.source_id,"outcome":outcome}));
    }
    Ok(results)
}
pub fn tick()->(u8,Value){
    if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some(){return result(4,"read-only-override",vec![]);}
    let Ok(config)=external_store::device_config_dir()else{return result(4,"catalog-location",vec![])};
    let _lease=match external_store::CatalogLease::acquire(&config){Ok(v)=>v,Err(e) if e=="Catalog writer is busy."=>return result(6,"busy",vec![]),Err(_)=>return result(4,"catalog-lease",vec![])};
    if crate::appearance::recover_pending(&config).is_err(){return result(4,"appearance-recovery",vec![]);}
    let cache=match super::os_scheduler::authorized_cache(&config){Ok(Some(v))=>v,Ok(None)=>return result(0,"disabled",vec![]),Err(_)=>return result(4,"registration-conflict",vec![])};
    let mut expected_catalog=match external_store::read_settings(&config){Ok(Some(v))=>v,_=>return result(4,"invalid-catalog",vec![])};
    let mut root:Value=match serde_json::from_str(&expected_catalog){Ok(v)=>v,Err(_)=>return result(4,"invalid-catalog",vec![])};
    if root["version"]!=1||!root["sources"].is_array()||!root["plugins"].is_object(){return result(4,"invalid-catalog",vec![]);}
    if schedule::jobs(&root["plugins"]["automationJobs"]).is_err(){return result(4,"invalid-jobs",vec![]);}
    match execute(&config,&cache,&mut root,&mut expected_catalog,||super::os_scheduler::require_registration(&config,&cache)){Ok(rows)=>result(if rows.iter().any(|v|v["outcome"]!="completed"){5}else{0},"ready",rows),Err(_)=>result(4,"execution-incomplete",vec![])}
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn idle_tick_does_not_rewrite_catalog(){
        let mut root=json!({"version":1,"sources":[],"plugins":{"automationJobs":[]}});
        let before=root.clone();
        let unavailable=std::env::temp_dir().join(format!("updainium-idle-test-{}-{}",std::process::id(),external_store::now_ms()));
        assert!(!unavailable.exists());
        let mut expected=before.to_string();
        assert!(execute(&unavailable,&unavailable,&mut root,&mut expected,||panic!("idle registration probe")).unwrap().is_empty());
        assert_eq!(root,before);
        assert!(!unavailable.exists());
    }
    #[test]fn scheduled_save_cannot_replace_an_external_catalog_change(){
        let dir=std::env::temp_dir().join(format!("updainium-scheduled-catalog-{}-{}",std::process::id(),external_store::now_ms()));
        let _lease=external_store::CatalogLease::acquire(&dir).unwrap();
        let initial=json!({"version":1,"sources":[],"plugins":{"automationJobs":[]}});
        let mut expected=initial.to_string();
        external_store::write_settings_atomic(&dir,&expected).unwrap();
        let first=json!({"version":1,"sources":[],"plugins":{"automationJobs":[],"one":true}});
        save(&dir,&first,&mut expected).unwrap();
        assert_eq!(expected,first.to_string());
        let external=json!({"version":1,"sources":[],"plugins":{"automationJobs":[],"external":true}});
        external_store::write_settings_atomic(&dir,&external.to_string()).unwrap();
        assert!(save(&dir,&initial,&mut expected).is_err());
        assert_eq!(external_store::read_settings(&dir).unwrap().as_deref(),Some(external.to_string().as_str()));
        drop(_lease);std::fs::remove_dir_all(dir).unwrap();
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
