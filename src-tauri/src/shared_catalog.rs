use reqwest::{Client,Url,header::{ACCEPT,ETAG,IF_NONE_MATCH,LAST_MODIFIED,IF_MODIFIED_SINCE,HeaderValue}};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::{collections::{VecDeque,HashMap},net::{IpAddr,SocketAddr},time::{Duration,Instant}};
use tokio::sync::Mutex;

const LIMIT:usize=512*1024;
#[derive(Clone,Deserialize)]
#[serde(tag="kind",rename_all="lowercase",deny_unknown_fields)]
pub enum Location{Public{url:String},Github{repo:String,#[serde(rename="ref")]reference:String,path:String}}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub struct CatalogResponse{body:String,not_modified:bool,stale:bool,warning:Option<String>,credential_scope:Option<String>}
struct Entry{key:String,body:String,etag:Option<HeaderValue>,modified:Option<HeaderValue>}
#[derive(Default)]
struct Cache{entries:VecDeque<Entry>,blocked:HashMap<String,Instant>}
#[derive(Default)]
pub struct CatalogFetch(Mutex<Cache>,std::sync::Mutex<Option<(String,tokio::sync::oneshot::Sender<()>)>>);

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
async fn fetch_inner(state:&CatalogFetch,tokens:&crate::github::ApiTokenState,location:Location,expected_scope:Option<String>)->Result<CatalogResponse,String>{
    let mut cache=state.0.try_lock().map_err(|_|"Another catalog refresh is active.")?;
    let (url,token,client)=match location{
        Location::Public{url}=>{let url=public_url(&url)?;let client=public_client(&url).await?;(url,None,client)}
        Location::Github{repo,reference,path}=>{
            let url=github_url(&repo,&reference,&path)?;
            let token=crate::github::api_token(tokens.clone()).await?.ok_or("Configure an authorized GitHub API token in Settings.")?;
            let client=Client::builder().redirect(reqwest::redirect::Policy::none()).connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(20)).build().map_err(|_|"GitHub catalog HTTP client unavailable.")?;
            (url,Some(token),client)
        }
    };
    let credential_scope=token.as_deref().map(|t|format!("{:x}",Sha256::digest(t.as_bytes())));
    if expected_scope.is_some()&&expected_scope!=credential_scope{return Err("Catalog credential changed; preview and reauthorize the subscription.".into());}
    let scope=credential_scope.as_deref().unwrap_or("public");
    let key=format!("{:x}",Sha256::digest(format!("{scope}|{url}").as_bytes()));
    let budget=format!("{:x}",Sha256::digest(format!("{scope}|{}",url.origin().ascii_serialization()).as_bytes()));
    cache.blocked.retain(|_,until|*until>Instant::now());
    if cache.blocked.contains_key(&budget){return Err("Catalog rate limit: retry later.".into());}
    if cache.blocked.len()>=32{return Err("Catalog rate budget is full; retry later.".into());}
    let fallback=|old:Option<&Entry>,warning:&str|old.map(|e|CatalogResponse{body:e.body.clone(),not_modified:false,stale:true,warning:Some(warning.into()),credential_scope:credential_scope.clone()});
    let old=cache.entries.iter().find(|e|e.key==key);
    let mut request=client.get(url).header("User-Agent","Updainium").header(ACCEPT,if token.is_some(){"application/vnd.github.raw+json"}else{"application/json"});
    if let Some(t)=token.as_ref(){request=request.bearer_auth(t);}
    if let Some(e)=old{if let Some(v)=&e.etag{request=request.header(IF_NONE_MATCH,v.clone());}if let Some(v)=&e.modified{request=request.header(IF_MODIFIED_SINCE,v.clone());}}
    let mut response=match request.send().await{
        Ok(response)=>response,
        Err(_)=>return fallback(old,"Catalog request failed or timed out; cached contents.").ok_or("Catalog request failed or timed out.".into())
    };
    let status=response.status();
    if status.as_u16()==304{return old.map(|e|CatalogResponse{body:e.body.clone(),not_modified:true,stale:false,warning:None,credential_scope:credential_scope.clone()}).ok_or("Unexpected catalog 304.".into());}
    if matches!(status.as_u16(),401|403|404){
        cache.entries.retain(|e|e.key!=key);
        if status.as_u16()==403{cache.blocked.insert(budget,Instant::now()+Duration::from_secs(60));}
        return Err(format!("Catalog access denied or unavailable (HTTP {}).",status.as_u16()));
    }
    if status.as_u16()==429{let seconds=response.headers().get("retry-after").and_then(|v|v.to_str().ok()).and_then(|v|v.parse::<u64>().ok()).unwrap_or(60).clamp(60,86400);cache.blocked.insert(budget,Instant::now()+Duration::from_secs(seconds));return Err("Catalog rate limit: retry later.".into());}
    if status.is_server_error(){return fallback(old,"Publisher temporarily unavailable; cached contents.").ok_or("Catalog publisher temporarily unavailable.".into());}
    if !status.is_success(){return Err(format!("Catalog HTTP {}. Redirects require explicit URL review.",status.as_u16()));}
    let etag=response.headers().get(ETAG).cloned();let modified=response.headers().get(LAST_MODIFIED).cloned();
    if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err("Catalog exceeds 512 KiB.".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Catalog response interrupted.")?{if chunk.len()>LIMIT.saturating_sub(bytes.len()){return Err("Catalog exceeds 512 KiB.".into());}bytes.extend_from_slice(&chunk);}
    let body=String::from_utf8(bytes).map_err(|_|"Catalog must be UTF-8.")?;
    let json:serde_json::Value=serde_json::from_str(&body).map_err(|_|"Invalid catalog JSON.")?;
    if json["format"].as_str()!=Some("updainium-catalog")||json["version"].as_u64()!=Some(1){return Err("Unsupported catalog format.".into());}
    cache.entries.retain(|e|e.key!=key);cache.entries.push_back(Entry{key,body:body.clone(),etag,modified});while cache.entries.len()>4{cache.entries.pop_front();}
    Ok(CatalogResponse{body,not_modified:false,stale:false,warning:None,credential_scope})
}
struct RequestGuard<'a>{state:&'a CatalogFetch,id:String}
impl Drop for RequestGuard<'_>{fn drop(&mut self){if let Ok(mut active)=self.state.1.lock(){if active.as_ref().is_some_and(|(id,_)|id==&self.id){*active=None;}}}}
#[tauri::command]
pub async fn fetch_shared_catalog(state:tauri::State<'_,CatalogFetch>,tokens:tauri::State<'_,crate::github::ApiTokenState>,location:Location,request_id:String,expected_scope:Option<String>)->Result<CatalogResponse,String>{
    if !crate::external::valid_id(&request_id){return Err("Invalid catalog request identity.".into());}
    let (send,receive)=tokio::sync::oneshot::channel();
    {let mut active=state.1.lock().map_err(|_|"Catalog request registry unavailable.")?;if active.is_some(){return Err("Another catalog refresh is active.".into());}*active=Some((request_id.clone(),send));}
    let _guard=RequestGuard{state:state.inner(),id:request_id};
    let response=tokio::select!{
        result=tokio::time::timeout(Duration::from_secs(35),fetch_inner(&state,&tokens,location,expected_scope))=>result.map_err(|_|"Catalog refresh timed out.".to_owned())?,
        _=receive=>Err("Catalog refresh cancelled.".into())
    }?;
    if let Some(scope)=response.credential_scope.as_deref(){
        let current=tokio::time::timeout(Duration::from_secs(5),crate::github::api_token(tokens.inner().clone())).await.map_err(|_|"Credential check timed out.")??;
        if current.as_deref().map(|t|format!("{:x}",Sha256::digest(t.as_bytes()))).as_deref()!=Some(scope){return Err("Catalog credential changed; preview and reauthorize the subscription.".into());}
    }
    Ok(response)
}
#[tauri::command]
pub fn cancel_shared_catalog(state:tauri::State<'_,CatalogFetch>,request_id:String)->Result<bool,String>{
    let mut active=state.1.lock().map_err(|_|"Catalog request registry unavailable.")?;
    if active.as_ref().is_some_and(|(id,_)|id==&request_id){
        if let Some((_,send))=active.take(){return Ok(send.send(()).is_ok());}
    }
    Ok(false)
}
#[cfg(test)]
mod tests{
    use super::*;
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
