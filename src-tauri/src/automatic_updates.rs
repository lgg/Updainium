//! Device-local unattended managed-install authorization. GUI and future headless
//! callers must pass this same gate before invoking the managed lifecycle.
use serde_json::Value;
use std::path::Path;
const BINDING_FIELDS:[&str;15]=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","updateAuthority","launchArguments","launchEnvironment"];
use crate::version_semantics::{same_major_upgrade,policy_allows,policy_ignored};
pub(crate) struct Request<'a>{pub id:&'a str,pub url:&'a str,pub directory:&'a str,pub executable:Option<&'a str>,pub from:&'a str,pub version:&'a str,pub digest:&'a str,pub asset_url:&'a str,pub asset_name:&'a str,pub archive:&'a Path}
fn pending_matches(entry:&Value,req:&Request<'_>,attempt:Option<&str>)->bool{
    match attempt{
        None=>entry.get("pendingAttempt").is_none(),
        Some(id)=>crate::external::valid_id(id)&&entry["pendingAttempt"].as_object().is_some_and(|p|p.len()==6)&&
            entry["pendingAttempt"]["id"].as_str()==Some(id)&&entry["pendingAttempt"]["from"].as_str()==Some(req.from)&&
            entry["pendingAttempt"]["to"].as_str()==Some(req.version)&&entry["pendingAttempt"]["sha256"].as_str()==Some(req.digest.to_ascii_lowercase().as_str())&&
            entry["pendingAttempt"]["assetUrl"].as_str()==Some(req.asset_url)&&entry["pendingAttempt"]["assetName"].as_str()==Some(req.asset_name),
    }
}
pub(crate) fn review_required(root:&Value,id:&str)->bool{
    crate::external::valid_id(id)&&root["plugins"]["automaticUpdates"]["apps"][id].get("pendingAttempt").is_some()
}
fn consent(root:&Value,req:&Request<'_>,attempt:Option<&str>)->Result<bool,String>{
    let refuse=||"Automatic update authorization or exact source identity is no longer valid.".to_owned();
    if root["version"]!=1||!crate::external::valid_id(req.id){return Err(refuse());}
    let rows=root["sources"].as_array().filter(|v|v.len()<=1000).ok_or_else(refuse)?;
    let mut rows=rows.iter().filter(|row|row["id"].as_str()==Some(req.id));
    let row=rows.next().ok_or_else(refuse)?;
    if rows.next().is_some(){return Err(refuse());}
    crate::tracked_authority::require(row)?;
    let config=&root["plugins"]["automaticUpdates"];
    let entry=&config["apps"][req.id];
    let binding=entry["binding"].as_object().ok_or_else(refuse)?;
    if !BINDING_FIELDS.iter().all(|key|row[*key].is_null()||row[*key].is_string())||
        req.directory.trim().is_empty()||req.url.trim().is_empty()||
        !row["trackingOnly"].is_null()&&row["trackingOnly"].as_bool()!=Some(false){return Err(refuse());}
    if !pending_matches(entry,req,attempt){return Err("Automatic update is paused for review or lacks its exact durable claim.".into());}
    if let Some(id)=attempt{
        let history=root["operationHistory"].as_array().ok_or_else(refuse)?;
        let mut matched=history.iter().filter(|row|row["id"].as_str()==Some(id));
        let row=matched.next().ok_or_else(refuse)?;
        if matched.next().is_some()||row["sourceId"].as_str()!=Some(req.id)||row["operation"]!="update"||row["outcome"]!="reconciliation-required"||row["from"].as_str()!=Some(req.from)||row["to"].as_str()!=Some(req.version){return Err(refuse());}
    }
    if config["enabled"].as_bool()!=Some(true)||!BINDING_FIELDS.iter().all(|key|binding.get(*key)==Some(&row[*key])||(matches!(*key,"updateAuthority"|"launchArguments"|"launchEnvironment")&&!binding.contains_key(*key)&&row[*key].is_null()))||
        row["url"].as_str()!=Some(req.url)||row["portableDirectory"].as_str()!=Some(req.directory)||row["portableExecutable"].as_str()!=req.executable||
        row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null()||!row["appIdentifier"].is_null()||!row["installerDirectory"].is_null()||!row["pinnedVersion"].is_null()||
        policy_ignored(row,crate::external_store::now_ms())||!row["versionExtractionPattern"].is_null()||
        (!row["releasePrerelease"].is_null()&&row["releasePrerelease"].as_bool()!=Some(false))||row["releaseCheckSucceeded"].as_bool()!=Some(true)||
        row["version"].as_str()!=Some(req.version)||row["sha256"].as_str().map(|v|v.eq_ignore_ascii_case(req.digest))!=Some(true)||
        row["verificationStatus"].as_str()==Some("failed")||row["hashVerified"].as_bool()==Some(false)||!same_major_upgrade(req.from,req.version){
        return Err(refuse());
    }
    // A cached result alone is not consent for an unattended operation.
    let now=crate::external_store::now_ms();
    if row["externalStatus"]["installedVersion"].as_str()!=Some(req.from)||row["externalStatus"]["installedCheckedAt"].as_u64().and_then(|at|now.checked_sub(at)).is_none_or(|age|age>300_000){return Err("Automatic update requires a fresh installed-version observation.".into());}
    let checked=row["checkedAt"].as_str().and_then(crate::version_semantics::timestamp_ms).ok_or_else(refuse)?;
    if checked>now||now-checked>30*60*1000{return Err("Automatic update requires a fresh release observation.".into());}
    let tag=match &row["releaseTag"]{Value::Null=>req.version,Value::String(tag) if tag==req.version=>tag.as_str(),_=>return Err(refuse())};
    if !policy_allows(row,Some(tag),false){return Err(refuse());}
    let asset=row["assetName"].as_str().ok_or_else(refuse)?;
    if asset!=req.asset_name{return Err(refuse());}
    let lower=asset.to_ascii_lowercase();
    let supported=if cfg!(windows){
        if row["assetExtension"].as_str()==Some(".exe"){req.executable.is_some()&&lower.ends_with(".exe")}else{lower.ends_with(".zip")}
    }else if cfg!(target_os="linux"){[".zip",".tar.gz",".appimage"].iter().any(|suffix|lower.ends_with(*suffix))}
    else if cfg!(target_os="macos"){lower.ends_with(".zip")||lower.ends_with(".dmg")}else{false};
    if !supported{return Err(refuse());}
    let url=row["assetUrl"].as_str().ok_or_else(refuse)?;
    if url!=req.asset_url{return Err(refuse());}
    if req.digest.len()!=64||!req.digest.bytes().all(|b|b.is_ascii_hexdigit()){return Err(refuse());}
    let digest=crate::normalize_expected_sha256(Some(req.digest.into()))?.ok_or_else(refuse)?;
    let name=crate::verified_cache_name(url,asset,&digest,Some(req.id))?;
    if req.archive.file_name().and_then(|v|v.to_str())!=Some(name.as_str()){return Err(refuse());}
    let allow=entry["allowUnsigned"].as_bool().ok_or_else(refuse)?;
    crate::automation_policy::authorize(config,req.id)?;
    Ok(allow)
}
pub(crate) fn authorize(config:&Path,request:&Request<'_>)->Result<bool,String>{
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root=serde_json::from_str::<Value>(&raw).map_err(|_|"Invalid catalog.")?;
    consent(&root,request,None)
}
pub(crate) fn authorize_install(config:&Path,request:&Request<'_>,attempt:&str)->Result<bool,String>{
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root=serde_json::from_str::<Value>(&raw).map_err(|_|"Invalid catalog.")?;
    consent(&root,request,Some(attempt))
}
pub(crate) fn begin_attempt(root:&mut Value,req:&Request<'_>,attempt:&str)->Result<(),String>{
    consent(root,req,None)?;
    if !crate::external::valid_id(attempt){return Err("Invalid automatic attempt identity.".into());}
    root["plugins"]["automaticUpdates"]["apps"][req.id]["pendingAttempt"]=serde_json::json!({"id":attempt,"from":req.from,"to":req.version,"sha256":req.digest.to_ascii_lowercase(),"assetUrl":req.asset_url,"assetName":req.asset_name});
    Ok(())
}
pub(crate) fn finish_attempt(root:&mut Value,req:&Request<'_>,attempt:&str)->Result<(),String>{
    let entry=&mut root["plugins"]["automaticUpdates"]["apps"][req.id];
    if !pending_matches(entry,req,Some(attempt)){return Err("Automatic update claim changed before completion.".into());}
    entry.as_object_mut().ok_or("Invalid automatic authorization.")?.remove("pendingAttempt");
    Ok(())
}
/// Authorize the exact transfer before network access; the install gate repeats
/// the same consent check against the actual cached artifact.
pub(crate) fn transfer_ready(config:&Path,cache:&Path,id:&str,from:&str,url:&str,name:&str,digest:&str)->Result<bool,String>{
    let row=crate::tracked_authority::source(config,id)?;
    let directory=row["portableDirectory"].as_str().ok_or("Automatic update requires a managed directory.")?;
    let repository=row["url"].as_str().ok_or("Source URL unavailable.")?;
    let version=row["version"].as_str().ok_or("Release version unavailable.")?;
    if row["assetUrl"].as_str()!=Some(url)||row["assetName"].as_str()!=Some(name){
        return Err("Automatic transfer no longer matches the reviewed release.".into());
    }
    let digest=crate::normalize_expected_sha256(Some(digest.to_owned()))?.ok_or("Published checksum required.")?;
    let archive=cache.join(crate::verified_cache_name(url,name,&digest,Some(id))?);
    let request=Request{id,url:repository,directory,executable:row["portableExecutable"].as_str(),from,version,digest:&digest,asset_url:url,asset_name:name,archive:&archive};
    authorize(config,&request)?;
    crate::portable::automatic_stopped(directory,id,repository,from)
}
pub(crate) fn authorize_transfer(config:&Path,cache:&Path,id:&str,from:&str,url:&str,name:&str,digest:&str)->Result<(),String>{
    if transfer_ready(config,cache,id,from,url,name,digest)?{Ok(())}else{Err("Automatic update deferred while the application is running.".into())}
}
pub(crate) fn require_signature(allow_unsigned:bool,report:&crate::signature::Report)->Result<(),String>{
    use crate::signature::Status;
    if report.status==Status::Trusted||allow_unsigned&&matches!(report.status,Status::Unsigned|Status::Unsupported){Ok(())}
    else{Err("Automatic update requires trusted signature or explicit authorization of a checksum-verified unsigned/unsupported artifact; review manually.".into())}
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn automatic_claim_is_required_for_mutation_and_blocks_new_transfers(){
        let digest="a".repeat(64);
        let req=Request{id:"app",url:"https://github.com/a/b",directory:"/app",executable:None,from:"1.0",version:"1.1",digest:&digest,asset_url:"https://github.com/a/b/releases/download/1.1/app.zip",asset_name:"app.zip",archive:Path::new("/cache/app.zip")};
        let entry=serde_json::json!({"binding":{},"allowUnsigned":false});
        assert!(pending_matches(&entry,&req,None));assert!(!pending_matches(&entry,&req,Some("attempt")));
        let mut pending=entry;pending["pendingAttempt"]=serde_json::json!({"id":"attempt","from":"1.0","to":"1.1","sha256":digest,"assetUrl":req.asset_url,"assetName":req.asset_name});
        assert!(!pending_matches(&pending,&req,None));assert!(pending_matches(&pending,&req,Some("attempt")));assert!(!pending_matches(&pending,&req,Some("other")));
        let mut other=pending.clone();other["pendingAttempt"]["assetUrl"]=serde_json::json!("https://example.test/other.zip");assert!(!pending_matches(&other,&req,Some("attempt")));
        other=pending.clone();other["pendingAttempt"]["assetName"]=serde_json::json!("other.zip");assert!(!pending_matches(&other,&req,Some("attempt")));
        other=pending.clone();other["pendingAttempt"].as_object_mut().unwrap().remove("assetUrl");assert!(!pending_matches(&other,&req,Some("attempt")));assert!(!pending_matches(&other,&req,None));
        pending["pendingAttempt"]["to"]=serde_json::json!("1.2");assert!(!pending_matches(&pending,&req,Some("attempt")));
        pending["pendingAttempt"]=Value::Null;assert!(!pending_matches(&pending,&req,None));
    }
    #[test]fn review_status_survives_even_when_no_new_update_is_available(){
        let root=serde_json::json!({"plugins":{"automaticUpdates":{"apps":{"app":{"pendingAttempt":null},"other":{"binding":{}}}}}});
        assert!(review_required(&root,"app"));assert!(!review_required(&root,"other"));assert!(!review_required(&root,"missing"));
    }
    #[test]fn conservative_version_gate(){
        let cases:Vec<(String,String,bool)>=serde_json::from_str(include_str!("../../tests/fixtures/numeric-version-gate.json")).unwrap();
        for (from,to,allowed) in cases{assert_eq!(same_major_upgrade(&from,&to),allowed,"{from} -> {to}");}
        assert!(same_major_upgrade("v1.2.3","1.3.0"));
        for (a,b) in [("1.2.3","2.0.0"),("1.2.3","1.2.2"),("1.2.3","1.2.3"),("1.2.3","1.3.0-beta"),("latest","1.3.0"),("01.2.3","1.3.0")]{assert!(!same_major_upgrade(a,b));}
    }
}
