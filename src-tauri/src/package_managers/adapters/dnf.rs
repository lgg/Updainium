use super::{plan,ManagerQuery,Output,Plan};
use std::path::Path;
pub(super) fn plans(_manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    let primary_name=primary.file_name().and_then(|name|name.to_str()).ok_or("Invalid manager executable.")?;
    let executable=if primary_name=="dnf5"{"dnf5"}else{"dnf"};
    let _=(primary_name,major);
    Ok(match request{
        ManagerQuery::Exact{..}=>return Err("Exact query is not supported by this manager.".into()),
        ManagerQuery::Version=>vec![plan(executable,&["--version"],Output::Version,None,None)],
        ManagerQuery::Installed=>vec![plan("rpm",&["-qa","--qf","%{NAME}.%{ARCH}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\n"],Output::RpmInventory,Some("rpm"),Some("system"))],
        ManagerQuery::Updates=>vec![plan(executable,&["--cacheonly","repoquery","--upgrades","--queryformat","%{name}.%{arch}\t%{evr}"],Output::RpmInventory,Some("rpm"),Some("system"))],
        ManagerQuery::Search{query}=>vec![plan(executable,&["--cacheonly","repoquery","--available","--queryformat","%{name}.%{arch}\t%{evr}",&format!("*{query}*")],Output::RpmInventory,Some("rpm"),Some("system"))],
    })
}
