//! Device-local unattended managed-install authorization. GUI and future headless
//! callers must pass this same gate before invoking the managed lifecycle.
use serde_json::Value;
use std::path::Path;
const BINDING_FIELDS:[&str;15]=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","updateAuthority","launchArguments","launchEnvironment"];
use crate::version_semantics::{same_major_upgrade,policy_allows,policy_ignored};
pub(crate) struct Request<'a>{pub id:&'a str,pub url:&'a str,pub directory:&'a str,pub executable:Option<&'a str>,pub from:&'a str,pub version:&'a str,pub digest:&'a str,pub archive:&'a Path}
fn consent(root:&Value,req:&Request<'_>)->Result<bool,String>{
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
    let lower=asset.to_ascii_lowercase();
    let supported=if cfg!(windows){
        if row["assetExtension"].as_str()==Some(".exe"){req.executable.is_some()&&lower.ends_with(".exe")}else{lower.ends_with(".zip")}
    }else if cfg!(target_os="linux"){[".zip",".tar.gz",".appimage"].iter().any(|suffix|lower.ends_with(*suffix))}
    else if cfg!(target_os="macos"){lower.ends_with(".zip")||lower.ends_with(".dmg")}else{false};
    if !supported{return Err(refuse());}
    let url=row["assetUrl"].as_str().ok_or_else(refuse)?;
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
    consent(&root,request)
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
    let request=Request{id,url:repository,directory,executable:row["portableExecutable"].as_str(),from,version,digest:&digest,archive:&archive};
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
    #[test]fn conservative_version_gate(){
        let cases:Vec<(String,String,bool)>=serde_json::from_str(include_str!("../../tests/fixtures/numeric-version-gate.json")).unwrap();
        for (from,to,allowed) in cases{assert_eq!(same_major_upgrade(&from,&to),allowed,"{from} -> {to}");}
        assert!(same_major_upgrade("v1.2.3","1.3.0"));
        for (a,b) in [("1.2.3","2.0.0"),("1.2.3","1.2.2"),("1.2.3","1.2.3"),("1.2.3","1.3.0-beta"),("latest","1.3.0"),("01.2.3","1.3.0")]{assert!(!same_major_upgrade(a,b));}
    }
}
