use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="paru"{"paru"}else{"yay"};
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>return Err("This manager does not support installed queries.".into()),
        ManagerQuery::Updates=>vec![plan(executable,&["-Qu","--aur","--color","never"],Output::AurUpdates,Some("aur"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan(executable,&["-Ss","--aur","--color","never",query],Output::PacmanSearch,None,Some("system"))],
    })
}
