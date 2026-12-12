//! User classification is a restriction on the existing catalog route, not a grant.
use serde_json::Value;
use std::path::Path;
pub(crate) fn valid_route_shape(row:&Value)->bool{
    if !row.is_object()||(!row["trackingOnly"].is_null()&&!row["trackingOnly"].is_boolean()){return false;}
    let native=!row["packageIdentity"].is_null();
    let portable=!row["portableDirectory"].is_null();
    let tracking=row["trackingOnly"].as_bool()==Some(true);
    if (native&&!row["packageIdentity"].is_object())||
        (portable&&!row["portableDirectory"].as_str().is_some_and(|v|!v.trim().is_empty()))||
        (native&&portable)||(tracking&&(native||portable)){return false;}
    true
}
pub(crate) fn allowed(row:&Value)->bool{
    if !valid_route_shape(row){return false;}
    let native=!row["packageIdentity"].is_null();
    let portable=!row["portableDirectory"].is_null();
    let tracking=row["trackingOnly"].as_bool()==Some(true);
    match row.get("updateAuthority"){
        None|Some(Value::Null)=>true,
        Some(Value::String(value)) if value=="manager"=>native&&!portable&&!tracking,
        Some(Value::String(value)) if value=="updainium"=>portable&&!native&&!tracking,
        _=>false,
    }
}
pub(crate) fn require(row:&Value)->Result<(),String>{
    if allowed(row){Ok(())}else{Err("Updates are delegated or the assigned authority conflicts with the configured route. Review classification first.".into())}
}
/// Read-only identity resolution; mutation routes must additionally require authority.
pub(crate) fn catalog_source(config:&Path,id:&str)->Result<Value,String>{
    if !crate::external::valid_id(id){return Err("Invalid tracked source identity.".into());}
    let raw=crate::external_store::read_settings(config)?.ok_or("Catalog unavailable.")?;
    let root:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
    if root["version"]!=1{return Err("Unsupported catalog schema.".into());}
    let rows=root["sources"].as_array().filter(|v|v.len()<=1000).ok_or("Invalid catalog.")?;
    let mut matched=rows.iter().filter(|row|row["id"].as_str()==Some(id));
    let row=matched.next().ok_or("Tracked source unavailable.")?;
    if matched.next().is_some(){return Err("Ambiguous tracked source.".into());}
    Ok(row.clone())
}
pub(crate) fn source(config:&Path,id:&str)->Result<Value,String>{
    let row=catalog_source(config,id)?;
    require(&row)?;
    Ok(row)
}
pub(crate) fn native(row:&Value)->Result<(),String>{
    require(row)?;
    if !row["packageIdentity"].is_object()||row["trackingOnly"].as_bool()==Some(true)||
        ["privateProvider","appIdentifier","portableDirectory","portableExecutable","installerDirectory","launchArguments","launchEnvironment"].iter().any(|key|!row[*key].is_null()){
        return Err("The tracked source is not authorized for native package operations.".into());
    }
    Ok(())
}
pub(crate) fn direct(row:&Value)->Result<(),String>{
    require(row)?;
    if row["trackingOnly"].as_bool()==Some(true)||!row["packageIdentity"].is_null()||!row["portableDirectory"].is_null(){
        return Err("The tracked source is not authorized for direct installer operations.".into());
    }
    Ok(())
}
pub(crate) fn direct_identifier(root:&Value,identifier:&str)->Result<(),String>{
    if root["version"]!=1{return Err("Unsupported catalog schema.".into());}
    let rows=root["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?;
    let mut matched=rows.iter().filter(|row|row["appIdentifier"].as_str().is_some_and(|id|if cfg!(windows){id.eq_ignore_ascii_case(identifier)}else{id==identifier}));
    let row=matched.next().ok_or("No tracked native installation binding.")?;
    if matched.next().is_some(){return Err("Ambiguous native installation binding.".into());}
    if !row["id"].as_str().is_some_and(crate::external::valid_id){return Err("Invalid tracked native source ID.".into());}
    direct(row)
}
pub(crate) fn managed_binding(row:&Value,url:&str,directory:&str)->Result<(),String>{
    if row["url"].as_str()!=Some(url)||row["portableDirectory"].as_str()!=Some(directory)||directory.trim().is_empty()||!row["appIdentifier"].is_null()||!row["packageIdentity"].is_null()||!matches!(row.get("trackingOnly"),None|Some(Value::Null)|Some(Value::Bool(false))){return Err("Managed catalog binding changed.".into());}
    Ok(())
}
pub(crate) fn managed(config:&Path,id:&str,url:&str,directory:&str)->Result<(),String>{
    managed_binding(&source(config,id)?,url,directory)
}
/// Browsing a folder is not authority to execute an installation or mutate it.
pub(crate) fn managed_folder(config:&Path,id:&str,url:&str,directory:&str)->Result<(),String>{
    managed_binding(&catalog_source(config,id)?,url,directory)
}
#[cfg(test)]
mod tests{
    use super::*;
    use serde_json::json;
    #[test]fn direct_route_requires_one_current_catalog_binding(){
        let row=json!({"id":"app","appIdentifier":"Example.App"});
        let root=|rows:Vec<Value>|json!({"version":1,"sources":rows});
        assert!(direct_identifier(&root(vec![row.clone()]),"Example.App").is_ok());
        assert!(direct_identifier(&root(vec![]),"Example.App").is_err());
        assert!(direct_identifier(&root(vec![row.clone(),row.clone()]),"Example.App").is_err());
        for (key,value) in [("trackingOnly",json!(true)),("portableDirectory",json!("C:/App")),("packageIdentity",json!({"id":"Example.App"})),("updateAuthority",json!("vendor"))]{
            let mut denied=row.clone();denied[key]=value;
            assert!(direct_identifier(&root(vec![denied]),"Example.App").is_err(),"{key}");
        }
    }
    #[test]fn native_route_rejects_tracking_only_and_conflicting_bindings(){
        let row=json!({"id":"app","packageIdentity":{"manager":"winget"}});
        assert!(native(&row).is_ok());
        for (key,value) in [("trackingOnly",json!(true)),("trackingOnly",json!("false")),("portableDirectory",json!("C:/App")),("appIdentifier",json!("Example.App")),("privateProvider",json!("github")),("installerDirectory",json!("C:/App")),("launchArguments",json!("--flag")),("updateAuthority",json!("vendor"))]{
            let mut denied=row.clone();denied[key]=value;assert!(native(&denied).is_err(),"{key}");
        }
        assert!(native(&json!({})).is_err());
    }
    #[test]fn folder_binding_requires_exact_catalog_identity_but_not_update_authority(){
        let url="https://github.com/owner/app";let directory="C:/Apps/Test";
        let row=json!({"url":url,"portableDirectory":directory,"updateAuthority":"vendor"});
        assert!(managed_binding(&row,url,directory).is_ok());
        assert!(!allowed(&row));
        assert!(managed_binding(&row,"https://github.com/other/app",directory).is_err());
        assert!(managed_binding(&row,url,"C:/Apps/Other").is_err());
        assert!(managed_binding(&row,url,"").is_err());
        for (key,value) in [("trackingOnly",json!(true)),("trackingOnly",json!("false")),("packageIdentity",json!({})),("appIdentifier",json!("other"))]{
            let mut denied=row.clone();denied[key]=value;
            assert!(managed_binding(&denied,url,directory).is_err(),"{key}");
        }
    }
    #[test]fn invalid_or_conflicting_routes_never_receive_lifecycle_permission(){
        for row in [
            json!({"packageIdentity":{},"portableDirectory":"C:/Apps"}),
            json!({"packageIdentity":{},"portableDirectory":"C:/Apps","updateAuthority":"manager"}),
            json!({"trackingOnly":true,"packageIdentity":{}}),
            json!({"trackingOnly":true,"portableDirectory":"C:/Apps"}),
            json!({"packageIdentity":[]}),
            json!({"packageIdentity":"winget"}),
            json!({"portableDirectory":" "}),
            json!({"portableDirectory":false}),
        ]{assert!(!allowed(&row),"{row}");}
        assert!(allowed(&json!({"trackingOnly":true})));
        assert!(allowed(&json!({"trackingOnly":null,"updateAuthority":null})));
    }
    #[test]fn authority_never_creates_a_route(){
        assert!(allowed(&json!({})));
        assert!(!allowed(&json!(null)));
        assert!(!allowed(&json!({"trackingOnly":"true"})));
        for value in ["vendor","manual","os","store","launcher","unknown","manager","updainium","unexpected"]{assert!(!allowed(&json!({"updateAuthority":value})));}
        assert!(allowed(&json!({"updateAuthority":"manager","packageIdentity":{"manager":"winget"}})));
        assert!(!allowed(&json!({"updateAuthority":"vendor","packageIdentity":{"manager":"winget"}})));
        assert!(allowed(&json!({"updateAuthority":"updainium","portableDirectory":"C:/Apps"})));
        assert!(!allowed(&json!({"updateAuthority":"updainium","portableDirectory":"C:/Apps","trackingOnly":true})));
        assert!(!allowed(&json!({"updateAuthority":true})));
    }
}
