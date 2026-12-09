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
        ManagerQuery::Exact{id,scope,updates}=>{
            if manager!="winget"||!super::valid_search(id)||id.contains(' ')||!matches!(scope.as_str(),"user"|"machine"){return Err("Invalid exact WinGet query.".into());}
            let scope=if scope=="user"{"user"}else{"machine"};
            let mut query=plan(executable,&["list","--id",id,"--exact","--source","winget","--scope",scope,"--disable-interactivity"],if *updates{Output::WingetUpdates}else{Output::Winget},Some("winget"),Some(scope));
            if *updates{query.args.push("--upgrade-available".into());}
            vec![query]
        },
        ManagerQuery::Search{query}=>vec![plan("winget.exe",&["search","--query",query,"--source",if manager=="winget"{"winget"}else{"msstore"},"--disable-interactivity"],Output::Winget,Some(if manager=="winget"{"winget"}else{"msstore"}),None)],
    })
}
