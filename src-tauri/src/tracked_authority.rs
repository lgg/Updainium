//! User classification is a restriction on the existing catalog route, not a grant.
use serde_json::Value;
use std::path::Path;
pub(crate) fn allowed(row:&Value)->bool{
    match row.get("updateAuthority"){
        None|Some(Value::Null)=>true,
        Some(Value::String(value)) if value=="manager"=>row["packageIdentity"].is_object()&&row["trackingOnly"].as_bool()!=Some(true),
        Some(Value::String(value)) if value=="updainium"=>row["portableDirectory"].as_str().is_some_and(|v|!v.is_empty())&&row["packageIdentity"].is_null()&&row["trackingOnly"].as_bool()!=Some(true),
        _=>false,
    }
}
pub(crate) fn require(row:&Value)->Result<(),String>{
    if allowed(row){Ok(())}else{Err("Updates are delegated or the assigned authority conflicts with the configured route. Review classification first.".into())}
}
pub(crate) fn source(config:&Path,id:&str)->Result<Value,String>{
    if !crate::external::valid_id(id){return Err("Invalid tracked source identity.".into());}
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    let rows=root["sources"].as_array().filter(|v|v.len()<=1000).ok_or("Invalid catalog.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or("Tracked source unavailable.")?;
    if matched.next().is_some(){return Err("Ambiguous tracked source.".into());}
    require(row)?;
    Ok(row.clone())
}
pub(crate) fn managed(config:&Path,id:&str,url:&str,directory:&str)->Result<(),String>{
    let row=source(config,id)?;
    if row["url"].as_str()!=Some(url)||row["portableDirectory"].as_str()!=Some(directory)||!row["packageIdentity"].is_null()||row["trackingOnly"].as_bool()==Some(true){return Err("Managed catalog binding changed.".into());}
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn authority_never_creates_a_route(){
        assert!(allowed(&json!({})));
        for value in ["vendor","manual","os","store","launcher","unknown","manager","updainium","unexpected"]{assert!(!allowed(&json!({"updateAuthority":value})));}
        assert!(allowed(&json!({"updateAuthority":"manager","packageIdentity":{"manager":"winget"}})));
        assert!(!allowed(&json!({"updateAuthority":"vendor","packageIdentity":{"manager":"winget"}})));
        assert!(allowed(&json!({"updateAuthority":"updainium","portableDirectory":"C:/Apps"})));
        assert!(!allowed(&json!({"updateAuthority":"updainium","portableDirectory":"C:/Apps","trackingOnly":true})));
        assert!(!allowed(&json!({"updateAuthority":true})));
    }
}
