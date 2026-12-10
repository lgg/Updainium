//! Native signature evidence for explicitly selected artifacts. Checksums and
//! signer trust are separate claims; missing tools/unsupported formats are never trusted.
use serde::Serialize;
use std::path::Path;
mod detached;
pub(crate) use detached::Rule as DetachedRule;
#[cfg(any(windows,target_os="macos",target_os="linux"))]
use std::time::{Duration,Instant};

#[derive(Debug,Clone,Copy,PartialEq,Eq,Serialize)]
#[serde(rename_all="kebab-case")]
pub enum Status { Trusted, Untrusted, TrustUnknown, Unsigned, Unsupported, Unavailable, Invalid }

#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Report {
    pub status: Status,
    pub method: &'static str,
    pub signer: Option<String>,
    pub detail: &'static str,
}

fn report(status:Status,method:&'static str,signer:Option<String>,detail:&'static str)->Report {
    Report{status,method,signer,detail}
}
fn unsupported()->Report {
    report(Status::Unsupported,"none",None,"No supported native signature verifier for this artifact format.")
}
fn clean_label(text:&str)->Option<String>{
    let value=text.trim();
    (!value.is_empty()&&value.len()<=512&&!value.chars().any(char::is_control)).then(||value.to_owned())
}

#[cfg(any(windows,test))]
fn authenticode_result(raw:&str)->Report {
    const METHOD:&str="authenticode";
    let Ok(value)=serde_json::from_str::<serde_json::Value>(raw) else {
        return report(Status::Unavailable,METHOD,None,"Windows did not return valid signature evidence.");
    };
    let signer=value["signer"].as_str().and_then(clean_label);
    let (status,detail)=match value["status"].as_str(){
        Some("Valid") if signer.is_some() => (Status::Trusted,"Windows accepted the Authenticode signature and certificate trust."),
        Some("HashMismatch") => (Status::Invalid,"Windows reported a signature hash mismatch."),
        Some("NotSigned") => (Status::Unsigned,"Windows reported no Authenticode signature."),
        Some("NotTrusted") => (Status::TrustUnknown,"Windows did not trust the signature; cryptographic validity is not confirmed."),
        Some("NotSupportedFileFormat") => (Status::Unsupported,"Windows does not support signature verification for this format."),
        _ => (Status::Unavailable,"Windows could not establish signature validity or trust."),
    };
    report(status,METHOD,signer,detail)
}

#[cfg(windows)]
fn native(path:&Path)->Report {
    use std::{path::PathBuf,process::Command,os::windows::process::CommandExt};
    const METHOD:&str="authenticode";
    let name=path.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(name.as_str(),"exe"|"msi"|"dll"|"msix"|"appx"|"msixbundle"|"appxbundle"){return unsupported();}
    let unavailable=||report(Status::Unavailable,METHOD,None,"Windows signature verification could not complete.");
    let Some(root)=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()) else {return unavailable();};
    let ps=root.join(r"System32\WindowsPowerShell\v1.0");
    let Some(path)=path.to_str().map(|s|s.strip_prefix(r"\\?\").unwrap_or(s)) else{return unavailable();};
    // The artifact path is an environment value, never interpolated into script syntax.
    let mut command=Command::new(ps.join("powershell.exe"));
    command.args(["-NoLogo","-NoProfile","-NonInteractive","-Command",
        r#"$ErrorActionPreference='Stop'; [Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false); $s=Microsoft.PowerShell.Security\Get-AuthenticodeSignature -LiteralPath $env:UPDAINIUM_SIGNATURE_PATH; $subject=$null; if($s.SignerCertificate){$subject=$s.SignerCertificate.Subject}; ConvertTo-Json -Compress -InputObject @{status=[string]$s.Status;signer=$subject}"#])
        .env("UPDAINIUM_SIGNATURE_PATH",path).env("PSModulePath",ps.join("Modules")).creation_flags(0x08000000);
    match crate::package_managers::query::run_raw_command(command,Instant::now()+Duration::from_secs(30)){
        Ok((Some(0),out,_))=>authenticode_result(&out),
        _=>unavailable()
    }
}

#[cfg(any(target_os="macos",test))]
fn mac_failure(output:&str)->Status{
    let output=output.to_ascii_lowercase();
    if output.contains("code object is not signed at all"){Status::Unsigned}
    else if ["a sealed resource is missing or invalid","code or signature modified","invalid signature","invalid resource directory","main executable failed strict validation"].iter().any(|message|output.contains(*message)){Status::Invalid}
    else{Status::Unavailable}
}
#[cfg(any(target_os="macos",test))]
fn mac_signer(output:&str)->Option<String>{
    output.lines().find_map(|line|line.strip_prefix("Authority=").and_then(clean_label))
}
// pkgutil validates the installer package itself, not just an app extracted
// from it. Its certificate result and Gatekeeper assessment are independent.
#[cfg(any(target_os="macos",test))]
fn pkg_result(code:Option<i32>,output:&str,assessment:Option<i32>)->Report{
    const METHOD:&str="pkgutil-gatekeeper";
    let unavailable=||report(Status::Unavailable,METHOD,None,"macOS did not establish package signature evidence.");
    let mut lines=output.lines();
    let Some(header)=lines.next()else{return unavailable();};
    if !header.starts_with("Package \"")||!header.ends_with("\":"){return unavailable();}
    let Some(status)=lines.next().and_then(|line|line.trim().strip_prefix("Status: "))else{return unavailable();};
    let mut chain=false;
    let mut signer=None;
    for line in lines{
        let text=line.trim();
        if text=="Certificate Chain:"{chain=true;continue;}
        if chain{
            signer=text.strip_prefix("1. ").and_then(clean_label);
            break;
        }
    }
    match status{
        "no signature"=>report(Status::Unsigned,METHOD,None,"macOS reports no installer package signature."),
        "invalid signature"|"signature is invalid"|"signature verification failed"=>report(Status::Invalid,METHOD,None,"macOS reports invalid installer package signature evidence."),
        "signed by untrusted certificate"|"signed by a certificate that has since expired"=>report(Status::TrustUnknown,METHOD,signer,"macOS did not establish current certificate trust for this package."),
        "signed by a certificate trusted by Mac OS X"|"signed by a certificate trusted by macOS"|"signed by a developer certificate issued by Apple for distribution"|"signed Apple Software" if code==Some(0)=>{
            match assessment{
                Some(0) if signer.is_some()=>report(Status::Trusted,METHOD,signer,"Package signature verified and Gatekeeper accepted installation."),
                Some(3)=>report(Status::Untrusted,METHOD,signer,"Package signature verified, but Gatekeeper rejected installation."),
                _=>report(Status::TrustUnknown,METHOD,signer,"Package signature verified, but publisher identity or Gatekeeper acceptance is not established."),
            }
        },
        _=>unavailable(),
    }
}
#[cfg(target_os="macos")]
fn pkg_native(path:&Path)->Report{
    const METHOD:&str="pkgutil-gatekeeper";
    let unavailable=||report(Status::Unavailable,METHOD,None,"macOS package signature verification could not complete.");
    if crate::check_regular_file(path).is_err(){return unavailable();}
    let Some(path)=path.to_str()else{return unavailable();};
    let deadline=Instant::now()+Duration::from_secs(30);
    let Ok((code,out,_))=crate::package_managers::query::run_raw(Path::new("/usr/sbin/pkgutil"),&["--check-signature".into(),path.into()],deadline)else{return unavailable();};
    let preliminary=pkg_result(code,&out,None);
    if preliminary.status!=Status::TrustUnknown||code!=Some(0){return preliminary;}
    let assessment=crate::package_managers::query::run_raw(Path::new("/usr/sbin/spctl"),&["--assess".into(),"--type".into(),"install".into(),path.into()],deadline).ok().and_then(|(code,_,_)|code);
    pkg_result(code,&out,assessment)
}
#[cfg(target_os="macos")]
fn native(path:&Path)->Report{
    const METHOD:&str="codesign-gatekeeper";
    let extension=path.extension().and_then(|s|s.to_str()).unwrap_or("").to_ascii_lowercase();
    if extension=="pkg"{return pkg_native(path);}
    if !matches!(extension.as_str(),"app"|"dmg"){return unsupported();}
    let unavailable=||report(Status::Unavailable,METHOD,None,"macOS signature verification could not complete.");
    let Some(path)=path.to_str() else{return unavailable();};
    let deadline=Instant::now()+Duration::from_secs(30);
    let run=|exe:&str,args:Vec<String>|crate::package_managers::query::run_raw(Path::new(exe),&args,deadline);
    let Ok((code,out,err))=run("/usr/bin/codesign",vec!["--verify".into(),"--strict".into(),"--deep".into(),path.into()]) else{return unavailable();};
    if code!=Some(0){
        let status=mac_failure(&format!("{out}\n{err}").replace(path,""));
        return report(status,METHOD,None,match status{
            Status::Unsigned=>"macOS reports that the code object is unsigned.",
            Status::Invalid=>"macOS reports that the signature or sealed contents are invalid.",
            _=>"macOS could not establish signature validity.",
        });
    }
    let signer=run("/usr/bin/codesign",vec!["--display".into(),"--verbose=4".into(),path.into()])
        .ok().filter(|(code,_,_)|*code==Some(0)).and_then(|(_,out,err)|mac_signer(&format!("{out}\n{err}")));
    let mut args=vec!["--assess".into(),"--type".into(),if extension=="dmg"{"open".into()}else{"execute".into()}];
    if extension=="dmg"{args.extend(["--context".into(),"context:primary-signature".into()]);}
    args.push(path.into());
    match run("/usr/sbin/spctl",args){
        Ok((Some(0),_,_)) if signer.is_some()=>report(Status::Trusted,METHOD,signer,"Code signature is valid and Gatekeeper accepted it."),
        Ok((Some(3),_,_))=>report(Status::Untrusted,METHOD,signer,"Code signature is valid, but Gatekeeper rejected this artifact."),
        _=>report(Status::TrustUnknown,METHOD,signer,"Code signature verified, but publisher trust or Gatekeeper assessment was not established."),
    }
}

#[cfg(any(target_os="linux",test))]
fn rpm_result(code:Option<i32>,output:&str)->Report{
    const METHOD:&str="rpmkeys";
    let mut signature=false;
    let mut valid=false;
    let mut unknown=false;
    let mut digest=false;
    let mut digest_unknown=false;
    let mut key_id=None;
    for line in output.lines().filter(|line|line.starts_with(char::is_whitespace)){
        let Some((kind,status))=line.trim().rsplit_once(':') else{continue;};
        let lower=kind.to_ascii_lowercase();
        let sig=lower.contains("signature")&&lower.contains("key id");
        let hash=lower.contains("digest");
        if !sig&&!hash{continue;}
        let status=status.trim();
        if status=="BAD" || (hash && status=="NOT OK") {
            return report(Status::Invalid,METHOD,None,"RPM reported an invalid package digest or signature.");
        }
        if sig {
            signature=true;
            if status=="OK"{
                valid=true;
                if let Some((_,id))=lower.rsplit_once("key id "){
                    if matches!(id.len(),8|16|40|64)&&id.bytes().all(|b|b.is_ascii_hexdigit()){
                        key_id=Some(format!("RPM key ID {}",id.to_ascii_uppercase()));
                    }
                }
            }else{unknown=true;}
        }
        if hash {if status=="OK"{digest=true;}else{digest_unknown=true;}}
    }
    if signature&&unknown{return report(Status::TrustUnknown,METHOD,None,"RPM signature trust was not established by the local key database.");}
    if code==Some(0)&&signature&&valid&&digest&&!digest_unknown{return report(Status::Trusted,METHOD,key_id,"RPM verified the signature using its local trusted key database.");}
    // No positive signature evidence is not proof of an unsigned package.
    report(Status::Unavailable,METHOD,None,"RPM did not establish complete signature and digest evidence.")
}
#[cfg(target_os="linux")]
fn native(path:&Path)->Report{
    if !path.extension().and_then(|s|s.to_str()).is_some_and(|s|s.eq_ignore_ascii_case("rpm")){return unsupported();}
    let unavailable=||report(Status::Unavailable,"rpmkeys",None,"Local RPM signature verification is unavailable.");
    let Some(path)=path.to_str() else{return unavailable();};
    let Some(exe)=["/usr/bin/rpmkeys","/bin/rpmkeys"].iter().map(|p|Path::new(*p)).find(|p|p.is_file()) else{return unavailable();};
    match crate::package_managers::query::run_raw(exe,&["--checksig".into(),"--verbose".into(),path.into()],Instant::now()+Duration::from_secs(30)){
        Ok((code,out,err))=>rpm_result(code,&format!("{out}\n{err}")),
        _=>unavailable()
    }
}
#[cfg(not(any(windows,target_os="macos",target_os="linux")))]
fn native(_path:&Path)->Report{unsupported()}

pub fn inspect(path:&Path)->Report{
    if !path.is_absolute()||path.to_str().is_none_or(|value|value.chars().any(char::is_control)){return report(Status::Unavailable,"none",None,"An absolute local artifact path without control characters is required.");}
    native(path)
}
/// Read the optional exact local policy once, verify the artifact, and recheck
/// the persisted policy before a caller enters an installation mutation.
pub(crate) fn inspect_release(config:&Path,id:&str,source:&str,version:&str,url:&str,name:&str,published:Option<&str>,path:&Path)->Result<(Report,Option<DetachedRule>),String>{
    let rule=detached::load(config,id)?;
    let native=inspect(path);
    let evidence=if native.status==Status::Invalid{native}else if let Some(rule)=&rule{
        let before=crate::tracked_authority::catalog_source(config,id)?;
        let provider=before["privateProvider"].as_str();
        let evidence=detached::inspect(rule,source,provider,version,url,name,published,path);
        let after=crate::tracked_authority::catalog_source(config,id)?;
        if before["url"]!=after["url"]||before["privateProvider"]!=after["privateProvider"]{return Err("Signature source changed during verification.".into());}
        evidence
    }else{native};
    if detached::load(config,id)?!=rule{return Err("Local OpenPGP policy changed during verification.".into());}
    Ok((evidence,rule))
}
pub(crate) fn require_same_policy(config:&Path,id:&str,rule:&Option<DetachedRule>)->Result<(),String>{
    if &detached::load(config,id)?!=rule{return Err("Local OpenPGP policy changed during verification.".into());}
    if let Some(rule)=rule{
        let row=crate::tracked_authority::catalog_source(config,id)?;
        if !rule.matches_source(row["url"].as_str().unwrap_or(""),row["privateProvider"].as_str()){return Err("Local OpenPGP source binding changed.".into());}
    }
    Ok(())
}
pub(crate) fn require_release(config:&Path,id:&str,source:&str,version:&str,url:&str,name:&str,published:Option<&str>,path:&Path)->Result<(Report,Option<DetachedRule>),String>{
    let (evidence,rule)=inspect_release(config,id,source,version,url,name,published,path)?;
    if evidence.status==Status::Invalid||rule.is_some()&&evidence.status!=Status::Trusted{
        return Err(format!("Release signature verification blocked installation: {}",evidence.detail));
    }
    Ok((evidence,rule))
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct InstalledReport{pub version:String,pub scope:&'static str,pub report:Report}

pub(crate) fn inspect_installed_target(path:&Path)->Result<Report,String>{
    #[cfg(windows)] {
        let _handle=crate::open_regular_file(path)?;
        return Ok(inspect(path));
    }
    #[cfg(target_os="macos")] {
        // Bundle identity is established independently of signature validity.
        crate::installed_inventory::bundle_evidence(path)?;
        return Ok(inspect(path));
    }
    #[cfg(not(any(windows,target_os="macos")))] {
        crate::check_regular_file(path)?;
        Ok(unsupported())
    }
}
pub(crate) fn inspect_catalog_installation(dir:&Path,id:&str)->Result<InstalledReport,String>{
    if id.is_empty()||id.len()>256||id.chars().any(char::is_control){return Err("Invalid application ID.".into());}
    let raw=crate::external_store::read_settings(dir)?.ok_or("Catalog unavailable.")?;
    let value:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    let rows=value["sources"].as_array().filter(|v|v.len()<=1000).ok_or("Invalid catalog.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or("Application is not tracked.")?;
    if matched.next().is_some(){return Err("Application ID is ambiguous.".into());}
    if row["trackingOnly"].as_bool()==Some(true){return Err("Tracking-only source has no reviewed installation identity.".into());}
    if !row["packageIdentity"].is_null(){
        return Err("Installed package-manager signature evidence is not available; package database metadata is not publisher-signature proof.".into());
    }
    if let Some(directory)=row["portableDirectory"].as_str(){
        let url=row["url"].as_str().ok_or("Managed source URL unavailable.")?;
        return crate::portable::installed_signature(directory,id,url);
    }
    #[cfg(any(windows,target_os="macos"))] {
        let identity=row["appIdentifier"].as_str().ok_or("No exact native installation identity.")?;
        let (path,version)=crate::installed_inventory::exact_signature_target(identity)?;
        let report=inspect_installed_target(&path)?;
        let (after_path,after_version)=crate::installed_inventory::exact_signature_target(identity)?;
        if path!=after_path||version!=after_version{return Err("Native installation changed during signature review.".into());}
        return Ok(InstalledReport{version,scope:if cfg!(target_os="macos"){"bundle"}else{"registered-executable"},report});
    }
    #[cfg(not(any(windows,target_os="macos")))]
    Err("No supported signature verifier for this installed application identity.".into())
}
#[tauri::command]
pub async fn verify_installed_signature(app:tauri::AppHandle,source_id:String)->Result<InstalledReport,String>{
    use tauri::Manager;
    let directory=app.path().app_config_dir().map_err(|_|"Configuration unavailable.")?;
    tauri::async_runtime::spawn_blocking(move||inspect_catalog_installation(&directory,&source_id))
        .await.map_err(|_|"Installed signature worker failed.".to_owned())?
}
pub fn require_not_invalid(path:&Path)->Result<(),String>{
    let evidence=inspect(path);
    if evidence.status==Status::Invalid{return Err(format!("Native signature verification failed: {}",evidence.detail));}
    Ok(())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn authenticode_does_not_conflate_unsigned_untrusted_and_invalid(){
        for (raw,expected) in [
            (r#"{"status":"Valid","signer":"CN=Publisher"}"#,Status::Trusted),
            (r#"{"status":"Valid","signer":null}"#,Status::Unavailable),
            (r#"{"status":"NotSigned"}"#,Status::Unsigned),
            (r#"{"status":"HashMismatch"}"#,Status::Invalid),
            (r#"{"status":"NotTrusted","signer":"CN=Publisher"}"#,Status::TrustUnknown),
            (r#"{"status":"UnknownError"}"#,Status::Unavailable),
            (r#"{"status":"NotSupportedFileFormat"}"#,Status::Unsupported)
        ]{assert_eq!(authenticode_result(raw).status,expected);}
    }
    #[test]fn mac_signature_failures_are_conservative(){
        assert_eq!(mac_failure("code object is not signed at all"),Status::Unsigned);
        assert_eq!(mac_failure("a sealed resource is missing or invalid"),Status::Invalid);
        assert_eq!(mac_failure("permission denied"),Status::Unavailable);
        assert_eq!(mac_signer("Authority=Developer ID Application: Example"),Some("Developer ID Application: Example".into()));
    }
    #[test]fn mac_package_signature_requires_positive_and_independent_evidence(){
        let signed="Package \"app.pkg\":\n   Status: signed by a developer certificate issued by Apple for distribution\n   Signed with a trusted timestamp on: 2026-01-01\n   Certificate Chain:\n    1. Developer ID Installer: Example\n    2. Apple CA";
        let result=pkg_result(Some(0),signed,Some(0));
        assert_eq!(result.status,Status::Trusted);assert_eq!(result.signer.as_deref(),Some("Developer ID Installer: Example"));
        assert_eq!(pkg_result(Some(0),signed,Some(3)).status,Status::Untrusted);
        assert_eq!(pkg_result(Some(0),signed,None).status,Status::TrustUnknown);
        assert_eq!(pkg_result(Some(1),signed,Some(0)).status,Status::Unavailable);
        assert_eq!(pkg_result(Some(1),"Package \"app.pkg\":\n   Status: no signature",None).status,Status::Unsigned);
        assert_eq!(pkg_result(Some(1),"Package \"app.pkg\":\n   Status: invalid signature",Some(0)).status,Status::Invalid);
        assert_eq!(pkg_result(Some(0),"Package \"app.pkg\":\n   Status: signed by untrusted certificate",Some(0)).status,Status::TrustUnknown);
        assert_ne!(pkg_result(Some(0),"Package \"app.pkg\":\n   Status: signed Apple Software",Some(0)).status,Status::Trusted);
        assert_eq!(pkg_result(Some(0),"error\nStatus: signed Apple Software\nCertificate Chain:\n1. Fake",Some(0)).status,Status::Unavailable);
    }
    #[test]fn rpm_requires_positive_signature_and_digest_evidence(){
        let signed="    Header V4 RSA/SHA256 Signature, key ID 1234abcd: OK\n    Payload SHA256 digest: OK";
        assert_eq!(rpm_result(Some(0),signed).signer.as_deref(),Some("RPM key ID 1234ABCD"));
        assert_ne!(rpm_result(Some(0),&format!("{signed}\n    Header SHA256 digest: UNKNOWN")).status,Status::Trusted);
        assert_eq!(rpm_result(Some(0),signed).status,Status::Trusted);
        assert_eq!(rpm_result(Some(0),"    Payload SHA256 digest: OK").status,Status::Unavailable);
        assert_eq!(rpm_result(Some(1),"    Header V4 RSA/SHA256 Signature, key ID 1234: NOKEY").status,Status::TrustUnknown);
        assert_eq!(rpm_result(Some(1),"    Payload SHA256 digest: BAD").status,Status::Invalid);
        assert_eq!(rpm_result(Some(1),signed).status,Status::Unavailable);
    }
}
