use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="snap";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("snap",&["list","--color=never","--unicode=never"],Output::Snap,Some("snap"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("snap",&["refresh","--list","--color=never","--unicode=never"],Output::SnapUpdates,Some("snap"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan("snap",&["find","--color=never","--unicode=never",query],Output::SnapSearch,Some("snap"),Some("system"))],
    })
}
