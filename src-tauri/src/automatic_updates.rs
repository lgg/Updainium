//! Device-local unattended managed-install authorization. GUI and future headless
//! callers must pass this same gate before invoking the managed lifecycle.
use serde_json::Value;
use std::path::Path;
const BINDING_FIELDS:[&str;12]=["url","portableDirectory","portableExecutable","privateProvider","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource"];
fn numeric(raw:&str)->Option<Vec<&str>>{
    let raw=raw.strip_prefix('v').or_else(||raw.strip_prefix('V')).unwrap_or(raw);
    let parts:Vec<_>=raw.split('.').collect();
    if parts.is_empty()||parts.len()>8||parts.iter().any(|text|text.is_empty()||text.len()>32||!text.bytes().all(|b|b.is_ascii_digit())||text.len()>1&&text.starts_with('0')){return None;}
    Some(parts)
}
fn compare_decimal(a:&str,b:&str)->std::cmp::Ordering{a.len().cmp(&b.len()).then_with(||a.cmp(b))}
fn compare_numeric(a:&[&str],b:&[&str])->std::cmp::Ordering{
    for i in 0..a.len().max(b.len()){
        let order=compare_decimal(a.get(i).copied().unwrap_or("0"),b.get(i).copied().unwrap_or("0"));
        if !order.is_eq(){return order;}
    }std::cmp::Ordering::Equal
}
fn same_major_upgrade(from:&str,to:&str)->bool{
    match (numeric(from),numeric(to)){(Some(a),Some(b))=>a[0]==b[0]&&compare_numeric(&b,&a).is_gt(),_=>false}
}
pub(crate) struct Request<'a>{pub id:&'a str,pub url:&'a str,pub directory:&'a str,pub executable:Option<&'a str>,pub from:&'a str,pub version:&'a str,pub digest:&'a str,pub archive:&'a Path}
fn consent(root:&Value,req:&Request<'_>)->Result<bool,String>{
    let refuse=||"Automatic update authorization or exact source identity is no longer valid.".to_owned();
    let rows=root["sources"].as_array().filter(|v|v.len()<=1000).ok_or_else(refuse)?;
    let mut rows=rows.iter().filter(|row|row["id"].as_str()==Some(req.id));
    let row=rows.next().ok_or_else(refuse)?;
    if rows.next().is_some(){return Err(refuse());}
    let config=&root["plugins"]["automaticUpdates"];
    let entry=&config["apps"][req.id];
    let binding=entry["binding"].as_object().ok_or_else(refuse)?;
    if config["enabled"].as_bool()!=Some(true)||!BINDING_FIELDS.iter().all(|key|binding.get(*key)==Some(&row[*key]))||
        row["url"].as_str()!=Some(req.url)||row["portableDirectory"].as_str()!=Some(req.directory)||row["portableExecutable"].as_str()!=req.executable||
        row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null()||!row["appIdentifier"].is_null()||!row["pinnedVersion"].is_null()||
        row["ignoreIndefinitely"].as_bool()==Some(true)||!row["ignoredUntil"].is_null()||!row["versionExtractionPattern"].is_null()||
        row["releasePrerelease"].as_bool()==Some(true)||row["releaseCheckSucceeded"].as_bool()!=Some(true)||
        row["version"].as_str()!=Some(req.version)||row["sha256"].as_str().map(|v|v.eq_ignore_ascii_case(req.digest))!=Some(true)||
        row["verificationStatus"].as_str()==Some("failed")||row["hashVerified"].as_bool()==Some(false)||!same_major_upgrade(req.from,req.version){
        return Err(refuse());
    }
    let tag=row["releaseTag"].as_str().unwrap_or(req.version);
    if row["skippedVersion"].as_str()==Some(tag)||row["skippedVersions"].as_array().is_some_and(|values|values.iter().any(|v|v.as_str()==Some(tag))){return Err(refuse());}
    let asset=row["assetName"].as_str().ok_or_else(refuse)?;
    if cfg!(windows)&&asset.to_ascii_lowercase().ends_with(".exe")&&(row["assetExtension"].as_str()!=Some(".exe")||req.executable.is_none()){return Err(refuse());}
    let url=row["assetUrl"].as_str().ok_or_else(refuse)?;
    let digest=crate::normalize_expected_sha256(Some(req.digest.into()))?.ok_or_else(refuse)?;
    let name=crate::verified_cache_name(url,asset,&digest,Some(req.id))?;
    if req.archive.file_name().and_then(|v|v.to_str())!=Some(name.as_str()){return Err(refuse());}
    entry["allowUnsigned"].as_bool().ok_or_else(refuse)
}
pub(crate) fn authorize(config:&Path,request:&Request<'_>)->Result<bool,String>{
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root=serde_json::from_str::<Value>(&raw).map_err(|_|"Invalid catalog.")?;
    consent(&root,request)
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
