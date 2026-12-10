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
    let raw=raw.trim();if raw.len()>512{return None;}
    let re=RE.get_or_init(||Regex::new(r"\A([vV]?[0-9]{1,32}(?:\.[0-9]{1,32}){0,7})(?:-([0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*))?(?:\+[0-9A-Za-z]+(?:[.-][0-9A-Za-z]+)*)?\z").expect("fixed version pattern"));
    let c=re.captures(raw)?;
    Some((numeric(c.get(1)?.as_str(),false)?,c.get(2).map(|v|v.as_str())))
}
fn channel(raw:&str)->u8{
    let text=raw.split('+').next().unwrap_or("").to_ascii_lowercase();
    if text.contains("canary"){0}else if text.contains('-')||["beta","alpha","rc","pre","dev","nightly","preview"].iter().any(|v|text.contains(v)){1}else{2}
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
pub(crate) fn compare(a:&str,b:&str)->Option<Ordering>{
    let (ac,ap)=parse(a)?;let (bc,bp)=parse(b)?;
    let order=core(&ac,&bc);if !order.is_eq(){return Some(order);}
    Some(match (ap,bp){
        (None,None)=>Ordering::Equal,(None,Some(_))=>Ordering::Greater,(Some(_),None)=>Ordering::Less,
        (Some(ap),Some(bp))=>channel(a).cmp(&channel(b)).then_with(||prerelease(ap,bp)),
    })
}
pub(crate) fn equivalent(a:&str,b:&str)->bool{
    !a.trim().is_empty()&&!b.trim().is_empty()&&compare(a,b).map_or_else(||a.trim()==b.trim(),|order|order.is_eq())
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn numeric_precision_and_unknown(){
        assert_eq!(compare("4.0.0.8","4.0.0.9"),Some(Ordering::Less));
        assert_eq!(compare("V7","7.0.0.0"),Some(Ordering::Equal));
        assert_eq!(compare("1.9007199254740992","1.9007199254740993"),Some(Ordering::Less));
        assert_eq!(compare("build-123","build-124"),None);
        assert!(equivalent("nightly","nightly"));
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
