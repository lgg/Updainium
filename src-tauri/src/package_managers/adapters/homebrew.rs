use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="brew";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewInventory,None,Some("prefix"))],
        ManagerQuery::Updates=>vec![plan("brew",&["info","--json=v2","--installed"],Output::BrewUpdates,None,Some("prefix"))],
        ManagerQuery::Search{query}=>vec![plan("brew",&["search","--formula",query],Output::BrewSearch,Some("formula"),Some("prefix")),plan("brew",&["search","--cask",query],Output::BrewSearch,Some("cask"),Some("prefix"))],
    })
}
