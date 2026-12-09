use super::query::{ManagerQuery,Output,Plan,valid_search};
use std::path::Path;
mod winget;
mod scoop;
mod chocolatey;
mod homebrew;
mod flatpak;
mod snap;
mod apt;
mod dnf;
mod pacman;
mod aur;
mod macports;
type Planner=fn(&str,&Path,&ManagerQuery,Option<u32>)->Result<Vec<Plan>,String>;
struct Adapter {id:&'static str,capabilities:&'static [&'static str],planner:Planner}
const REGISTRY:&[Adapter]=&[
    Adapter{id:"winget",capabilities:&["version","installed","updates","search"],planner:winget::plans},
    Adapter{id:"msstore",capabilities:&["version","installed","updates","search"],planner:winget::plans},
    Adapter{id:"scoop",capabilities:&["version","installed","updates","search"],planner:scoop::plans},
    Adapter{id:"chocolatey",capabilities:&["version","installed","updates","search"],planner:chocolatey::plans},
    Adapter{id:"homebrew",capabilities:&["version","installed","updates","search"],planner:homebrew::plans},
    Adapter{id:"flatpak",capabilities:&["version","installed","updates","search"],planner:flatpak::plans},
    Adapter{id:"snap",capabilities:&["version","installed","updates","search"],planner:snap::plans},
    Adapter{id:"apt",capabilities:&["version","installed","updates","search"],planner:apt::plans},
    Adapter{id:"dnf",capabilities:&["version","installed","updates","search"],planner:dnf::plans},
    Adapter{id:"pacman",capabilities:&["version","installed","updates","search"],planner:pacman::plans},
    Adapter{id:"aur",capabilities:&["version","updates","search"],planner:aur::plans},
    Adapter{id:"macports",capabilities:&["version","installed","updates","search"],planner:macports::plans},
];
pub(super) fn capabilities(manager:&str,executable:&str)->Vec<&'static str>{
    if manager=="scoop"&&executable!="scoop.ps1"{return vec!["version","installed"];}
    REGISTRY.iter().find(|adapter|adapter.id==manager).map(|adapter|adapter.capabilities.to_vec()).unwrap_or_default()
}
fn plan(executable:&'static str,args:&[&str],output:Output,source:Option<&'static str>,scope:Option<&'static str>)->Plan{
    Plan{executable,args:args.iter().map(|arg|(*arg).into()).collect(),output,source,scope}
}
pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    if let ManagerQuery::Search{query}=request{
        if !valid_search(query){return Err("Enter a package name of up to 128 ASCII letters, numbers, spaces or ._+-.".into());}
    }
    let adapter=REGISTRY.iter().find(|adapter|adapter.id==manager).ok_or("Unknown package manager.")?;
    (adapter.planner)(manager,primary,request,major)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn search_is_structured_and_regex_literal(){
        let p=plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"libstdc++".into()},None).unwrap();
        assert_eq!(p[0].args,["search","--names-only","libstdc\\+\\+"]);
        assert!(plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"--help".into()},None).is_err());
    }
    #[test] fn no_misleading_aur_ownership_and_scoped_winget(){
        assert!(plans("aur",Path::new("yay"),&ManagerQuery::Installed,None).is_err());
        let plans=plans("winget",Path::new("winget.exe"),&ManagerQuery::Installed,None).unwrap();
        assert_eq!(plans.len(),2);
        assert_eq!(plans[0].scope,Some("user")); assert_eq!(plans[1].scope,Some("machine"));
    }
}
