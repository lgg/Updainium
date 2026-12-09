use super::query::{ManagerQuery,Output,Plan,valid_search};
use super::actions::NativeActionRequest;
use serde::Deserialize;
use std::{collections::BTreeMap,sync::OnceLock};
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
type ActionPlanner=fn(&NativeActionRequest)->Result<Vec<String>,String>;
struct Adapter {id:&'static str,planner:Planner,action:Option<ActionPlanner>}
const REGISTRY:&[Adapter]=&[
    Adapter{id:"winget",planner:winget::plans,action:Some(winget::action_args)},
    Adapter{id:"msstore",planner:winget::plans,action:None},
    Adapter{id:"scoop",planner:scoop::plans,action:Some(scoop::action_args)},
    Adapter{id:"chocolatey",planner:chocolatey::plans,action:Some(chocolatey::action_args)},
    Adapter{id:"homebrew",planner:homebrew::plans,action:Some(homebrew::action_args)},
    Adapter{id:"macports",planner:macports::plans,action:Some(macports::action_args)},
    Adapter{id:"flatpak",planner:flatpak::plans,action:Some(flatpak::action_args)},
    Adapter{id:"snap",planner:snap::plans,action:Some(snap::action_args)},
    Adapter{id:"apt",planner:apt::plans,action:Some(apt::action_args)},
    Adapter{id:"dnf",planner:dnf::plans,action:Some(dnf::action_args)},
    Adapter{id:"pacman",planner:pacman::plans,action:Some(pacman::action_args)},
    Adapter{id:"aur",planner:aur::plans,action:None},
];
#[derive(Deserialize)]
struct Contract {version:u32,managers:BTreeMap<String,ManagerContract>}
#[derive(Deserialize)]
pub(super) struct ManagerContract {
    pub platform:String,
    pub executables:Vec<String>,
    pub scopes:Vec<String>,
    pub sources:Vec<String>,
    pub operations:BTreeMap<String,Vec<String>>,
    pub options:Vec<String>,
    pub queries:Vec<String>,
}
static CONTRACT:OnceLock<Contract>=OnceLock::new();
fn contract()->&'static Contract{
    CONTRACT.get_or_init(||serde_json::from_str(include_str!("../../../src/lib/nativeManagerContract.json")).expect("valid compiled native manager contract"))
}
pub(super) fn contracts()->&'static BTreeMap<String,ManagerContract>{&contract().managers}
pub(super) fn contract_version()->u32{contract().version}
pub(super) fn capabilities(manager:&str,executable:&str)->Vec<String>{
    let Some(entry)=contracts().get(manager)else{return vec![];};
    if manager=="scoop"&&executable!="scoop.ps1"{return entry.queries.iter().filter(|query|query.as_str()=="version"||query.as_str()=="installed").cloned().collect();}
    entry.queries.clone()
}
pub(super) fn action_args(request:&NativeActionRequest)->Result<Vec<String>,String>{
    let identity=&request.identity;
    let entry=contracts().get(&identity.manager).ok_or("Unknown native manager.")?;
    if !entry.scopes.contains(&identity.scope)||(!entry.sources.is_empty()&&!entry.sources.contains(&identity.source))||
        !entry.operations.get(&identity.scope).is_some_and(|ops|ops.iter().any(|op|op==request.kind.name())){
        return Err("This manager or scope does not support the requested operation.".into());
    }
    let planner=REGISTRY.iter().find(|row|row.id==identity.manager).and_then(|row|row.action).ok_or("Native operation is not registered.")?;
    planner(request)
}
fn plan(executable:&'static str,args:&[&str],output:Output,source:Option<&'static str>,scope:Option<&'static str>)->Plan{
    Plan{executable,args:args.iter().map(|arg|(*arg).into()).collect(),output,source,scope}
}
pub(super) fn plans(manager:&str,primary:&Path,request:&ManagerQuery,major:Option<u32>)->Result<Vec<Plan>,String>{
    if let ManagerQuery::Search{query}=request{
        if !valid_search(query){return Err("Enter a package name of up to 128 ASCII letters, numbers, spaces or ._+-.".into());}
    }
    let adapter=REGISTRY.iter().find(|adapter|adapter.id==manager).ok_or("Unknown package manager.")?;
    let kind=match request{ManagerQuery::Version=>"version",ManagerQuery::Installed=>"installed",ManagerQuery::Updates=>"updates",ManagerQuery::Search{..}=>"search",ManagerQuery::Exact{updates,..}=>if *updates{"updates"}else{"installed"}};
    if !capabilities(manager,primary.file_name().and_then(|name|name.to_str()).unwrap_or("")).iter().any(|name|name==kind){return Err("This manager does not support the requested query.".into());}
    (adapter.planner)(manager,primary,request,major)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn shared_contract_matches_compiled_registry(){
        assert_eq!(contract_version(),super::super::CONTRACT_VERSION);
        assert_eq!(REGISTRY.len(),contracts().len());
        for adapter in REGISTRY{let entry=&contracts()[adapter.id];assert!(!entry.executables.is_empty());assert_eq!(adapter.action.is_some(),!entry.operations.is_empty());assert!(entry.operations.keys().all(|scope|entry.scopes.contains(scope)));assert!(entry.options.iter().all(|key|matches!(key.as_str(),"architecture"|"interactive"|"installVersion"|"installLocation"|"channel")));}
    }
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
