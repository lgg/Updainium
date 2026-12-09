use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="pacman";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("pacman",&["-Qn"],Output::Words,Some("pacman"),Some("system"))],
        ManagerQuery::Updates=>vec![plan("pacman",&["-Qu","--color","never"],Output::ArrowUpdates,Some("pacman"),Some("system"))],
        ManagerQuery::Search{query}=>{
                    let pattern=query.replace('.',"\\.").replace('+',"\\+");
                    vec![plan("pacman",&["-Ss","--color","never",&pattern],Output::PacmanSearch,None,Some("system"))]
                },
    })
}
