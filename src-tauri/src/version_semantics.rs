//! Direct release numeric and prerelease precedence. Native package-manager
//! versions retain their own update evidence and are not passed through this comparator.
use std::cmp::Ordering;
use std::sync::OnceLock;
use regex::Regex;
fn numeric(raw:&str,strict:bool)->Option<Vec<&str>>{
    let raw=raw.strip_prefix('v').or_else(||raw.strip_prefix('V')).unwrap_or(raw);
    let parts:Vec<_>=raw.split('.').collect();
    if parts.is_empty()||parts.len()>8||parts.iter().any(|text|text.is_empty()||text.len()>32||!text.bytes().all(|b|b.is_ascii_digit())||strict&&text.len()>1&&text.starts_with('0')){return None;}
    Some(parts.into_iter().map(|text|{let v=text.trim_start_matches('0');if v.is_empty(){"0"}else{v}}).collect())
}
fn decimal(a:&str,b:&str)->Ordering{
    let trim=|s:&str|s.trim_start_matches('0').len();
    trim(a).cmp(&trim(b)).then_with(||a.trim_start_matches('0').cmp(b.trim_start_matches('0')))
}
fn core(a:&[&str],b:&[&str])->Ordering{
    for i in 0..a.len().max(b.len()){
        let order=decimal(a.get(i).copied().unwrap_or("0"),b.get(i).copied().unwrap_or("0"));
        if !order.is_eq(){return order;}
    }Ordering::Equal
}
pub(crate) fn same_major_upgrade(from:&str,to:&str)->bool{
    match (numeric(from,true),numeric(to,true)){(Some(a),Some(b))=>a[0]==b[0]&&core(&b,&a).is_gt(),_=>false}
}
fn parse(raw:&str)->Option<(Vec<&str>,Option<&str>)>{
    static RE:OnceLock<Regex>=OnceLock::new();
    if !valid_policy_identity(raw){return None;}
    let raw=raw.trim();if raw.len()>512{return None;}
    let re=RE.get_or_init(||Regex::new(r"\A([vV]?[0-9]{1,32}(?:\.[0-9]{1,32}){0,7})(?:-([0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*))?(?:\+[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z").expect("fixed version pattern"));
    let c=re.captures(raw)?;
    Some((numeric(c.get(1)?.as_str(),false)?,c.get(2).map(|v|v.as_str())))
}
fn prerelease(a:&str,b:&str)->Ordering{
    let mut a=a.split('.');let mut b=b.split('.');
    loop{match (a.next(),b.next()){
        (None,None)=>return Ordering::Equal,(None,Some(_))=>return Ordering::Less,(Some(_),None)=>return Ordering::Greater,
        (Some(a),Some(b))=>{
            let an=a.bytes().all(|v|v.is_ascii_digit());let bn=b.bytes().all(|v|v.is_ascii_digit());
            let order=match (an,bn){(true,true)=>decimal(a,b),(true,false)=>Ordering::Less,(false,true)=>Ordering::Greater,_=>a.cmp(b)};
            if !order.is_eq(){return order;}
        }
    }}
}
pub(crate) fn comparable(raw:&str)->bool{parse(raw).is_some()}
/// The two built-in templates share their exact pattern text with the GUI.
/// Native execution deliberately supports only this reviewed ASCII subset.
/// Arbitrary RE2JS patterns still use the GUI engine.
fn templates()->&'static Vec<regex::Regex>{
    static PATTERNS:OnceLock<Vec<regex::Regex>>=OnceLock::new();
    PATTERNS.get_or_init(||{
        let rows:serde_json::Value=serde_json::from_str(include_str!("../../src/lib/extractionTemplates.json")).expect("built-in extraction templates");
        rows.as_array().expect("template array").iter().map(|row|{
            regex::RegexBuilder::new(row["pattern"].as_str().expect("template pattern")).unicode(false).case_insensitive(true).size_limit(1024*1024).build().expect("fixed extraction pattern")
        }).collect()
    })
}
pub(crate) fn template_supported(pattern:&str)->bool{
    templates().iter().any(|re|re.as_str()==pattern.trim())
}
pub(crate) fn template_extract(pattern:&str,input:&str)->Option<String>{
    if !input.is_ascii()||input.len()>1024{return None;}
    let re=templates().iter().find(|re|re.as_str()==pattern.trim())?;
    let value=re.captures(input)?.get(1)?.as_str();
    comparable(value).then(||value.to_owned())
}
pub(crate) fn normalized_installed(source:&serde_json::Value,installed:&str)->Option<String>{
    let Some(pattern)=source["versionExtractionPattern"].as_str() else{return comparable(installed).then(||installed.to_owned());};
    if !template_supported(pattern){return None;}
    let tag=source["releaseTag"].as_str().or(source["version"].as_str());
    if tag==Some(installed){
        if let Some(value)=source["normalizedVersion"].as_str().filter(|v|comparable(v)){return Some(value.to_owned());}
    }
    let kind=source["versionExtractionSource"].as_str().unwrap_or("tag");
    let known=&source["installedNormalization"];
    if known["tag"].as_str()==Some(installed)&&known["pattern"].as_str()==Some(pattern)&&known["source"].as_str()==Some(kind){
        if let Some(value)=known["version"].as_str().filter(|v|comparable(v)){return Some(value.to_owned());}
    }
    if kind=="tag"{if let Some(value)=template_extract(pattern,installed){return Some(value);}}
    comparable(installed).then(||installed.to_owned())
}
pub(crate) fn compare(a:&str,b:&str)->Option<Ordering>{
    let (ac,ap)=parse(a)?;let (bc,bp)=parse(b)?;
    let order=core(&ac,&bc);if !order.is_eq(){return Some(order);}
    Some(match (ap,bp){
        (None,None)=>Ordering::Equal,(None,Some(_))=>Ordering::Greater,(Some(_),None)=>Ordering::Less,
        (Some(ap),Some(bp))=>prerelease(ap,bp),
    })
}
pub(crate) fn equivalent(a:&str,b:&str)->bool{
    valid_policy_identity(a)&&valid_policy_identity(b)&&compare(a,b).map_or_else(||a.trim()==b.trim(),|order|order.is_eq())
}
/// Exact tags/native versions remain distinct; only the legacy direct single
/// skip field used display-version equivalence. Malformed persisted policy
/// cannot authorize a mutation or a confirmed update offer.
fn valid_policy_identity(value:&str)->bool{
    !value.trim().is_empty()&&value.len()<=1024&&!value.chars().any(char::is_control)
}
pub(crate) fn policy_allows(row:&serde_json::Value,target:Option<&str>,native:bool)->bool{
    if !row.is_object()||target.is_some_and(|tag|!valid_policy_identity(tag)){return false;}
    let pin=match &row["pinnedVersion"]{
        serde_json::Value::Null=>None,
        serde_json::Value::String(value) if valid_policy_identity(value)=>Some(value.as_str()),
        _=>return false,
    };
    if pin.is_some()&&pin!=target{return false;}
    let legacy=match &row["skippedVersion"]{
        serde_json::Value::Null=>None,
        serde_json::Value::String(value) if value.is_empty()=>None,
        serde_json::Value::String(value) if valid_policy_identity(value)=>Some(value.as_str()),
        _=>return false,
    };
    if let Some(skip)=legacy{
        if target.is_none_or(|tag|if native{skip==tag}else{equivalent(skip,tag)}){return false;}
    }
    let mut seen=std::collections::HashSet::new();
    match &row["skippedVersions"]{
        serde_json::Value::Null=>true,
        serde_json::Value::Array(values) if values.len()<=1000=>values.iter().all(|value|{
            value.as_str().is_some_and(|skip|valid_policy_identity(skip)&&seen.insert(skip)&&target.is_some_and(|tag|tag!=skip))
        }),
        _=>false,
    }
}
/// An invalid ignore policy also suppresses unattended effects until repaired.
pub(crate) fn policy_ignored(row:&serde_json::Value,now:u64)->bool{
    match row["ignoreIndefinitely"].as_bool(){
        Some(true)=>return true,
        Some(false)=>(),
        None if row["ignoreIndefinitely"].is_null()=>(),
        None=>return true,
    }
    !row["ignoredUntil"].is_null()&&row["ignoredUntil"].as_str().and_then(timestamp_ms).is_none_or(|until|until>now)
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn exact_version_policy_is_shared_and_fails_closed(){
        use serde_json::json;
        assert!(policy_allows(&json!({}),None,true));
        assert!(policy_allows(&json!({"skippedVersions":[]}),None,true));
        assert!(!policy_allows(&json!({"skippedVersions":["v1"]}),None,true));
        assert!(!policy_allows(&json!({"pinnedVersion":"v1"}),Some("1"),false));
        assert!(policy_allows(&json!({"skippedVersions":["v1"]}),Some("1"),false));
        assert!(!policy_allows(&json!({"skippedVersion":"v1"}),Some("1"),false));
        assert!(policy_allows(&json!({"skippedVersion":"v1"}),Some("1"),true));
        assert!(!policy_allows(&json!({"skippedVersions":["2:1.0-3"]}),Some("2:1.0-3"),true));
        assert!(policy_allows(&json!({"skippedVersions":["2:1.0-3"]}),Some("2:1.0-4"),true));
        for row in [json!({"pinnedVersion":1}),json!({"pinnedVersion":""}),json!({"skippedVersions":"v1"}),json!({"skippedVersions":["x","x"]}),json!({"skippedVersions":[null]}),json!({"skippedVersion":false})]{
            assert!(!policy_allows(&row,Some("v1"),false),"{row}");
        }
        let now=timestamp_ms("2026-12-10T00:00:00Z").unwrap();
        assert!(!policy_ignored(&json!({}),now));
        assert!(policy_ignored(&json!({"ignoreIndefinitely":"false"}),now));
        assert!(policy_ignored(&json!({"ignoredUntil":"invalid"}),now));
        assert!(!policy_ignored(&json!({"ignoredUntil":"2026-12-09"}),now));
        assert!(policy_ignored(&json!({"ignoredUntil":"2026-12-11"}),now));
    }
    #[test]fn shared_extraction_template_fixtures(){
        let templates:serde_json::Value=serde_json::from_str(include_str!("../../src/lib/extractionTemplates.json")).unwrap();
        let fixtures:serde_json::Value=serde_json::from_str(include_str!("../../tests/fixtures/extraction-template-parity.json")).unwrap();
        for row in fixtures.as_array().unwrap(){
            let pattern=templates.as_array().unwrap().iter().find(|v|v["id"]==row["template"]).unwrap()["pattern"].as_str().unwrap();
            assert_eq!(template_extract(pattern,row["input"].as_str().unwrap()).as_deref(),row["expected"].as_str());
        }
        let pattern=templates[1]["pattern"].as_str().unwrap();
        let source=serde_json::json!({"version":"build-new","versionExtractionPattern":pattern,"versionExtractionSource":"asset","normalizedVersion":"4.0.0.9","installedNormalization":{"tag":"build-old","version":"4.0.0.8","pattern":pattern,"source":"asset"}});
        assert_eq!(normalized_installed(&source,"build-old").as_deref(),Some("4.0.0.8"));
        assert_eq!(normalized_installed(&source,"unknown"),None);
        assert_eq!(normalized_installed(&source,"build-new").as_deref(),Some("4.0.0.9"));
        assert!(template_extract(pattern,"版本1.2").is_none());
        let numeric=serde_json::json!({"version":"2026.4.3","normalizedVersion":"4.3","versionExtractionPattern":pattern,"versionExtractionSource":"asset","installedNormalization":{"tag":"2026.4.2","version":"4.2","pattern":pattern,"source":"asset"}});
        assert_eq!(normalized_installed(&numeric,"2026.4.2").as_deref(),Some("4.2"));
        assert_eq!(normalized_installed(&numeric,"2026.4.3").as_deref(),Some("4.3"));
    }
    #[test]fn shared_prerelease_precedence_is_independent_of_channel_eligibility(){
        let cases:Vec<(String,String,i8)>=serde_json::from_str(include_str!("../../tests/fixtures/prerelease-precedence.json")).unwrap();
        for (a,b,order) in cases{
            let expected=match order{-1=>Ordering::Less,0=>Ordering::Equal,1=>Ordering::Greater,_=>panic!("invalid fixture")};
            assert_eq!(compare(&a,&b),Some(expected),"{a} vs {b}");
            assert_eq!(compare(&b,&a),Some(expected.reverse()),"{b} vs {a}");
        }
    }
    #[test]fn numeric_precision_and_unknown(){
        assert_eq!(compare("4.0.0.8","4.0.0.9"),Some(Ordering::Less));
        assert_eq!(compare("V7","7.0.0.0"),Some(Ordering::Equal));
        assert_eq!(compare("1.9007199254740992","1.9007199254740993"),Some(Ordering::Less));
        assert_eq!(compare("build-123","build-124"),None);
        assert!(equivalent("nightly","nightly"));
        for malformed in ["1.2\n","1.2\u{85}","1.2\0"]{
            assert!(!comparable(malformed));
            assert!(!equivalent(malformed,"1.2"));
            assert!(!equivalent(malformed,malformed));
        }
        assert!(!valid_policy_identity(&"é".repeat(513)));
        assert_eq!(compare("1.0.0-alpha.2","1.0.0-beta.1"),Some(Ordering::Less));
        assert_eq!(compare("1.0.0+build.2","1.0.0+build.9"),Some(Ordering::Equal));
    }
}

pub(crate) fn timestamp_ms(value:&str)->Option<u64>{
    if let Ok(date)=chrono::DateTime::parse_from_rfc3339(value){return u64::try_from(date.timestamp_millis()).ok();}
    if let Ok(date)=chrono::NaiveDate::parse_from_str(value,"%Y-%m-%d"){
        return u64::try_from(date.and_hms_opt(0,0,0)?.and_utc().timestamp_millis()).ok();
    }
    httpdate::parse_http_date(value).ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis().try_into().ok()
}
