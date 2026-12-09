use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable="flatpak";
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>["user","system"].iter().map(|scope|plan("flatpak",&["list","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f"],Output::Flatpak,None,Some(*scope))).collect(),
        ManagerQuery::Updates=>["user","system"].iter().map(|scope|plan("flatpak",&["remote-ls","--updates","--app",if *scope=="user"{"--user"}else{"--system"},"--columns=ref:f,version:f,origin:f"],Output::Flatpak,None,Some(*scope))).collect(),
        ManagerQuery::Search{query}=>["user","system"].iter().map(|scope|plan("flatpak",&["search",if *scope=="user"{"--user"}else{"--system"},"--columns=application:f,version:f,branch:f,remotes:f",query],Output::FlatpakSearch,None,Some(*scope))).collect(),
    })
}
