//! Live native package and built-in direct-release checks without a webview or installation side effects.
use crate::{external::{CheckScope,API_VERSION,valid_id},external_store,package_managers,release_native,version_semantics};
use serde_json::{json,Value};
use std::{path::Path,time::{Duration,Instant,SystemTime},collections::HashSet};

fn response(code:u8,state:&str,reason:&str)->(u8,Value){
    (code,json!({"apiVersion":API_VERSION,"state":state,"reason":reason,"apps":[]}))
}
fn version(value:&str)->bool{external_store::public_version(value,false,false)}
fn safe_opaque_tag(value:&str)->bool{external_store::public_version(value,false,true)}
fn native_version(value:&str)->bool{external_store::public_version(value,true,false)}
// Local exact identities are not constrained by the public CLI allowlist.
// The comparison engine may decline ordering without erasing observations.
fn local_identity(value:&str)->bool{
    !value.trim().is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control)
}
fn confirmed_installed(installed:Result<Option<String>,String>,within_deadline:bool)->(bool,Option<String>){
    match installed{
        Ok(value) if within_deadline&&value.as_deref().is_none_or(local_identity)=>(true,value),
        _=>(false,None),
    }
}
fn public_direct(value:&str,opaque:bool)->bool{version(value)||opaque&&safe_opaque_tag(value)}
fn direct_public_state(state:&'static str,installed:Option<&str>,latest:&str,opaque:bool)->&'static str{
    if installed.is_some_and(|v|!public_direct(v,opaque))||!public_direct(latest,opaque){"unknown"}else{state}
}
fn blocked(row:&Value,target:&str)->bool{
    !version_semantics::policy_allows(row,Some(target),true)
}
/// The native manager is authoritative about available updates, not the
/// direct-release comparator. An absent package cannot have an observed upgrade.
fn native_state(row:&Value,installed:Option<&str>,available:Option<&str>,revision_changed:bool)->&'static str{
    match (installed,available){
        (None,None)=>"not-installed",
        (None,Some(_))=>"unknown",
        (Some(_),None)=>"up-to-date",
        (Some(current),Some(target)) if current==target&&!revision_changed=>"up-to-date",
        (Some(_),Some(target)) if blocked(row,target)||version_semantics::policy_ignored(row,external_store::now_ms())=>"unknown",
        (Some(_),Some(_))=>"update-available",
    }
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
fn plugins_may_override(directory:&Path)->bool{
    match std::fs::read_dir(directory.join("plugins")){
        Ok(mut entries)=>entries.next().is_some(),
        Err(e)=>e.kind()!=std::io::ErrorKind::NotFound,
    }
}
fn failed_direct(row:&mut Value,id:&str,reason:&str)->Value{
    row["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});
    row["releaseCheckSucceeded"]=json!(false);
    row["error"]=json!("Live release check requires review.");
    row["checkedAt"]=json!(httpdate::fmt_http_date(SystemTime::now()));
    json!({"id":id,"updateState":"unknown","reason":reason})
}
// A metadata refresh never re-hashes the cache. Retain only coherent evidence
// for the unchanged published asset; a failed check cannot be promoted by a refresh.
fn refresh_integrity_evidence(row:&mut Value,same:bool,expected:Option<&str>){
    let valid_digest=|value:&str|value.len()==64&&value.bytes().all(|b|b.is_ascii_hexdigit());
    let actual=row["downloadedSha256"].as_str();
    let status=&row["verificationStatus"];
    let failed=same&&(!matches!(&row["hashVerified"],Value::Null|Value::Bool(true))||
        !(status.is_null()||status.as_str().is_some_and(|s|matches!(s,"verified"|"pending"|"unverified"|"unavailable")))||
        (!row["downloadedSha256"].is_null()&&!actual.is_some_and(|v|valid_digest(v)&&expected.is_none_or(|e|v.eq_ignore_ascii_case(e)))));
    let verified=same&&!failed&&expected.is_some_and(|e|actual.is_some_and(|v|valid_digest(v)&&v.eq_ignore_ascii_case(e)))&&
        row["hashVerified"].as_bool()==Some(true)&&(status.is_null()||status.as_str()==Some("verified"))&&
        row["downloadPath"].as_str().is_some_and(|v|!v.trim().is_empty());
    let actual=actual.filter(|v|valid_digest(v)).map(str::to_ascii_lowercase);
    if !same||failed{
        for field in ["downloadPath","downloadedSha256","hashVerified","signatureIdentity"]{row.as_object_mut().expect("validated source").remove(field);}
        row["signatureStatus"]=json!("unavailable");
        if failed{if let Some(value)=actual{row["downloadedSha256"]=json!(value);}}
    }
    if failed{row["hashVerified"]=json!(false);}
    else if verified{row["hashVerified"]=json!(true);}
    else{row.as_object_mut().expect("validated source").remove("hashVerified");}
    row["verificationStatus"]=json!(if failed{"failed"}else if verified{"verified"}else if expected.is_some(){"pending"}else{"unavailable"});
    if row["signatureStatus"].is_null(){row["signatureStatus"]=json!("unavailable");}
}
fn direct_check(row:&mut Value,id:&str,cache:&crate::provider_http::PageCache,tokens:&crate::github::ApiTokenState,deadline:Instant,plugins:bool)->(bool,Value){
    if plugins&&row["privateProvider"].is_null(){return (true,failed_direct(row,id,"custom-provider-review"));}
    let remaining=deadline.saturating_duration_since(Instant::now());
    if remaining.is_zero(){return (true,failed_direct(row,id,"deadline"));}
    let observed=tauri::async_runtime::block_on(async{tokio::time::timeout(remaining,release_native::observe(row,cache,tokens)).await});
    let observation=match observed{
        Ok(Ok(value))=>value,_=>return (true,failed_direct(row,id,"direct-release-incomplete")),
    };
    let release_now=external_store::now_ms();
    let installed=if Instant::now()>=deadline{Err("Check deadline exceeded.".into())}else if let Some(directory)=row["portableDirectory"].as_str(){
        match row["url"].as_str(){Some(url)=>crate::portable::installed_version(directory,id,url),None=>Err("Missing repository identity.".into())}
    }else if row["installedVersionSource"].as_str()==Some("manual"){
        row["lastKnownInstalledVersion"].as_str().filter(|s|local_identity(s)).map(|s|Some(s.to_owned())).ok_or_else(||"Manual installed version is missing.".to_owned())
    }else if let Some(identifier)=row["appIdentifier"].as_str(){
        crate::get_installed_app_version_inner(identifier.to_owned(),None)
    }else{Err("Installed version is not known.".into())};
    let now=external_store::now_ms();
    let old_tag=row["releaseTag"].as_str().or(row["version"].as_str());
    let new_tag=observation.tag.as_deref().unwrap_or(&observation.version);
    let same=old_tag==Some(new_tag)&&row["assetName"].as_str()==Some(observation.name.as_str())&&row["assetUrl"].as_str()==Some(observation.url.as_str())&&row["sha256"].as_str()==observation.sha256.as_deref();
    refresh_integrity_evidence(row,same,observation.sha256.as_deref());
    row["version"]=json!(observation.version);
    row["releaseTag"]=json!(observation.tag);
    row["releaseDate"]=json!(observation.date);
    row["releasePageUrl"]=json!(observation.page);
    row["releaseNotes"]=json!(observation.notes);
    row["releasePrerelease"]=json!(observation.prerelease);
    row["assetName"]=json!(observation.name);
    row["assetUrl"]=json!(observation.url);
    row["sha256"]=json!(observation.sha256);
    for field in ["releaseTag","releaseDate","releasePageUrl","releaseNotes","releasePrerelease","sha256"]{if row[field].is_null(){row.as_object_mut().expect("validated source").remove(field);}}
    if let Some(normalized)=observation.normalized_version{row["normalizedVersion"]=json!(normalized);}else{row.as_object_mut().expect("validated source").remove("normalizedVersion");}
    row["releaseCheckSucceeded"]=json!(true);
    row["checkedAt"]=json!(httpdate::fmt_http_date(SystemTime::now()));
    row["error"]=json!("");
    if !row["privateProvider"].is_null(){row.as_object_mut().expect("validated source").remove("iconUrl");}
    let latest=row["version"].as_str().unwrap_or("");
    let tag=row["releaseTag"].as_str().unwrap_or(latest);
    let blocked=!version_semantics::policy_allows(row,Some(tag),false)||version_semantics::policy_ignored(row,now);
    let allow_opaque=row["versionExtractionPattern"].as_str().is_some_and(version_semantics::template_supported);
    let (installed_confirmed,local_installed)=confirmed_installed(installed,Instant::now()<deadline);
    let state=if !installed_confirmed||blocked||!local_identity(latest){"unknown"}else if let Some(i)=local_installed.as_deref(){
        let current=version_semantics::normalized_installed(row,i);
        let target=row["normalizedVersion"].as_str().unwrap_or(latest);
        match current.as_deref().and_then(|current|version_semantics::compare(target,current)){Some(order) if order.is_gt()=>"update-available",Some(order) if order.is_eq()=>"up-to-date",_=>"unknown"}
    }else{"not-installed"};
    let public_installed=local_installed.as_deref().filter(|v|public_direct(v,allow_opaque)).map(str::to_owned);
    let public_latest=public_direct(latest,allow_opaque).then(||latest.to_owned());
    let public_state=direct_public_state(state,local_installed.as_deref(),latest,allow_opaque);
    let local_latest=local_identity(latest).then(||latest.to_owned());
    row["externalStatus"]=json!({"installedVersion":local_installed,"latestVersion":local_latest,"releaseCheckedAt":release_now,"installedCheckedAt":if installed_confirmed{Some(now)}else{None},"releaseSucceeded":true,"updateState":state});
    (public_state=="unknown",json!({"id":id,"installedVersion":public_installed,"latestVersion":public_latest,"updateState":public_state,"checkedAt":now}))
}
fn attempt_order(row:&Value)->u64{
    // An actual attempted observation advances its position; an unattempted
    // item retains its prior position even if the global deadline expires.
    row["checkedAt"].as_str().and_then(|v|{
        chrono::DateTime::parse_from_rfc3339(v).ok().and_then(|d|u64::try_from(d.timestamp_millis()).ok())
            .or_else(||httpdate::parse_http_date(v).ok().and_then(|d|d.duration_since(std::time::UNIX_EPOCH).ok()).map(|d|d.as_millis().min(u64::MAX as u128) as u64))
    }).unwrap_or(0)
}
fn run_in(directory:&Path,scope:CheckScope)->(u8,Value){
    let _lease=match external_store::CatalogLease::acquire(directory){
        Ok(lease)=>lease,
        Err(e) if e=="Catalog writer is busy."=>return response(6,"busy","catalog-writer"),
        Err(_)=>return response(4,"error","catalog-lease"),
    };
    if crate::appearance::recover_pending(directory).is_err(){return response(4,"error","appearance-recovery");}
    let original=match external_store::read_settings(directory){
        Ok(Some(raw))=>raw,Ok(None)=>return response(0,"missing","catalog-missing"),Err(_)=>return response(4,"error","catalog-read")
    };
    let mut root:Value=match serde_json::from_str(&original){Ok(v)=>v,Err(_)=>return response(4,"error","invalid-catalog")};
    let (partial,changed,rows)=match check_root(directory,&mut root,scope){
        Ok(value)=>value,Err(reason)=>return response(4,"error",&reason),
    };
    if changed{
        if external_store::read_settings(directory).ok().flatten().as_deref()!=Some(original.as_str()){
            return response(6,"busy","catalog-changed");
        }
        if external_store::write_settings_checked(directory,&root.to_string(),&external_store::content_revision(&original)).is_err(){return response(4,"error","catalog-write");}
    }
    (if partial{5}else{0},json!({"apiVersion":API_VERSION,"state":if partial{"partial"}else{"ready"},"apps":rows}))
}
pub(crate) fn check_root(directory:&Path,root:&mut Value,scope:CheckScope)->Result<(bool,bool,Vec<Value>),String>{
    let mut selected=match select(root,&scope){Ok(v)=>v,Err(e)=>return Err(e.to_owned())};
    let source_rows=root["sources"].as_array().expect("validated sources");
    selected.sort_by_key(|&index| attempt_order(&source_rows[index]));
    let sources=root["sources"].as_array_mut().expect("validated sources");
    let duplicates=external_store::duplicate_catalog_keys(sources);
    let mut batch=package_managers::NativeCheckBatch::default();
    let cache=crate::provider_http::PageCache::default();let tokens=crate::github::ApiTokenState::default();let plugins=plugins_may_override(directory);
    let deadline=Instant::now()+Duration::from_secs(120);
    let mut rows=Vec::new();
    let mut partial=false;
    let mut changed=false;
    for index in selected{
        let id=sources[index]["id"].as_str().unwrap_or_default().to_owned();
        if Instant::now()>=deadline{
            partial=true;rows.push(json!({"id":id,"updateState":"unknown","reason":"not-attempted-deadline"}));continue;
        }
        sources[index]["checkedAt"]=json!(httpdate::fmt_http_date(SystemTime::now()));
        let identity=sources[index]["packageIdentity"].clone();
        if !crate::tracked_authority::valid_route_shape(&sources[index])||(!identity.is_null()&&!package_managers::valid_catalog_binding(&sources[index])){
            partial=true;changed=true;rows.push(failed_direct(&mut sources[index],&id,"invalid-source-binding"));continue;
        }
        let duplicate=external_store::catalog_identity_key(&sources[index]).is_some_and(|key|duplicates.contains(&key));
        if identity.is_null(){
            if duplicate{
                partial=true;changed=true;rows.push(failed_direct(&mut sources[index],&id,"duplicate-direct-identity"));continue;
            }
            let source_deadline=deadline.min(Instant::now()+Duration::from_secs(30));
            let (incomplete,status)=direct_check(&mut sources[index],&id,&cache,&tokens,source_deadline,plugins);
            partial|=incomplete;changed=true;rows.push(status);continue;
        }
        let reason=if duplicate{"duplicate-identity"}else{""};
        if !reason.is_empty(){partial=true;changed=true;sources[index]["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});sources[index]["releaseCheckSucceeded"]=json!(false);rows.push(json!({"id":id,"updateState":"unknown","reason":reason}));continue;}
        let result=batch.check(directory,&identity,deadline,sources[index]["nativeOptions"]["rpmRepository"].as_str());
        let row=&mut sources[index];
        for field in ["nativeInstalledRevision","nativeTargetRevision"]{row.as_object_mut().expect("validated source").remove(field);}
        let now=external_store::now_ms();
        let (installed,available)=match result {
            Ok((i,a)) if Instant::now()<deadline=>(i,a),
            _=>{
                partial=true;changed=true;
                row["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});
                row["releaseCheckSucceeded"]=json!(false);
                rows.push(json!({"id":id,"updateState":"unknown","reason":"native-query-incomplete"}));continue;
            }
        };
        let revision_changed=matches!((&installed.revision,&available.revision),(Some(from),Some(to)) if from!=to);
        let contradictory_revision=matches!((&installed.revision,&available.revision),(Some(from),Some(to)) if from==to)&&installed.version!=available.version;
        if contradictory_revision{
            partial=true;changed=true;
            row["externalStatus"]=json!({"updateState":"unknown","releaseSucceeded":false});
            row["releaseCheckSucceeded"]=json!(false);
            rows.push(json!({"id":id,"updateState":"unknown","reason":"native-revision-conflict"}));continue;
        }
        if let Some(value)=installed.revision{row["nativeInstalledRevision"]=json!(value);}
        if let Some(value)=available.revision{row["nativeTargetRevision"]=json!(value);}
        let installed=installed.version;
        let available=available.version;
        let latest=available.as_deref().or(installed.as_deref());
        let state=native_state(row,installed.as_deref(),available.as_deref(),revision_changed);
        let public_installed=installed.as_deref().filter(|v|native_version(v));
        let public_latest=latest.filter(|v|native_version(v));
        let public_state=if installed.is_some()&&public_installed.is_none()||latest.is_some()&&public_latest.is_none(){"unknown"}else{state};
        partial|=public_state=="unknown";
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
        // A successful observation replaces stale observation errors. An unresolved mutation remains in its independent durable operation journal/history.
        row["error"]=json!(if (installed.is_none()&&available.is_some())||installed.is_some()&&public_installed.is_none()||latest.is_some()&&public_latest.is_none(){"Native package evidence is incomplete or inconsistent."}else{""});
        row["externalStatus"]=json!({"installedVersion":installed,"latestVersion":latest,"releaseCheckedAt":now,"installedCheckedAt":now,"releaseSucceeded":true,"updateState":public_state});
        changed=true;
        rows.push(json!({"id":id,"installedVersion":public_installed,"latestVersion":public_latest,"updateState":public_state,"checkedAt":now}));
    }
    Ok((partial,changed,rows))
}
pub fn run(scope:CheckScope)->(u8,Value){
    if std::env::var_os("UPDAINIUM_CONFIG_DIR").is_some(){return response(4,"error","read-only-override");}
    match external_store::device_config_dir(){Ok(dir)=>run_in(&dir,scope),Err(_)=>response(4,"error","catalog-location")}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn oldest_attempt_is_prioritized_without_advancing_unattempted_sources(){
        let mut rows=vec![json!({"id":"a","checkedAt":"Sat, 12 Dec 2026 19:00:00 GMT"}),json!({"id":"b"}),json!({"id":"c","checkedAt":"2026-12-12T18:00:00.000Z"})];
        rows.sort_by_key(attempt_order);
        assert_eq!(rows.iter().map(|r|r["id"].as_str().unwrap()).collect::<Vec<_>>(),vec!["b","c","a"]);
        rows[0]["checkedAt"]=json!("Sat, 12 Dec 2026 20:00:00 GMT");
        rows.sort_by_key(attempt_order);
        assert_eq!(rows[0]["id"],"c");
    }
    #[test]fn selection_and_policy(){
        let root=json!({"version":1,"sources":[{"id":"a"},{"id":"b"}],"plugins":{"favorites":["b"]}});
        assert_eq!(select(&root,&CheckScope::Favorites),Ok(vec![1]));
        assert_eq!(select(&root,&CheckScope::Id("a".into())),Ok(vec![0]));
        assert!(select(&root,&CheckScope::Id("missing".into())).is_err());
        assert!(select(&json!({"version":1,"sources":[{"id":"a"},{"id":"a"}]}),&CheckScope::All).is_err());
        assert!(blocked(&json!({"skippedVersions":["2.0"]}),"2.0"));
        assert!(!version("ghp_secret"));
    }
    #[test]fn installed_projection_keeps_local_identity_and_redacts_only_public_output(){
        assert_eq!(confirmed_installed(Ok(Some("1.2.3".into())),true),(true,Some("1.2.3".into())));
        assert_eq!(confirmed_installed(Ok(None),true),(true,None));
        assert_eq!(confirmed_installed(Ok(None),false),(false,None));
        assert_eq!(confirmed_installed(Ok(Some("1.2.3".into())),false),(false,None));
        assert_eq!(confirmed_installed(Err("native unavailable".into()),true),(false,None));
        for exact in ["release/v1.2","版本 1.2","custom label","ghp_secret"]{
            assert_eq!(confirmed_installed(Ok(Some(exact.into())),true),(true,Some(exact.into())));
        }
        for invalid in ["","  ","a\n2","a\u{0080}b"]{assert_eq!(confirmed_installed(Ok(Some(invalid.into())),true),(false,None));}
        assert_eq!(direct_public_state("update-available",Some("release/v1.2"),"release/v1.3",true),"update-available");
        assert_eq!(direct_public_state("update-available",Some("release/v1.2"),"release/v1.3",false),"unknown");
        assert_eq!(direct_public_state("not-installed",Some("ghp_secret"),"v2",true),"unknown");
        assert_eq!(direct_public_state("not-installed",None,"v2",false),"not-installed");
        assert_eq!(direct_public_state("update-available",Some("v1"),"版本 2",true),"unknown");
    }
    #[test]fn native_update_evidence_is_not_guessed_or_compared_as_semver(){
        let row=json!({});
        assert_eq!(native_state(&row,None,None,false),"not-installed");
        assert_eq!(native_state(&row,Some("2"),Some("2"),true),"update-available");
        assert_eq!(native_state(&json!({"skippedVersion":"2"}),Some("2"),Some("2"),true),"unknown");
        assert_eq!(native_state(&row,Some("2"),Some("2"),false),"up-to-date");
        assert_eq!(native_state(&row,None,Some("2"),false),"unknown");
        assert_eq!(native_state(&row,Some("2:1.0-1"),Some("2:1.0-2"),false),"update-available");
        assert!(native_version("1.2.3,build42"));
        assert_eq!(native_state(&row,Some("1.0,1"),Some("1.0,2"),false),"update-available");
        assert_eq!(native_state(&json!({"ignoreIndefinitely":true}),Some("1"),Some("2"),false),"unknown");
        assert_eq!(native_state(&row,Some("2:1.0-1"),None,false),"up-to-date");
        assert_eq!(native_state(&json!({"pinnedVersion":"2:1.0-1"}),Some("2:1.0-1"),Some("2:1.0-2"),false),"unknown");
    }
    #[test]fn malformed_routes_are_rejected_before_provider_or_manager_queries(){
        let mut root=json!({"version":1,"sources":[
            {"id":"a","url":"https://github.com/a/b","trackingOnly":true,"portableDirectory":"/apps"},
            {"id":"b","url":"https://github.com/a/b","packageIdentity":{"manager":"winget","id":"Git.Git","source":"winget","scope":"user"}},
            {"id":"c","url":"https://github.com/a/b","trackingOnly":"false"}
        ]});
        let (partial,changed,rows)=check_root(Path::new("."),&mut root,CheckScope::All).unwrap();
        assert!(partial&&changed);
        assert!(rows.iter().all(|row|row["reason"]=="invalid-source-binding"));
        assert!(root["sources"].as_array().unwrap().iter().all(|row|row["releaseCheckSucceeded"]==false));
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

#[cfg(test)]
#[test]
fn cache_refresh_evidence_matches_frontend_fixture(){
    let rows:Vec<Value>=serde_json::from_str(include_str!("../../tests/fixtures/cache-refresh-evidence.json")).unwrap();
    for case in rows{
        let mut row=case["source"].clone();
        refresh_integrity_evidence(&mut row,case["same"].as_bool().unwrap(),case["expected"].as_str());
        assert_eq!(row["verificationStatus"],case["status"],"{}",case["name"]);
        assert_eq!(row["hashVerified"],case["hash"],"{}",case["name"]);
        assert_eq!(row["downloadPath"].is_string(),case["retainPath"].as_bool().unwrap(),"{}",case["name"]);
        if case["status"]=="failed"||case["same"]==false{assert_eq!(row["signatureStatus"],"unavailable");assert!(row["signatureIdentity"].is_null());}
    }
}
