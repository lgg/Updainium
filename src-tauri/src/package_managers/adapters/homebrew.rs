use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="brew";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewInventory,None,Some("prefix"))],
        ManagerQuery::Updates=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewUpdates,None,Some("prefix"))],
        ManagerQuery::Search{..}=>return Err("This manager does not support search queries.".into()),
    })
}
