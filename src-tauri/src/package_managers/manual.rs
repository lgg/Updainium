//! Read-only CLI queries. Reuse the native identity/evidence and approval contracts.
use super::{extension,query::{self,ManagerQuery,QueryResult},NativeCheckBatch,NativePackageObservation};
use serde::Serialize;
use serde_json::{json,Value};
use std::{collections::HashSet,path::Path,time::{Duration,Instant}};

#[derive(Debug,PartialEq,Eq)]
pub struct UpdateRequest {
    pub manager:String,
    pub source:String,
    pub scope:String,
    pub id:String,
    pub variant:Option<String>,
    pub repository:Option<String>,
}
impl UpdateRequest {
    fn identity(&self)->Value {
        let mut value=json!({"manager":self.manager,"source":self.source,"scope":self.scope,"id":self.id});
        if let Some(variant)=&self.variant {value["variant"]=json!(variant);}
        value
    }
    fn valid(&self)->bool {
        if extension::valid_id(&self.manager) {
            return self.variant.is_none()&&self.repository.is_none()&&extension::valid_exact_fields(&self.source,&self.scope,&self.id);
        }
        super::valid_package_identity(&self.identity())&&self.repository.as_deref().is_none_or(|repo|self.manager=="dnf"&&query::rpm_repository_valid(repo))
    }
}
pub fn parse_update(args:&[String])->Result<UpdateRequest,String>{
    let args=args.strip_suffix(&["--json".to_owned()]).unwrap_or(args);
    let [manager,source,scope,id,options @ ..]=args else{return Err("Use manager-check-update MANAGER SOURCE SCOPE ID [--variant VARIANT] [--repository REPO] [--json].".into());};
    let mut request=UpdateRequest{manager:manager.clone(),source:source.clone(),scope:scope.clone(),id:id.clone(),variant:None,repository:None};
    let mut chunks=options.chunks_exact(2);
    for pair in &mut chunks{
        match pair[0].as_str(){
            "--variant" if request.variant.is_none()=>request.variant=Some(pair[1].clone()),
            "--repository" if request.repository.is_none()=>request.repository=Some(pair[1].clone()),
            _=>return Err("Unknown or repeated package identity option.".into()),
        }
    }
    if !chunks.remainder().is_empty()||!request.valid(){return Err("Invalid exact package identity.".into());}
    Ok(request)
}
fn validate_search(managers:&[String],term:&str)->Result<(),String>{
    let mut seen=HashSet::new();
    if managers.is_empty()||managers.len()>28||!query::valid_search(term)||managers.iter().any(|id|!(super::is_manager_id(id)||extension::valid_id(id))||!seen.insert(id)){
        return Err("Use one to 28 distinct known manager IDs and a bounded literal search term.".into());
    }
    Ok(())
}
pub fn parse_search(args:&[String])->Result<(Vec<String>,String),String>{
    let args=args.strip_suffix(&["--json".to_owned()]).unwrap_or(args);
    let [list,term]=args else{return Err("Use manager-search-many MANAGER[,MANAGER...] QUERY [--json].".into());};
    let managers:Vec<_>=list.split(',').map(str::to_owned).collect();
    validate_search(&managers,term)?;
    Ok((managers,term.clone()))
}
pub fn query_one(directory:&Path,manager:&str,request:ManagerQuery)->Result<QueryResult,String>{
    if extension::valid_id(manager){extension::query_manual(directory,manager,request)}
    else{
        super::require_enabled(directory,manager)?;
        let result=super::query(manager,request)?;
        super::require_enabled(directory,manager)?;
        Ok(result)
    }
}
#[derive(Debug,Serialize)]
#[serde(rename_all="camelCase")]
pub struct SearchResult {
    pub manager:String,
    pub result:Option<QueryResult>,
    pub error:Option<String>,
}
impl SearchResult{
    fn from_query(manager:&str,result:Result<QueryResult,String>)->Self{
        match result{
            Ok(result)=>Self{manager:manager.into(),result:Some(result),error:None},
            Err(error)=>Self{manager:manager.into(),result:None,error:Some(error)},
        }
    }
    pub fn incomplete(&self)->bool{self.error.is_some()||self.result.as_ref().is_none_or(|row|row.truncated)}
}
fn search_with<F>(managers:&[String],term:&str,run:F)->Result<Vec<SearchResult>,String>
where F:Fn(&str,&str)->Result<QueryResult,String>+Sync {
    validate_search(managers,term)?;
    let mut results=Vec::with_capacity(managers.len());
    for chunk in managers.chunks(3){
        if chunk.iter().any(|manager|extension::valid_id(manager)){
            // External adapters share one approval/execution lease.
            results.extend(chunk.iter().map(|manager|SearchResult::from_query(manager,run(manager,term))));
        }else{
            let batch=std::thread::scope(|scope|{
                let workers:Vec<_>=chunk.iter().map(|manager|{
                    let run=&run;
                    (manager,scope.spawn(move||run(manager,term)))
                }).collect();
                workers.into_iter().map(|(manager,worker)|SearchResult::from_query(manager,worker.join().unwrap_or_else(|_|Err("Package search worker failed.".into())))).collect::<Vec<_>>()
            });
            results.extend(batch);
        }
    }
    Ok(results)
}
pub fn search_many(directory:&Path,managers:&[String],term:&str)->Result<Vec<SearchResult>,String>{
    search_with(managers,term,|manager,term|query_one(directory,manager,ManagerQuery::Search{query:term.into()}))
}
fn update_evidence(installed:NativePackageObservation,available:NativePackageObservation,unknown:bool)->Value{
    let safe=|v:&Option<String>|v.as_ref().is_none_or(|v|crate::external_store::public_version(v,true,false));
    let revised=matches!((&installed.revision,&available.revision),(Some(a),Some(b)) if a!=b);
    let conflict=matches!((&installed.revision,&available.revision),(Some(a),Some(b)) if a==b)&&installed.version!=available.version;
    if unknown||conflict||!safe(&installed.version)||!safe(&available.version)||installed.version.is_none()&&available.version.is_some(){
        return json!({"state":"unknown","installedVersion":null,"candidateVersion":null});
    }
    let state=match (&installed.version,&available.version){
        (None,None)=>"not-installed",
        (Some(a),Some(b)) if a!=b||revised=>"available",
        _=>"current",
    };
    json!({"state":state,"installedVersion":installed.version,"candidateVersion":available.version})
}
pub fn check_update(directory:&Path,request:&UpdateRequest)->Result<Value,String>{
    if !request.valid(){return Err("Invalid exact package identity.".into());}
    let (installed,available,unknown)=if extension::valid_id(&request.manager){
        extension::check_exact(directory,&request.manager,&request.source,&request.scope,&request.id)?
    }else{
        let (installed,available)=NativeCheckBatch::default().check(directory,&request.identity(),Instant::now()+Duration::from_secs(30),request.repository.as_deref())?;
        (installed,available,false)
    };
    Ok(update_evidence(installed,available,unknown))
}

#[cfg(test)]
mod tests{
    use super::*;
    fn args(items:&[&str])->Vec<String>{items.iter().map(|s|s.to_string()).collect()}
    #[test]
    fn search_is_bounded_unique_and_ordered_with_independent_errors(){
        assert!(parse_search(&args(&["winget,winget","curl"])).is_err());
        assert!(parse_search(&args(&["winget,","curl"])).is_err());
        assert!(parse_search(&args(&["unknown","curl"])).is_err());
        assert!(parse_search(&args(&["winget","--help"])).is_err());
        let (managers,term)=parse_search(&args(&["winget,scoop,chocolatey,ext-test","curl","--json"])).unwrap();
        let results=search_with(&managers,&term,|manager,term|{
            assert_eq!(term,"curl");
            if manager=="scoop"{return Err("disabled".into());}
            Ok(QueryResult{manager:manager.into(),version:None,packages:vec![],truncated:manager=="chocolatey"})
        }).unwrap();
        assert_eq!(results.iter().map(|r|r.manager.clone()).collect::<Vec<_>>(),managers);
        assert_eq!(results.iter().map(SearchResult::incomplete).collect::<Vec<_>>(),vec![false,true,true,false]);
    }
    #[test]
    fn exact_identity_rejects_ambiguous_or_inappropriate_options(){
        assert!(parse_update(&args(&["ext-test","source","user","package","--json"])).is_ok());
        assert!(parse_update(&args(&["winget","winget","user","Vendor.App"])).is_ok());
        assert!(parse_update(&args(&["winget","winget","unknown","Vendor.App"])).is_err());
        assert!(parse_update(&args(&["winget","winget","user","Vendor.App","--repository","repo"])).is_err());
        assert!(parse_update(&args(&["flatpak","flathub","user","org.example.App"])).is_err());
        assert!(parse_update(&args(&["flatpak","flathub","user","org.example.App","--variant","x86_64/stable"])).is_ok());
        assert!(parse_update(&args(&["dnf","rpm","system","curl.x86_64","--repository","fedora"])).is_ok());
        assert!(parse_update(&args(&["dnf","rpm","system","curl.x86_64","--repository","--all"])).is_err());
        for fields in [
            vec!["ext-test","source","user","--help"],
            vec!["ext-test","source","user","package","--variant","x"],
            vec!["ext-test","source","user","package","--repository","x"],
            vec!["ext-test","source","user","package","--json","extra"],
            vec!["unknown","source","user","package"],
        ]{assert!(parse_update(&args(&fields)).is_err(),"{fields:?}");}
    }
    #[test]
    fn incomplete_evidence_never_means_absent_or_current(){
        let observation=|version:Option<&str>,revision:Option<&str>|NativePackageObservation{version:version.map(str::to_owned),revision:revision.map(str::to_owned)};
        assert_eq!(update_evidence(observation(None,None),observation(None,None),false)["state"],"not-installed");
        assert_eq!(update_evidence(observation(Some("1"),None),observation(None,None),false)["state"],"current");
        assert_eq!(update_evidence(observation(Some("1"),None),observation(Some("2"),None),false)["state"],"available");
        assert_eq!(update_evidence(observation(Some("1"),Some("a")),observation(Some("1"),Some("b")),false)["state"],"available");
        assert_eq!(update_evidence(observation(Some("1"),Some("a")),observation(Some("2"),Some("a")),false)["state"],"unknown");
        assert_eq!(update_evidence(observation(None,None),observation(None,None),true)["state"],"unknown");
        assert_eq!(update_evidence(observation(None,None),observation(Some("2"),None),false)["state"],"unknown");
    }
}
