use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="winget.exe";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--source",if manager=="winget"{"winget"}else{"msstore"},"--scope",scope,"--disable-interactivity"],Output::Winget,Some(if manager=="winget"{"winget"}else{"msstore"}),Some(*scope))).collect(),
        ManagerQuery::Updates=>["user","machine"].iter().map(|scope|plan("winget.exe",&["list","--upgrade-available","--source",if manager=="winget"{"winget"}else{"msstore"},"--scope",scope,"--disable-interactivity"],Output::WingetUpdates,Some(if manager=="winget"{"winget"}else{"msstore"}),Some(*scope))).collect(),
        ManagerQuery::Search{query}=>vec![plan("winget.exe",&["search","--query",query,"--source",if manager=="winget"{"winget"}else{"msstore"},"--disable-interactivity"],Output::Winget,Some(if manager=="winget"{"winget"}else{"msstore"}),None)],
    })
}
