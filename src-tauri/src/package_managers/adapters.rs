use super::query::{ManagerQuery,Output,Plan,valid_search};
use super::actions::{NativeActionRequest,Identity};
use regex::Regex;
use serde::Deserializer;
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
pub(super) use dnf::{protected_name as rpm_protected,version_target as rpm_version_target};
mod pacman;
mod aur;
mod macports;
type Planner=fn(&str,&Path,&ManagerQuery,Option<u32>)->Result<Vec<Plan>,String>;
type ActionPlanner=fn(&NativeActionRequest)->Result<Vec<String>,String>;
struct Adapter {id:&'static str,planner:Planner,action:Option<ActionPlanner>}
const REGISTRY:&[Adapter]=&[
    Adapter{id:"winget",planner:winget::plans,action:Some(winget::action_args)},
    Adapter{id:"msstore",planner:winget::plans,action:Some(winget::action_args)},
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
    pub identity:IdentityContract,
    #[serde(rename="exactQuery")]
    pub exact_query:bool,
    #[serde(rename="versionArguments")]
    pub version_arguments:Vec<String>,
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
pub(super) struct IdentityContract{
    #[serde(deserialize_with="deserialize_regex")]
    id_pattern:Regex,
    #[serde(deserialize_with="deserialize_regex")]
    source_pattern:Regex,
    #[serde(deserialize_with="deserialize_optional_regex")]
    variant_pattern:Option<Regex>,
    trackable:bool,
    pub case_insensitive:bool,
    blocked_ids:Vec<String>,
    max_id_length:usize,
    requires_letter:bool,
}
fn deserialize_regex<'de,D:Deserializer<'de>>(d:D)->Result<Regex,D::Error>{
    let value=String::deserialize(d)?;Regex::new(&value).map_err(serde::de::Error::custom)
}
fn deserialize_optional_regex<'de,D:Deserializer<'de>>(d:D)->Result<Option<Regex>,D::Error>{
    Option::<String>::deserialize(d)?.map(|value|Regex::new(&value).map_err(serde::de::Error::custom)).transpose()
}
fn component(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value.as_bytes()[0].is_ascii_alphanumeric()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@:/-".contains(&b))&&!value.split('/').any(|p|matches!(p,"."|".."))
}
pub(super) fn valid_identity(id:&Identity)->bool{
    let Some(entry)=contracts().get(&id.manager)else{return false;};let rules=&entry.identity;
    rules.trackable&&component(&id.id)&&component(&id.source)&&component(&id.scope)&&id.id.len()<=rules.max_id_length&&rules.id_pattern.is_match(&id.id)&&rules.source_pattern.is_match(&id.source)&&(!rules.requires_letter||id.id.bytes().any(|b|b.is_ascii_lowercase()))&&entry.scopes.contains(&id.scope)&&(entry.sources.is_empty()||entry.sources.contains(&id.source))&&match (&rules.variant_pattern,&id.variant){(Some(pattern),Some(value))=>component(value)&&pattern.is_match(value),(None,None)=>true,_=>false}
}
pub(super) fn same_component(manager:&str,left:&str,right:&str)->bool{
    if contracts().get(manager).is_some_and(|entry|entry.identity.case_insensitive){left.eq_ignore_ascii_case(right)}else{left==right}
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
    if !valid_identity(identity)||entry.identity.blocked_ids.iter().any(|id|id.eq_ignore_ascii_case(&identity.id))||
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
    let kind=match request{ManagerQuery::Version=>"version",ManagerQuery::Installed=>"installed",ManagerQuery::Updates=>"updates",ManagerQuery::Search{..}=>"search",ManagerQuery::Resolve{..}=>"resolve",ManagerQuery::Exact{updates,..}=>if *updates{"updates"}else{"installed"}};
    if !capabilities(manager,primary.file_name().and_then(|name|name.to_str()).unwrap_or("")).iter().any(|name|name==kind){return Err("This manager does not support the requested query.".into());}
    (adapter.planner)(manager,primary,request,major)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn shared_contract_matches_compiled_registry(){
        assert_eq!(contract_version(),super::super::CONTRACT_VERSION);
        assert_eq!(REGISTRY.len(),contracts().len());
        for adapter in REGISTRY{let entry=&contracts()[adapter.id];assert!(!entry.executables.is_empty());assert_eq!(adapter.action.is_some(),!entry.operations.is_empty());assert!(entry.operations.keys().all(|scope|entry.scopes.contains(scope)));assert!(entry.options.iter().all(|key|matches!(key.as_str(),"architecture"|"interactive"|"installVersion"|"installLocation"|"channel"|"rpmRepository")));assert!(entry.version_arguments.iter().all(|key|matches!(key.as_str(),"updateTarget"|"uninstallInstalled")));}
    }
    #[test] fn shared_identity_fixtures(){
        let values:Vec<serde_json::Value>=serde_json::from_str(include_str!("../../../tests/fixtures/native-identities.json")).unwrap();
        for row in values{assert_eq!(super::super::valid_package_identity(&row["identity"]),row["valid"].as_bool().unwrap(),"{row}");}
    }
    #[test] fn every_advertised_query_has_a_compiled_plan(){
        for (id,entry) in contracts(){
            for name in &entry.executables{
                for capability in capabilities(id,name){
                    let request=match capability.as_str(){"version"=>ManagerQuery::Version,"installed"=>ManagerQuery::Installed,"updates"=>ManagerQuery::Updates,"search"=>ManagerQuery::Search{query:"git".into()},"resolve"=>ManagerQuery::Resolve{id:"git".into(),source:if id=="apt"{"apt".into()}else{"formula".into()}},_=>panic!("Unknown query capability: {capability}")};
                    let planned=plans(id,Path::new(name),&request,Some(2)).unwrap_or_else(|e|panic!("{id}/{name}/{capability}: {e}"));
                    assert!(!planned.is_empty(),"{id}/{name}/{capability}");
                    for plan in planned{assert!(!plan.executable.is_empty());assert!(!plan.args.is_empty());}
                }
            }
        }
    }
    #[test] fn search_is_structured_and_regex_literal(){
        let p=plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"libstdc++".into()},None).unwrap();
        assert_eq!(p[0].args,["search","--names-only","libstdc\\+\\+"]);
        assert!(plans("apt",Path::new("apt-get"),&ManagerQuery::Search{query:"--help".into()},None).is_err());
    }
    #[test] fn foreign_inventory_does_not_claim_aur_ownership_and_winget_is_scoped(){
        let foreign=plans("aur",Path::new("yay"),&ManagerQuery::Installed,None).unwrap();
        assert_eq!(foreign[0].executable,"pacman");assert_eq!(foreign[0].args,["-Qm"]);assert_eq!(foreign[0].source,Some("foreign"));
        let updates=plans("aur",Path::new("paru"),&ManagerQuery::Updates,None).unwrap();assert_eq!(updates[0].executable,"pacman");assert_eq!(updates[1].args,["-Qua","--color","never"]);
        let plans=plans("winget",Path::new("winget.exe"),&ManagerQuery::Installed,None).unwrap();
        assert_eq!(plans.len(),2);
        assert_eq!(plans[0].scope,Some("user")); assert_eq!(plans[1].scope,Some("machine"));
    }
}
