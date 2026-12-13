use reqwest::{Client,Url,header::{ACCEPT,ETAG,IF_NONE_MATCH,LAST_MODIFIED,IF_MODIFIED_SINCE,HeaderValue}};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{sync::Arc,collections::{VecDeque,HashMap},net::{IpAddr,SocketAddr},time::{Duration,Instant}};
use tokio::sync::Mutex;

mod private_cache;
use tauri::Manager;
const LIMIT:usize=512*1024;
#[derive(Clone,Deserialize)]
#[serde(tag="kind",rename_all="lowercase",deny_unknown_fields)]
pub enum Location{Public{url:String},Github{repo:String,#[serde(rename="ref")]reference:String,path:String}}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct CatalogResponse{body:String,not_modified:bool,stale:bool,warning:Option<String>,credential_scope:Option<String>,previous_body:Option<String>,needs_acceptance:bool,review_revision:Option<String>}
#[derive(Clone)]
struct Entry{key:String,location:String,scope:Option<String>,credential:Option<(Location,String)>,body:String,etag:Option<HeaderValue>,modified:Option<HeaderValue>}
#[derive(Default)]
struct Cache{entries:VecDeque<Entry>,blocked:HashMap<String,Instant>,pending:Option<(String,Entry)>,pending_generation:Option<u64>,pending_reset:bool,review:Option<PrivateReview>}
struct PrivateReview{request_id:String,entry:Entry,generation:Option<u64>,reset_baseline:bool,expires:Instant}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct CatalogCommitReview{request_id:String,baseline:bool}
pub(crate) struct CatalogCommitGuard{cache:tokio::sync::OwnedMutexGuard<Cache>,review:CatalogCommitReview,tokens:crate::github::ApiTokenState}

#[derive(Default)]
pub struct CatalogFetch(Arc<Mutex<Cache>>,Arc<std::sync::Mutex<CatalogRequests>>);
#[derive(Default)]
struct CatalogRequests{
    active:Option<(String,Option<tokio::sync::oneshot::Sender<()>>)>,
    ready:Option<String>,
    early:crate::request_registry::EarlyCancellation,
}
struct RequestGuard{state:Arc<std::sync::Mutex<CatalogRequests>>,id:String}
impl Drop for RequestGuard{
    fn drop(&mut self){
        if let Ok(mut state)=self.state.lock(){
            if state.active.as_ref().is_some_and(|(id,_)|id==&self.id){state.active=None;}
        }
    }
}
impl RequestGuard{
    fn start(state:&Arc<std::sync::Mutex<CatalogRequests>>,id:&str,accept:bool)->Result<(Self,tokio::sync::oneshot::Receiver<()>),String>{
        if !crate::external::valid_id(id){return Err("Invalid catalog request identity.".into());}
        let mut requests=state.lock().map_err(|_|"Catalog request registry unavailable.")?;
        requests.early.check(id)?;
        if requests.active.is_some(){return Err("Another catalog refresh is active.".into());}
        if accept&&requests.ready.as_deref()!=Some(id){return Err("Catalog preview expired or was not completed; refresh again.".into());}
        requests.ready=None;
        let (send,receive)=tokio::sync::oneshot::channel();
        requests.active=Some((id.into(),Some(send)));
        Ok((Self{state:state.clone(),id:id.into()},receive))
    }
    fn check(&self)->Result<(),String>{
        let mut state=self.state.lock().map_err(|_|"Catalog request registry unavailable.")?;
        if !state.active.as_ref().is_some_and(|(id,_)|id==&self.id){return Err("Catalog request expired.".into());}
        state.early.check(&self.id)
    }
    fn ready(&self,needs_acceptance:bool)->Result<(),String>{
        let mut state=self.state.lock().map_err(|_|"Catalog request registry unavailable.")?;
        if !state.active.as_ref().is_some_and(|(id,_)|id==&self.id){return Err("Catalog request expired.".into());}
        state.early.check(&self.id)?;
        if needs_acceptance{state.ready=Some(self.id.clone());}
        Ok(())
    }
}
fn cancel_request(state:&Arc<std::sync::Mutex<CatalogRequests>>,id:&str)->Result<(),String>{
    let mut state=state.lock().map_err(|_|"Catalog request registry unavailable.")?;
    state.early.remember(id)?;
    if state.ready.as_deref()==Some(id){state.ready=None;}
    if let Some((active,send))=&mut state.active{
        if active.as_str()==id{if let Some(send)=send.take(){let _=send.send(());}}
    }
    Ok(())
}

fn public_ip(ip:IpAddr)->bool{
    match ip{
        IpAddr::V4(v)=>{let [a,b,c,_]=v.octets();!(a==0||a==10||a==127||a>=224||a==169&&b==254||a==172&&(16..=31).contains(&b)||a==192&&(b==168||b==0||b==88&&c==99)||a==100&&(64..=127).contains(&b)||a==198&&(b==18||b==19||b==51&&c==100)||a==203&&b==0&&c==113)}
        IpAddr::V6(v)=>{let s=v.segments();(s[0]&0xe000)==0x2000&&s[0]!=0x2002&&!(s[0]==0x2001&&(s[1]<=0x01ff||s[1]==0xdb8))&&s[0]!=0x3fff}
    }
}
pub(crate) fn public_url(raw:&str)->Result<Url,String>{
    if raw.len()>2048||raw.chars().any(|c|c.is_control()||c.is_whitespace()){return Err("Invalid catalog URL characters or length.".into());}
    let url=Url::parse(raw).map_err(|_|"Invalid catalog URL.")?;
    let host=url.host_str().ok_or("Missing catalog host.")?;
    if url.scheme()!="https"||url.port().is_some()||!url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some()||host.ends_with('.')||!host.contains('.')||host.starts_with('[')||host.parse::<IpAddr>().is_ok()||[".local",".localhost",".internal",".test",".invalid"].iter().any(|suffix|host.ends_with(*suffix)){
        return Err("Catalogs require a public HTTPS hostname without credentials, query or fragment.".into());
    }
    Ok(url)
}
fn safe_component(s:&str)->bool{!s.is_empty()&&s!="."&&s!=".."&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn github_url(repo:&str,reference:&str,path:&str)->Result<Url,String>{
    if repo.len()>200||reference.len()>200||path.len()>512||repo.split('/').count()!=2||!repo.split('/').all(safe_component)||!reference.split('/').all(safe_component)||!path.split('/').all(safe_component)||!path.to_ascii_lowercase().ends_with(".json"){return Err("Invalid private catalog repository, ref or path.".into());}
    let mut url=Url::parse("https://api.github.com/").map_err(|_|"Invalid GitHub endpoint.")?;
    {let mut parts=url.path_segments_mut().map_err(|_|"Invalid GitHub endpoint.")?;parts.pop_if_empty().push("repos").extend(repo.split('/')).push("contents").extend(path.split('/'));}
    url.query_pairs_mut().append_pair("ref",reference);
    Ok(url)
}
async fn public_client(url:&Url)->Result<Client,String>{
    let host=url.host_str().ok_or("Missing host.")?;
    let addresses:Vec<SocketAddr>=tokio::time::timeout(Duration::from_secs(8),tokio::net::lookup_host((host,443))).await.map_err(|_|"Catalog DNS lookup timed out.")?.map_err(|_|"Catalog DNS lookup failed.")?.take(33).collect();
    if addresses.is_empty()||addresses.len()>32||addresses.iter().any(|a|!public_ip(a.ip())){return Err("Catalog host resolves to an unsafe or unsupported address.".into());}
    // Pin the reviewed addresses to the actual HTTPS connection. No proxy or
    // automatic redirect may re-resolve to a private network endpoint.
    Client::builder().no_proxy().resolve_to_addrs(host,&addresses).redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build().map_err(|_|"Catalog HTTP client unavailable.".into())
}
fn credential_location(location:&Location)->Result<String,String>{
    match location{
        Location::Github{repo,reference,path}=>Ok(format!("{:x}",Sha256::digest(github_url(&repo.to_ascii_lowercase(),reference,path)?.as_str().as_bytes()))),
        Location::Public{..}=>Err("Private GitHub location required.".into())
    }
}
fn revoke_cached_location(cache:&mut Cache,config:&std::path::Path,location:&str)->Result<(),String>{
    cache.review=None;
    cache.entries.retain(|entry|entry.location!=location);
    if cache.pending.as_ref().is_some_and(|(_,entry)|entry.location==location){cache.pending=None;}
    private_cache::remove(config,location)
}
fn revoke_cached_scope(cache:&mut Cache,config:&std::path::Path,scope:&str)->Result<(),String>{
    cache.review=None;
    cache.entries.retain(|entry|entry.scope.as_deref()!=Some(scope));
    if cache.pending.as_ref().is_some_and(|(_,entry)|entry.scope.as_deref()==Some(scope)){cache.pending=None;}
    private_cache::revoke_scope(config,scope)
}
/// Serialize global token mutation against fetch and acceptance, preventing
/// an old credential's snapshot from being republished after revocation.
pub(crate) async fn change_global_credential<T:Send+'static>(
    app:&tauri::AppHandle,tokens:&crate::github::ApiTokenState,generation:u64,next:Option<&str>,
    operation:impl FnOnce()->Result<T,String>+Send+'static,
)->Result<T,String>{
    let admission=crate::admit_gui_mutation(app)?;
    let state=app.state::<CatalogFetch>();
    let mut cache=state.0.clone().try_lock_owned().map_err(|_|"Another catalog refresh is active. Retry the credential change after it finishes.")?;
    tokens.require_generation(generation)?;
    cache.review=None;
    let previous=crate::github::api_token(tokens.clone()).await?;
    tokens.require_generation(generation)?;
    {
        let config=app.path().app_config_dir().map_err(|_|"Catalog cache directory unavailable.")?;
        if let Some(old)=previous.as_deref(){revoke_cached_scope(&mut cache,&config,&scope_for(old,"global"))?;}
        // Older versions might have left a baseline for a reused token.
        if let Some(new)=next.filter(|new|Some(*new)!=previous.as_deref()){revoke_cached_scope(&mut cache,&config,&scope_for(new,"global"))?;}
    }
    tauri::async_runtime::spawn_blocking(move||{let _admission=admission;let _cache=cache;operation()}).await.map_err(|_|"Credential worker failed.".to_owned())?
}
fn credential_entry(key:&str)->Result<keyring::Entry,String>{
    keyring::Entry::new("com.livrasand.updainium.catalog",key).map_err(|_|"Catalog credential vault unavailable.".into())
}
fn credential_mode(value:Option<&str>)->Result<&str,String>{
    match value{None|Some("global")=>Ok("global"),Some("dedicated")=>Ok("dedicated"),_=>Err("Invalid catalog credential reference.".into())}
}
async fn catalog_token(tokens:&crate::github::ApiTokenState,location:&Location,mode:&str)->Result<String,String>{
    if mode=="global"{return crate::github::api_token(tokens.clone()).await?.ok_or("Configure an authorized GitHub API token in Settings.".into());}
    let key=credential_location(location)?;
    tauri::async_runtime::spawn_blocking(move||{
        if crate::credential_revocation::blocked(&format!("catalog:{key}"))?{return Err("Catalog credential revoked; reauthorize the subscription.".into());}
        credential_entry(&key)?.get_password().map_err(|_|"Catalog credential unavailable; reauthorize the subscription.".to_owned())
    }).await.map_err(|_|"Catalog credential vault unavailable.".to_owned())?
}
fn github_client()->Result<Client,String>{
    Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build().map_err(|_|"GitHub catalog HTTP client unavailable.".into())
}
fn scope_for(token:&str,mode:&str)->String{
    if mode=="global"{format!("{:x}",Sha256::digest(token.as_bytes()))}
    else{format!("{:x}",Sha256::digest(format!("dedicated:{token}").as_bytes()))}
}
async fn read_body(mut response:reqwest::Response)->Result<String,String>{
    if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err("Catalog exceeds 512 KiB.".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Catalog response interrupted.")?{if chunk.len()>LIMIT.saturating_sub(bytes.len()){return Err("Catalog exceeds 512 KiB.".into());}bytes.extend_from_slice(&chunk);}
    let body=String::from_utf8(bytes).map_err(|_|"Catalog must be UTF-8.")?;
    let json:serde_json::Value=serde_json::from_str(&body).map_err(|_|"Invalid catalog JSON.")?;
    if json["format"].as_str()!=Some("updainium-catalog")||json["version"].as_u64()!=Some(1){return Err("Unsupported catalog format.".into());}
    Ok(body)
}
#[tauri::command]
pub async fn save_catalog_credential(app:tauri::AppHandle,state:tauri::State<'_,CatalogFetch>,location:Location,access_token:String)->Result<(),String>{
    let admission=crate::admit_gui_mutation(&app)?;
    let mut cache=state.0.clone().try_lock_owned().map_err(|_|"Another catalog refresh is active.")?;
    let key=credential_location(&location)?;
    cache.review=None;
    let token=access_token.trim().to_owned();
    if token.is_empty()||token.len()>512||!token.bytes().all(|b|(33..=126).contains(&b)){return Err("Enter a valid GitHub token.".into());}
    let Location::Github{repo,reference,path}=location else{return Err("Private GitHub location required.".into());};
    let response=github_client()?.get(github_url(&repo.to_ascii_lowercase(),&reference,&path)?).header("User-Agent","Updainium").header(ACCEPT,"application/vnd.github.raw+json").bearer_auth(&token).send().await.map_err(|_|"Catalog credential validation failed.".to_owned())?;
    if !response.status().is_success(){return Err(format!("Catalog credential validation failed (HTTP {}).",response.status().as_u16()));}
    read_body(response).await?;
    let config=app.path().app_config_dir().map_err(|_|"Catalog cache directory unavailable.")?;
    private_cache::remove(&config,&key)?;
    let entry_key=key.clone();
    cache.entries.retain(|entry|entry.location!=key);cache.pending=None;
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=admission;let _cache=cache;
        credential_entry(&entry_key)?.set_password(&token).map_err(|_|"Could not save catalog credential.".to_owned())?;
        crate::credential_revocation::authorize(&format!("catalog:{entry_key}"))
    }).await.map_err(|_|"Catalog credential vault unavailable.".to_owned())?
}
#[tauri::command]
pub async fn clear_catalog_credential(app:tauri::AppHandle,state:tauri::State<'_,CatalogFetch>,location:Location,delete_dedicated:Option<bool>)->Result<(),String>{
    let admission=crate::admit_gui_mutation(&app)?;
    let mut cache=state.0.clone().try_lock_owned().map_err(|_|"Another catalog refresh is active.")?;
    let key=credential_location(&location)?;
    cache.review=None;
    cache.entries.retain(|entry|entry.location!=key);cache.pending=None;
    private_cache::remove(&app.path().app_config_dir().map_err(|_|"Catalog cache directory unavailable.")?,&key)?;
    if delete_dedicated==Some(false){return Ok(());}
    tauri::async_runtime::spawn_blocking(move||{let _admission=admission;let _cache=cache;crate::credential_revocation::revoke(&format!("catalog:{key}"))?;match credential_entry(&key)?.delete_credential(){Ok(())|Err(keyring::Error::NoEntry)=>Ok(()),Err(_)=>Err("Could not remove catalog credential; unlock the credential vault and retry.".into())}}).await.map_err(|_|"Catalog credential vault unavailable.".to_owned())?
}
async fn fetch_inner(config:&std::path::Path,state:&CatalogFetch,tokens:&crate::github::ApiTokenState,location:Location,expected_scope:Option<String>,mode:&str,allow_offline:bool,request_id:&str)->Result<CatalogResponse,String>{
    let mut cache=state.0.try_lock().map_err(|_|"Another catalog refresh is active.")?;
    cache.pending=None;cache.review=None;cache.pending_reset=false;
    cache.pending_generation=if mode=="global"&&matches!(&location,Location::Github{..}){Some(tokens.generation()?)}else{None};
    let location_id=match &location{Location::Github{..}=>credential_location(&location)?,Location::Public{url}=>public_url(url)?.to_string()};
    let selected_token=match &location{Location::Github{..}=>match catalog_token(tokens,&location,mode).await{Ok(token)=>Some(token),Err(error)=>{cache.entries.retain(|entry|entry.location!=location_id);private_cache::remove(config,&location_id)?;return Err(error);}},Location::Public{..}=>None};
    let credential=selected_token.as_ref().map(|_|(location.clone(),mode.to_owned()));
    let (url,token,client)=match location{
        Location::Public{url}=>{let url=public_url(&url)?;let client=public_client(&url).await?;(url,None,client)}
        Location::Github{repo,reference,path}=>{
            let url=github_url(&repo.to_ascii_lowercase(),&reference,&path)?;
            (url,selected_token,github_client()?)
        }
    };
    let credential_scope=token.as_deref().map(|t|scope_for(t,mode));
    if expected_scope.is_some()&&expected_scope!=credential_scope{cache.entries.retain(|entry|entry.location!=location_id);private_cache::remove(config,&location_id)?;return Err("Catalog credential changed; preview and reauthorize the subscription.".into());}
    if let Some(scope)=credential_scope.as_deref(){
        let key=format!("{:x}",Sha256::digest(format!("{scope}|{url}").as_bytes()));
        cache.entries.retain(|entry|entry.location!=location_id||entry.scope.as_deref()==Some(scope));
        if !cache.entries.iter().any(|entry|entry.key==key){
            if let Some(stored)=private_cache::read(config,&location_id,scope,&key)?{
                cache.entries.push_back(Entry{key:stored.key,location:stored.location,scope:Some(stored.scope),credential:credential.clone(),body:stored.body,etag:stored.etag.as_deref().and_then(|v|HeaderValue::from_str(v).ok()),modified:stored.modified.as_deref().and_then(|v|HeaderValue::from_str(v).ok())});
                while cache.entries.len()>16{cache.entries.pop_front();}
            }
        }
    }
    let scope=credential_scope.clone();
    let mut result=request_catalog(&mut cache,client,url,token,location_id.clone(),credential_scope,credential,expected_scope.is_some()&&allow_offline,request_id).await;
    if let (Ok(reply),Some(scope))=(&mut result,scope.as_deref()){
        if !reply.stale{
            if let Some(generation)=cache.pending_generation{tokens.require_generation(generation)?;}
            if let Some(baseline)=subscription_baseline(config,&location_id,scope)?{
                match private_cache::find_baseline(config,&location_id,scope,&baseline)?{
                    Some(record)=>reply.previous_body=Some(record.body),
                    None if expected_scope.is_none()=>{reply.previous_body=None;cache.pending_reset=true;},
                    None=>return Err("Reviewed catalog baseline unavailable; reauthorize the subscription.".into()),
                }
            }
            reply.review_revision=Some(private_cache::revision(&reply.body));
        }
    }
    if let Some(scope)=scope.as_deref(){
        if let Err(error)=&result{
            if error=="Catalog access denied or unavailable (HTTP 401)."{revoke_cached_scope(&mut cache,config,scope)?;}
            else if error.starts_with("Catalog access denied"){revoke_cached_location(&mut cache,config,&location_id)?;}
        }
    }
    result
}
// URL and credential selection are exclusively performed by fetch_inner.
// The transport is also exercised against an isolated loopback fixture in tests.
async fn request_catalog(cache:&mut Cache,client:Client,url:Url,token:Option<String>,location_id:String,credential_scope:Option<String>,credential:Option<(Location,String)>,allow_offline:bool,request_id:&str)->Result<CatalogResponse,String>{
    let scope=credential_scope.as_deref().unwrap_or("public");
    let key=format!("{:x}",Sha256::digest(format!("{scope}|{url}").as_bytes()));
    let budget=format!("{:x}",Sha256::digest(format!("{scope}|{}",url.origin().ascii_serialization()).as_bytes()));
    cache.blocked.retain(|_,until|*until>Instant::now());
    if cache.blocked.contains_key(&budget){return Err("Catalog rate limit: retry later.".into());}
    if cache.blocked.len()>=32{return Err("Catalog rate budget is full; retry later.".into());}
    let fallback=|old:Option<&Entry>,warning:&str|old.filter(|_|token.is_none()||allow_offline).map(|e|CatalogResponse{body:e.body.clone(),not_modified:false,stale:true,warning:Some(warning.into()),credential_scope:credential_scope.clone(),previous_body:None,needs_acceptance:false,review_revision:None});
    let shared_budget=if url.host_str()==Some("api.github.com"){Some(crate::provider_http::github_core_budget(token.as_deref().unwrap_or("")))}else{None};
    let _shared_gate=if let Some(key)=shared_budget.as_deref(){Some(crate::provider_http::acquire_rate_budget(key).await?)}else{None};
    let old=cache.entries.iter().find(|e|e.key==key);
    let mut request=client.get(url).header("User-Agent","Updainium").header(ACCEPT,if token.is_some(){"application/vnd.github.raw+json"}else{"application/json"});
    if let Some(t)=token.as_ref(){request=request.bearer_auth(t);}
    if let Some(e)=old{if let Some(v)=&e.etag{request=request.header(IF_NONE_MATCH,v.clone());}if let Some(v)=&e.modified{request=request.header(IF_MODIFIED_SINCE,v.clone());}}
    let response=match request.send().await{
        Ok(response)=>response,
        Err(_)=>return fallback(old,"Catalog request failed or timed out; cached contents.").ok_or("Catalog request failed or timed out.".into())
    };
    let status=response.status();
    if status.as_u16()==304{
        let entry=old.cloned().ok_or("Unexpected catalog 304.")?;
        let private=credential_scope.is_some();
        let reply=CatalogResponse{body:entry.body.clone(),not_modified:true,stale:false,warning:None,credential_scope:credential_scope.clone(),previous_body:None,needs_acceptance:private,review_revision:None};
        if private{cache.pending=Some((request_id.to_owned(),entry));}
        return Ok(reply);
    }
    let retry=crate::provider_http::retry_seconds(response.headers(),crate::external_store::now_ms()/1000);
    if status.as_u16()==429||status.as_u16()==403&&retry.is_some(){
        let seconds=retry.unwrap_or(60).clamp(60,86400);
        cache.blocked.insert(budget,Instant::now()+Duration::from_secs(seconds));
        if let Some(key)=shared_budget.as_deref(){crate::provider_http::mark_blocked(key,seconds)?;}
        return fallback(old,"Catalog rate limit: showing last-known-good contents.").ok_or("Catalog rate limit: retry later.".into());
    }
    if matches!(status.as_u16(),401|403|404){
        cache.entries.retain(|e|e.key!=key&&!(status.as_u16()==401&&credential_scope.is_some()&&e.scope==credential_scope));
        if status.as_u16()==403{cache.blocked.insert(budget,Instant::now()+Duration::from_secs(60));}
        return Err(format!("Catalog access denied or unavailable (HTTP {}).",status.as_u16()));
    }
    if status.is_server_error(){return fallback(old,"Publisher temporarily unavailable; cached contents.").ok_or("Catalog publisher temporarily unavailable.".into());}
    if !status.is_success(){return Err(format!("Catalog HTTP {}. Redirects require explicit URL review.",status.as_u16()));}
    let etag=response.headers().get(ETAG).cloned();let modified=response.headers().get(LAST_MODIFIED).cloned();
    let body=read_body(response).await?;
    let previous_body=cache.entries.iter().find(|entry|entry.key==key).map(|entry|entry.body.clone());
    cache.pending=Some((request_id.to_owned(),Entry{key,location:location_id,scope:credential_scope.clone(),credential,body:body.clone(),etag,modified}));
    Ok(CatalogResponse{body,not_modified:false,stale:false,warning:None,credential_scope,previous_body,needs_acceptance:true,review_revision:None})
}
#[tauri::command]
pub async fn fetch_shared_catalog(app:tauri::AppHandle,state:tauri::State<'_,CatalogFetch>,tokens:tauri::State<'_,crate::github::ApiTokenState>,location:Location,request_id:String,expected_scope:Option<String>,credential_ref:Option<String>,allow_offline:Option<bool>)->Result<CatalogResponse,String>{
    let _admission=crate::admit_gui_mutation(&app)?;
    let mode=credential_mode(credential_ref.as_deref())?;
    if matches!(&location,Location::Public{..})&&mode!="global"{return Err("Public catalogs cannot use private credentials.".into());}
    let reviewed_location=location.clone();
    let config=app.path().app_config_dir().map_err(|_|"Catalog cache directory unavailable.")?;
    let (guard,mut receive)=RequestGuard::start(&state.1,&request_id,false)?;
    let response=tokio::select!{
        result=tokio::time::timeout(Duration::from_secs(35),fetch_inner(&config,&state,&tokens,location,expected_scope,mode,allow_offline==Some(true),&request_id))=>result.map_err(|_|"Catalog refresh timed out.".to_owned())?,
        _=&mut receive=>Err("Catalog refresh cancelled.".into())
    }?;
    guard.check()?;
    if let Some(scope)=response.credential_scope.as_deref(){
        let current=tokio::select!{
            result=tokio::time::timeout(Duration::from_secs(5),catalog_token(tokens.inner(),&reviewed_location,mode))=>result.map_err(|_|"Credential check timed out.")?,
            _=&mut receive=>return Err("Catalog refresh cancelled.".into())
        };
        let location_id=credential_location(&reviewed_location)?;
        match current{
            Ok(current) if scope_for(&current,mode)==scope=>(),
            Ok(_)=>{let mut cache=state.0.lock().await;revoke_cached_location(&mut cache,&config,&location_id)?;return Err("Catalog credential changed; preview and reauthorize the subscription.".into());},
            Err(error)=>{let mut cache=state.0.lock().await;revoke_cached_location(&mut cache,&config,&location_id)?;return Err(error);}
        }
    }
    guard.ready(response.needs_acceptance)?;
    Ok(response)
}
#[tauri::command]
pub async fn accept_shared_catalog(app:tauri::AppHandle,state:tauri::State<'_,CatalogFetch>,tokens:tauri::State<'_,crate::github::ApiTokenState>,request_id:String)->Result<(),String>{
    let admission=crate::admit_gui_mutation(&app)?;
    let (guard,mut receive)=RequestGuard::start(&state.1,&request_id,true)?;
    let mut cache=state.0.clone().try_lock_owned().map_err(|_|"Another catalog refresh is active.")?;
    if !cache.pending.as_ref().is_some_and(|(id,_)|id==&request_id){return Err("Catalog preview expired; refresh again.".into());}
    let (_,entry)=cache.pending.take().ok_or("Catalog preview expired.")?;
    if let Some((location,mode))=&entry.credential{
        let generation=cache.pending_generation;let reset_baseline=cache.pending_reset;
        if let Some(value)=generation{tokens.require_generation(value)?;}
        let config=app.path().app_config_dir().map_err(|_|"Catalog cache directory unavailable.")?;
        let token=tokio::select!{
            result=tokio::time::timeout(Duration::from_secs(5),catalog_token(tokens.inner(),location,mode))=>result.map_err(|_|"Credential check timed out.")?,
            _=&mut receive=>return Err("Catalog acceptance cancelled.".into())
        };
        match token{
            Ok(token) if entry.scope.as_deref()==Some(scope_for(&token,mode).as_str())=>(),
            Ok(_)=>{revoke_cached_location(&mut cache,&config,&entry.location)?;return Err("Catalog credential changed; preview and reauthorize the subscription.".into());},
            Err(error)=>{revoke_cached_location(&mut cache,&config,&entry.location)?;return Err(error);}
        }
        let stored=private_cache::Stored{schema:1,location:entry.location.clone(),scope:entry.scope.clone().ok_or("Missing private catalog scope.")?,key:entry.key.clone(),body:entry.body.clone(),etag:entry.etag.as_ref().and_then(|v|v.to_str().ok()).map(str::to_owned),modified:entry.modified.as_ref().and_then(|v|v.to_str().ok()).map(str::to_owned)};
        return tauri::async_runtime::spawn_blocking(move||{
            let _admission=admission;
            guard.check()?;
            private_cache::write(&config,&stored)?;
            cache.review=Some(PrivateReview{request_id,entry:entry.clone(),generation,reset_baseline,expires:Instant::now()+Duration::from_secs(60)});
            commit_entry(&mut cache,entry);
            Ok(())
        }).await.map_err(|_|"Private catalog cache worker failed.")?;
    }
    guard.check()?;
    commit_entry(&mut cache,entry);
    Ok(())
}
fn private_subscription<'a>(root:&'a serde_json::Value,location:&str,scope:&str)->Result<Option<&'a serde_json::Value>,String>{
    let Some(rows)=root["plugins"]["sharedCatalogs"].as_array()else{return Ok(None)};
    if rows.len()>16{return Err("Invalid catalog subscription list.".into());}
    let mut found=None;
    for row in rows{
        if row["credentialScope"].as_str()!=Some(scope){continue;}
        let Ok(loc)=serde_json::from_value::<Location>(row["location"].clone())else{continue};
        if credential_location(&loc).ok().as_deref()==Some(location){
            if found.is_some(){return Err("Ambiguous private catalog subscription.".into());}
            found=Some(row);
        }
    }
    Ok(found)
}
fn settings_root(config:&std::path::Path)->Result<serde_json::Value,String>{
    match crate::external_store::read_settings(config)?{
        Some(raw)=>serde_json::from_str(&raw).map_err(|_|"Invalid catalog settings.".into()),
        None=>Ok(serde_json::Value::Null)
    }
}
fn subscription_baseline(config:&std::path::Path,location:&str,scope:&str)->Result<Option<String>,String>{
    let root=settings_root(config)?;
    Ok(private_subscription(&root,location,scope)?.and_then(|row|row["baselineRevision"].as_str()).map(str::to_owned))
}
pub(crate) async fn guard_catalog_commit(app:&tauri::AppHandle,review:CatalogCommitReview)->Result<CatalogCommitGuard,String>{
    let state=app.state::<CatalogFetch>();
    let cache=state.0.clone().try_lock_owned().map_err(|_|"Catalog authorization changed or another refresh is active; review again.")?;
    let tokens=app.state::<crate::github::ApiTokenState>().inner().clone();
    let guard=CatalogCommitGuard{cache,review,tokens};
    guard.current()?;
    Ok(guard)
}
impl CatalogCommitGuard{
    fn current(&self)->Result<&PrivateReview,String>{
        let review=self.cache.review.as_ref().filter(|value|value.request_id==self.review.request_id&&value.expires>Instant::now())
            .ok_or("Private catalog review expired; refresh again.")?;
        if let Some(generation)=review.generation{self.tokens.require_generation(generation)?;}
        Ok(review)
    }
    pub(crate) fn commit<T>(&self,commit:impl FnOnce()->Result<T,String>)->Result<T,String>{
        let review=self.current()?;
        match review.generation{Some(generation)=>self.tokens.with_generation(generation,commit),None=>commit()}
    }
    /// Run under the settings CAS and native cache lease. The old baseline
    /// stays intact until settings point to the newly staged exact revision.
    pub(crate) fn prepare(&self,config:&std::path::Path,content:&str)->Result<(),String>{
        let review=self.current()?;
        let entry=&review.entry;
        let scope=entry.scope.as_deref().ok_or("Missing private catalog credential scope.")?;
        if !self.review.baseline{return Ok(());}
        let proposed:serde_json::Value=serde_json::from_str(content).map_err(|_|"Invalid proposed catalog settings.")?;
        let row=private_subscription(&proposed,&entry.location,scope)?.ok_or("Reviewed private catalog subscription unavailable.")?;
        let revision=private_cache::revision(&entry.body);
        let body:serde_json::Value=serde_json::from_str(&entry.body).map_err(|_|"Invalid reviewed catalog.")?;
        if row["baselineRevision"].as_str()!=Some(revision.as_str())||row["catalogId"]!=body["id"]{
            return Err("Private catalog baseline differs from the reviewed snapshot.".into());
        }
        let old=if review.reset_baseline{None}else{subscription_baseline(config,&entry.location,scope)?};
        let stored=private_cache::Stored{schema:1,location:entry.location.clone(),scope:scope.into(),key:entry.key.clone(),body:entry.body.clone(),etag:None,modified:None};
        private_cache::stage_baseline(config,&stored,old.as_deref())?;
        self.current()?;
        Ok(())
    }
}
fn notification_count(row:&serde_json::Value,revision:&str,count:u64)->Result<u64,String>{
    let intent=&row["notificationIntent"];
    if row["notifyNew"]!=true||intent["state"]!="uncertain"||intent["revision"].as_str()!=Some(revision)||intent["count"].as_u64()!=Some(count)||!(1..=1000).contains(&count)||revision.len()!=64||!revision.bytes().all(|b|b.is_ascii_hexdigit()){
        return Err("Catalog notification intent changed; review again.".into());
    }
    Ok(count)
}
#[tauri::command]
pub(crate) async fn handoff_catalog_notification(app:tauri::AppHandle,location:Location,revision:String,count:u64,review:Option<CatalogCommitReview>)->Result<(),String>{
    let admission=crate::admit_gui_mutation(&app)?;
    let guard=match (&location,review){
        (Location::Github{..},Some(review))=>Some(guard_catalog_commit(&app,review).await?),
        (Location::Public{..},None)=>None,
        _=>return Err("Exact catalog authorization required.".into())
    };
    tauri::async_runtime::spawn_blocking(move||{
        use tauri_plugin_notification::NotificationExt;
        let _admission=admission;
        let config=app.path().app_config_dir().map_err(|_|"Catalog settings unavailable.")?;
        let _settings=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Settings transaction unavailable.")?;
        let root=settings_root(&config)?;
        let deliver=||->Result<(),String>{
            if app.notification().permission_state().map_err(|_|"Notification permission unavailable.")?!=tauri::plugin::PermissionState::Granted{
                return Err("Notification permission unavailable.".into());
            }
            app.notification().builder().title("Updainium catalogs").body(format!("{count} new catalog entries are available for review.")).show().map_err(|_|"Catalog notification handoff failed.".into())
        };
        match (&location,&guard){
            (Location::Github{..},Some(guard))=>{
                let review=guard.current()?;
                let entry=&review.entry;
                let id=credential_location(&location)?;
                if entry.location!=id{return Err("Private notification location changed.".into());}
                let scope=entry.scope.as_deref().ok_or("Private notification scope unavailable.")?;
                let row=private_subscription(&root,&id,scope)?.ok_or("Private subscription unavailable.")?;
                let baseline=private_cache::revision(&entry.body);
                if row["baselineRevision"].as_str()!=Some(baseline.as_str()){return Err("Private notification baseline changed.".into());}
                notification_count(row,&revision,count)?;
                guard.commit(deliver)
            },
            (Location::Public{url},None)=>{
                let url=public_url(url)?.to_string();
                let rows=root["plugins"]["sharedCatalogs"].as_array().filter(|v|v.len()<=16).ok_or("Catalog subscriptions unavailable.")?;
                let mut matches=rows.iter().filter(|row|matches!(serde_json::from_value::<Location>(row["location"].clone()),Ok(Location::Public{url:raw}) if public_url(&raw).ok().is_some_and(|v|v.as_str()==url)));
                let row=matches.next().ok_or("Catalog subscription unavailable.")?;
                if matches.next().is_some(){return Err("Ambiguous catalog subscription.".into());}
                notification_count(row,&revision,count)?;
                deliver()
            },
            _=>Err("Invalid catalog notification authorization.".into())
        }
    }).await.map_err(|_|"Catalog notification worker failed.".to_owned())?
}
fn commit_entry(cache:&mut Cache,entry:Entry){
    cache.entries.retain(|old|old.key!=entry.key);cache.entries.push_back(entry);
    while cache.entries.len()>16{cache.entries.pop_front();}
}
#[tauri::command]
pub async fn cancel_shared_catalog(state:tauri::State<'_,CatalogFetch>,request_id:String)->Result<bool,String>{
    cancel_request(&state.1,&request_id)?;
    let mut cache=state.0.lock().await;
    if cache.pending.as_ref().is_some_and(|(id,_)|id==&request_id){cache.pending=None;}
    if cache.review.as_ref().is_some_and(|review|review.request_id==request_id){cache.review=None;}
    Ok(true)
}
#[cfg(test)]
mod tests{
    #[test]fn notification_handoff_requires_exact_durable_intent_and_consent(){
        let revision="a".repeat(64);
        let row=serde_json::json!({"notifyNew":true,"notificationIntent":{"state":"uncertain","revision":revision,"count":3}});
        assert_eq!(super::notification_count(&row,&revision,3).unwrap(),3);
        assert!(super::notification_count(&row,&revision,4).is_err());
        let mut denied=row.clone();denied["notifyNew"]=false.into();
        assert!(super::notification_count(&denied,&revision,3).is_err());
        denied=row;denied["notificationIntent"]["state"]="pending".into();
        assert!(super::notification_count(&denied,&revision,3).is_err());
    }
    #[test]fn catalog_cancel_and_accept_are_bound_to_completed_request(){
        let registry=std::sync::Arc::new(std::sync::Mutex::new(super::CatalogRequests::default()));
        super::cancel_request(&registry,"early").unwrap();
        assert!(super::RequestGuard::start(&registry,"early",false).is_err());
        let (fetch,mut cancelled)=super::RequestGuard::start(&registry,"first",false).unwrap();
        assert!(super::RequestGuard::start(&registry,"first",true).is_err());
        super::cancel_request(&registry,"first").unwrap();
        assert!(cancelled.try_recv().is_ok());
        assert!(fetch.ready(true).is_err());
        assert!(super::RequestGuard::start(&registry,"other",false).is_err());
        drop(fetch);
        assert!(super::RequestGuard::start(&registry,"first",true).is_err());
        let (fetch,_)=super::RequestGuard::start(&registry,"second",false).unwrap();
        fetch.ready(true).unwrap();drop(fetch);
        let (accept,_)=super::RequestGuard::start(&registry,"second",true).unwrap();
        assert!(accept.check().is_ok());drop(accept);
        assert!(super::RequestGuard::start(&registry,"second",true).is_err());
        let (fetch,_)=super::RequestGuard::start(&registry,"third",false).unwrap();
        fetch.ready(true).unwrap();drop(fetch);
        super::cancel_request(&registry,"third").unwrap();
        assert!(super::RequestGuard::start(&registry,"third",true).is_err());
    }
    use super::*;
    fn fixture(status:&str,headers:&str,body:&str)->(Url,std::thread::JoinHandle<String>){
        use std::io::{Read,Write};
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr=listener.local_addr().unwrap();
        let reply=format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n{body}",body.len());
        let task=std::thread::spawn(move||{
            let (mut socket,_)=listener.accept().unwrap();socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request=Vec::new();let mut buf=[0u8;1024];
            while !request.ends_with(b"\r\n\r\n"){let n=socket.read(&mut buf).unwrap();if n==0{break;}request.extend_from_slice(&buf[..n]);assert!(request.len()<16384);}
            socket.write_all(reply.as_bytes()).unwrap();String::from_utf8(request).unwrap()
        });
        (Url::parse(&format!("http://{addr}/catalog")).unwrap(),task)
    }
    #[test]fn mocked_transport_conditional_auth_and_cache_isolation(){
        tauri::async_runtime::block_on(async{
            let mut cache=Cache::default();
            let client=Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(4)).build().unwrap();
            let json=r#"{"format":"updainium-catalog","version":1,"id":"demo"}"#;
            let (url,task)=fixture("200 OK","ETag: \"fixture\"\r\n",json);
            let scope=Some("scope-a".to_owned());
            let result=request_catalog(&mut cache,client.clone(),url.clone(),Some("synthetic-token".into()),"location".into(),scope.clone(),None,true,"one").await.unwrap();
            assert!(result.needs_acceptance);assert!(cache.entries.is_empty());
            assert!(task.join().unwrap().to_ascii_lowercase().contains("authorization: bearer synthetic-token"));
            let (_,mut entry)=cache.pending.take().unwrap();
            let (next,task)=fixture("304 Not Modified","","");
            entry.key=format!("{:x}",Sha256::digest(format!("scope-a|{next}").as_bytes()));cache.entries.push_back(entry);
            let result=request_catalog(&mut cache,client.clone(),next,Some("synthetic-token".into()),"location".into(),scope.clone(),None,true,"two").await.unwrap();
            assert!(result.not_modified);assert_eq!(result.body,json);assert!(task.join().unwrap().to_ascii_lowercase().contains("if-none-match: \"fixture\""));
            let (next,task)=fixture("304 Not Modified","","");
            assert!(request_catalog(&mut cache,client.clone(),next,Some("other-token".into()),"location".into(),Some("scope-b".into()),None,true,"three").await.is_err());
            assert!(!task.join().unwrap().to_ascii_lowercase().contains("if-none-match"));
            let (next,task)=fixture("401 Unauthorized","","");
            assert!(request_catalog(&mut cache,client,next,Some("synthetic-token".into()),"location".into(),scope,None,true,"four").await.is_err());
            task.join().unwrap();assert!(cache.entries.is_empty());
        });
    }
    #[test]fn dedicated_credential_identity_is_location_bound(){
        let a=Location::Github{repo:"Owner/Repo".into(),reference:"main".into(),path:"catalog.json".into()};
        let b=Location::Github{repo:"owner/repo".into(),reference:"main".into(),path:"catalog.json".into()};
        let c=Location::Github{repo:"owner/repo".into(),reference:"other".into(),path:"catalog.json".into()};
        assert_eq!(credential_location(&a).unwrap(),credential_location(&b).unwrap());
        assert_ne!(credential_location(&a).unwrap(),credential_location(&c).unwrap());
        assert_ne!(scope_for("test-token","global"),scope_for("test-token","dedicated"));
        assert!(credential_mode(Some("other")).is_err());
    }
    #[test]fn reject_nonpublic_and_unsafe_catalog_endpoints(){
        for value in ["127.0.0.1","10.0.0.1","100.64.0.1","169.254.169.254","192.0.2.1","::1","fc00::1","::ffff:127.0.0.1","2001:db8::1"]{assert!(!public_ip(value.parse().unwrap()),"{value}");}
        assert!(public_ip("8.8.8.8".parse().unwrap()));assert!(public_ip("2606:4700::1111".parse().unwrap()));
        for value in ["http://example.com/a","https://127.0.0.1/a","https://x.local/a","https://user@example.com/a","https://example.com/a?token=x","https://example.com:8443/a"]{assert!(public_url(value).is_err(),"{value}");}
        assert!(public_url("https://example.com/catalog.json").is_ok());
        let url=github_url("owner/repo","feature/catalog","feeds/main.json").unwrap();
        assert_eq!(url.as_str(),"https://api.github.com/repos/owner/repo/contents/feeds/main.json?ref=feature%2Fcatalog");
        assert!(github_url("owner/repo","main","../secrets.json").is_err());
    }
}
