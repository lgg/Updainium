//! Explicit local OpenPGP verification. No key discovery, import into the user's
//! keyring, network retrieval, or trust inferred from a UID.
use super::{Report,Status,report};
use serde::Deserialize;
use std::path::Path;
const METHOD:&str="openpgp-pinned";

#[derive(Debug,Clone,PartialEq,Eq,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Rule{
    source_url:String,version:String,asset_url:String,asset_name:String,
    #[serde(deserialize_with="explicit_optional")] private_provider:Option<String>,
    #[serde(deserialize_with="explicit_optional")] published_sha256:Option<String>,
    fingerprint:String,signature_path:String,keyring_path:String,
}
// Explicit null is a reviewed absence; an omitted legacy field is not consent.
fn explicit_optional<'de,D:serde::Deserializer<'de>>(deserializer:D)->Result<Option<String>,D::Error>{
    Option::<String>::deserialize(deserializer)
}
fn fingerprint(value:&str)->bool{
    matches!(value.len(),40|64)&&value.bytes().all(|b|b.is_ascii_hexdigit())
}
fn absolute_file(value:&str)->bool{
    !value.is_empty()&&value.len()<=4096&&!value.chars().any(char::is_control)&&Path::new(value).is_absolute()
}
impl Rule{
    fn valid(&self)->bool{
        fingerprint(&self.fingerprint)&&self.private_provider.as_deref().is_none_or(|v|matches!(v,"github"|"gitlab"|"gitea"))&&self.published_sha256.as_deref().is_none_or(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit())&&v==v.to_ascii_lowercase())&&absolute_file(&self.signature_path)&&absolute_file(&self.keyring_path)&&self.signature_path!=self.keyring_path
    }
    pub(super) fn matches_source(&self,source:&str,provider:Option<&str>)->bool{self.source_url==source&&self.private_provider.as_deref()==provider}
    fn matches(&self,source:&str,provider:Option<&str>,version:&str,url:&str,name:&str,published:Option<&str>)->bool{
        self.matches_source(source,provider)&&self.version==version&&self.asset_url==url&&self.asset_name==name&&self.published_sha256.as_deref()==published
    }
}
pub(crate) fn load(config:&Path,id:&str)->Result<Option<Rule>,String>{
    #[cfg(target_os="linux")] {
        if !crate::external::valid_id(id){return Err("Invalid signature source identity.".into());}
        let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
        let root:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
        if root["version"]!=1||!root["plugins"].is_null()&&!root["plugins"].is_object(){return Err("Invalid signature catalog.".into());}
        let value=&root["plugins"]["detachedSignatures"];
        if value.is_null(){return Ok(None);}
        let map=value.as_object().ok_or("Invalid local OpenPGP policy.")?;
        let Some(value)=map.get(id)else{return Ok(None);};
        let rule:Rule=serde_json::from_value(value.clone()).map_err(|_|"Invalid local OpenPGP policy.")?;
        if !rule.valid(){return Err("Invalid local OpenPGP policy.".into());}
        Ok(Some(rule))
    }
    #[cfg(not(target_os="linux"))] {let _=(config,id);Ok(None)}
}
fn unavailable(detail:&'static str)->Report{report(Status::Unavailable,METHOD,None,detail)}

#[cfg(any(target_os="linux",test))]
fn parse(code:Option<i32>,output:&str,pin:&str)->Report{
    let mut news=0usize;let mut good=0usize;let mut valid=Vec::new();
    let mut bad=false;let mut unknown=false;let mut unsupported=false;
    for line in output.lines(){
        let Some(status)=line.strip_prefix("[GNUPG:] ")else{continue;};
        let fields:Vec<_>=status.split_ascii_whitespace().collect();
        match fields.first().copied(){
            Some("NEWSIG")=>news+=1,
            Some("GOODSIG")=>good+=1,
            Some("VALIDSIG")=>valid.push(fields),
            Some("BADSIG")=>bad=true,
            Some("REVKEYSIG"|"EXPKEYSIG"|"EXPSIG"|"KEYEXPIRED"|"SIGEXPIRED"|"KEYREVOKED"|"NO_PUBKEY")=>unknown=true,
            Some("ERRSIG"|"NODATA"|"ERROR"|"FAILURE"|"BADARMOR"|"UNEXPECTED")=>unsupported=true,
            _=>(),
        }
    }
    if bad{return report(Status::Invalid,METHOD,None,"OpenPGP reports a bad signature for the exact artifact.");}
    if unknown{return report(Status::TrustUnknown,METHOD,None,"OpenPGP key or signature trust is not established by the selected keyring.");}
    if code!=Some(0)||unsupported||news!=1||good!=1||valid.len()!=1{return unavailable("OpenPGP did not establish one complete signature.");}
    let fields=&valid[0];
    // VALIDSIG: signing fingerprint, date, timestamp, expiry, version, reserved,
    // public-key algorithm, digest algorithm, signature class, primary fingerprint.
    if fields.len()<11||!fingerprint(fields[1])||!fingerprint(fields[10])||
        !matches!(fields[8],"8"|"9"|"10"|"11"|"12"|"14")||fields[9]!="00"{
        return unavailable("A strong binary detached OpenPGP signature is required.");
    }
    let expires=fields[4].parse::<u64>().ok();
    let now=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok().map(|v|v.as_secs());
    if expires.zip(now).is_none_or(|(expires,now)|expires!=0&&expires<=now){
        return report(Status::TrustUnknown,METHOD,None,"OpenPGP signature expiry could not be accepted.");
    }
    let primary=fields[10];
    if !primary.eq_ignore_ascii_case(pin){
        return report(Status::Untrusted,METHOD,Some(primary.to_ascii_uppercase()),"Valid OpenPGP signature, but its primary fingerprint does not match the explicitly pinned publisher.");
    }
    report(Status::Trusted,METHOD,Some(primary.to_ascii_uppercase()),"Binary signature verified against the explicitly pinned primary fingerprint and selected local public keyring.")
}

#[cfg(target_os="linux")]
fn verify(rule:&Rule,artifact:&Path)->Report{
    use std::{fs,io::{Read,Write},os::unix::fs::{DirBuilderExt,OpenOptionsExt,MetadataExt},sync::atomic::{AtomicU64,Ordering},time::{Duration,Instant}};
    static NEXT:AtomicU64=AtomicU64::new(0);
    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn copy_input(raw:&str,dest:&Path,limit:u64)->Result<(),String>{
        let path=Path::new(raw);
        if fs::canonicalize(path).map_err(|_|"Selected OpenPGP file is unavailable.")?!=path{return Err("Select a canonical regular OpenPGP file.".into());}
        let input=crate::open_regular_file(path)?;
        let before=input.metadata().map_err(|_|"Could not inspect selected OpenPGP file.")?;
        if before.nlink()!=1||before.len()==0||before.len()>limit{return Err("Selected OpenPGP file is empty, linked or exceeds its size limit.".into());}
        let mut bytes=Vec::new();
        (&input).take(limit+1).read_to_end(&mut bytes).map_err(|_|"Could not read selected OpenPGP file.")?;
        let after=input.metadata().map_err(|_|"Could not recheck selected OpenPGP file.")?;
        if bytes.len() as u64!=before.len()||before.len()!=after.len()||before.modified().ok()!=after.modified().ok()||before.ctime()!=after.ctime()||before.ctime_nsec()!=after.ctime_nsec(){return Err("Selected OpenPGP file changed during review.".into());}
        let mut out=fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(dest).map_err(|_|"Could not prepare isolated OpenPGP workspace.")?;
        out.write_all(&bytes).map_err(|_|"Could not prepare isolated OpenPGP workspace.".into())
    }
    let run=||->Result<Report,String>{
        let exe=Path::new("/usr/bin/gpg");
        if !exe.is_file(){return Err("OpenPGP verifier is unavailable.".into());}
        let parent=artifact.parent().ok_or("Missing verified artifact directory.")?;
        crate::cache_permissions::tighten_private_directory(parent)?;
        let scratch=parent.join(format!(".openpgp-{}-{}-{}",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::DirBuilder::new().mode(0o700).create(&scratch).map_err(|_|"Could not prepare isolated OpenPGP workspace.")?;
        let scratch=Scratch(scratch);
        let keyring=scratch.0.join("publisher.gpg");let signature=scratch.0.join("artifact.sig");
        copy_input(&rule.keyring_path,&keyring,8*1024*1024)?;
        copy_input(&rule.signature_path,&signature,1024*1024)?;
        let text=|path:&Path|path.to_str().map(str::to_owned).ok_or("Invalid OpenPGP path.".to_owned());
        let args=vec!["--no-options".into(),"--homedir".into(),text(&scratch.0)?,"--batch".into(),"--no-tty".into(),"--no-default-keyring".into(),"--keyring".into(),text(&keyring)?,"--no-auto-key-retrieve".into(),"--auto-key-locate".into(),"clear".into(),"--no-autostart".into(),"--trust-model".into(),"always".into(),"--status-fd".into(),"1".into(),"--weak-digest".into(),"SHA1".into(),"--verify".into(),"--".into(),text(&signature)?,text(artifact)?];
        let mut command=std::process::Command::new(exe);
        command.args(args).env("LC_ALL","C").env("LANG","C").env_remove("GPG_AGENT_INFO");
        crate::strip_appdir_environment(&mut command);
        let (code,out,_)=crate::package_managers::query::run_raw_command(command,Instant::now()+Duration::from_secs(30))?;
        Ok(parse(code,&out,&rule.fingerprint))
    };
    run().unwrap_or_else(|_|unavailable("Local OpenPGP verification could not complete; check the selected files and installed verifier."))
}
pub(crate) fn inspect(rule:&Rule,source:&str,provider:Option<&str>,version:&str,url:&str,name:&str,published:Option<&str>,path:&Path)->Report{
    if !rule.matches(source,provider,version,url,name,published){return unavailable("OpenPGP policy is bound to another release asset. Review new signature files or explicitly remove the policy.");}
    #[cfg(target_os="linux")] {verify(rule,path)}
    #[cfg(not(target_os="linux"))] {let _=path;unavailable("Local OpenPGP verification is only supported on Linux.")}
}

#[cfg(test)]
mod tests{
    use super::*;
    const PIN:&str="0123456789ABCDEF0123456789ABCDEF01234567";
    const OTHER:&str="1123456789ABCDEF0123456789ABCDEF01234567";
    fn good(hash:&str,class:&str,primary:&str)->String{
        format!("[GNUPG:] NEWSIG\n[GNUPG:] GOODSIG key Publisher\n[GNUPG:] VALIDSIG {OTHER} 2026-01-01 1 0 4 0 22 {hash} {class} {primary}\n")
    }
    #[test]fn exact_binary_signature_requires_one_positive_pinned_primary(){
        let valid=good("10","00",PIN);
        assert_eq!(parse(Some(0),&valid,PIN).status,Status::Trusted);
        assert_eq!(parse(Some(0),&good("10","00",OTHER),PIN).status,Status::Untrusted);
        for bad in [good("2","00",PIN),good("10","01",PIN),format!("{valid}{valid}"),"[GNUPG:] GOODSIG key Publisher".into()]{
            assert_ne!(parse(Some(0),&bad,PIN).status,Status::Trusted);
        }
        assert_ne!(parse(Some(1),&valid,PIN).status,Status::Trusted);
        assert_eq!(parse(Some(1),"[GNUPG:] BADSIG key Publisher",PIN).status,Status::Invalid);
        assert_eq!(parse(Some(0),&format!("{valid}[GNUPG:] REVKEYSIG key Publisher"),PIN).status,Status::TrustUnknown);
    }
    #[test]fn missing_binding_fields_require_a_new_review(){
        let mut value=serde_json::json!({"sourceUrl":"https://github.com/a/b","version":"v1","assetUrl":"https://example.com/a","assetName":"a","privateProvider":null,"publishedSha256":null,"fingerprint":PIN,"signaturePath":"/tmp/a.sig","keyringPath":"/tmp/publisher.gpg"});
        assert!(serde_json::from_value::<Rule>(value.clone()).is_ok());
        value.as_object_mut().unwrap().remove("privateProvider");
        assert!(serde_json::from_value::<Rule>(value.clone()).is_err());
        value["privateProvider"]=serde_json::Value::Null;
        value.as_object_mut().unwrap().remove("publishedSha256");
        assert!(serde_json::from_value::<Rule>(value).is_err());
    }
    #[test]fn stale_asset_rule_never_grants_trust(){
        let rule=Rule{source_url:"https://github.com/a/b".into(),version:"v1".into(),asset_url:"https://example.com/a".into(),asset_name:"a".into(),private_provider:None,published_sha256:None,fingerprint:PIN.into(),signature_path:"/tmp/a.sig".into(),keyring_path:"/tmp/publisher.gpg".into()};
        assert!(rule.matches("https://github.com/a/b",None,"v1","https://example.com/a","a",None));
        assert!(!rule.matches("https://github.com/a/b",Some("github"),"v1","https://example.com/a","a",None));
        assert!(!rule.matches("https://github.com/a/b",None,"v1","https://example.com/a","a",Some(&"a".repeat(64))));
        assert_eq!(inspect(&rule,"https://github.com/a/b",None,"v2","https://example.com/a","a",None,Path::new("/tmp/a")).status,Status::Unavailable);
    }
    #[cfg(target_os="linux")]
    #[test]fn real_gnupg_verifies_disposable_fixture_and_rejects_changes(){
        use std::{fs,os::unix::fs::DirBuilderExt,path::PathBuf};
        struct Temporary(PathBuf);
        impl Drop for Temporary{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let fixture:serde_json::Value=serde_json::from_str(include_str!("../../../tests/fixtures/openpgp-detached.json")).unwrap();
        let decode=|field:&str|{let hex=fixture[field].as_str().unwrap();assert_eq!(hex.len()%2,0);(0..hex.len()).step_by(2).map(|i|u8::from_str_radix(&hex[i..i+2],16).unwrap()).collect::<Vec<_>>()};
        let root=fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("updainium-pgp-test-{}-{}",std::process::id(),crate::external_store::now_ms()));
        fs::DirBuilder::new().mode(0o700).create(&root).unwrap();let root=Temporary(root);
        let artifact=root.0.join("artifact");let sig=root.0.join("artifact.sig");let key=root.0.join("publisher.gpg");
        fs::write(&artifact,fixture["artifact"].as_str().unwrap()).unwrap();fs::write(&sig,decode("signatureHex")).unwrap();fs::write(&key,decode("publicKeyHex")).unwrap();
        let mut rule=Rule{source_url:"https://github.com/a/b".into(),version:"v1".into(),asset_url:"https://example.com/a".into(),asset_name:"a".into(),private_provider:None,published_sha256:None,fingerprint:fixture["fingerprint"].as_str().unwrap().into(),signature_path:sig.to_str().unwrap().into(),keyring_path:key.to_str().unwrap().into()};
        let result=verify(&rule,&artifact);assert_eq!(result.status,Status::Trusted,"{}",result.detail);assert_eq!(result.signer.as_deref(),Some(rule.fingerprint.as_str()));
        rule.fingerprint=OTHER.into();assert_eq!(verify(&rule,&artifact).status,Status::Untrusted);
        rule.fingerprint=fixture["fingerprint"].as_str().unwrap().into();
        fs::write(&artifact,b"changed artifact").unwrap();assert_eq!(verify(&rule,&artifact).status,Status::Invalid);
        fs::remove_file(&sig).unwrap();assert_eq!(verify(&rule,&artifact).status,Status::Unavailable);
        assert!(fs::read_dir(&root.0).unwrap().all(|entry|!entry.unwrap().file_name().to_string_lossy().starts_with(".openpgp-")));
    }
}
