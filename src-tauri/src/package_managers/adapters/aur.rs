use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="paru"{"paru"}else{"yay"};
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}|ManagerQuery::Resolve{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("pacman",&["-Qm"],Output::Words,Some("foreign"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("pacman",&["-Qm"],Output::AurBaseline,Some("foreign"),Some("system")),plan(executable,&["-Qua","--color","never"],Output::AurUpdates,Some("foreign"),Some("system"))],
        ManagerQuery::Search{query}=>{
            let pattern=query.replace('.',"\\.").replace('+',"\\+");
            vec![plan(executable,&["-Ss","--aur","--color","never",&pattern],Output::AurSearch,Some("aur"),Some("system"))]
        },
    })
}
