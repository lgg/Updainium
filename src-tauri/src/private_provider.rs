use reqwest::{Client, Url, RequestBuilder, Response, header::{ACCEPT,LOCATION,RANGE,IF_RANGE}};
use serde::{Deserialize,Serialize};
use std::{time::Duration,collections::HashMap,sync::{Arc,Weak,Mutex,OnceLock,atomic::{AtomicU64,Ordering}}};
use crate::github::{self,ApiTokenState};

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="lowercase")]
pub enum Provider { Github, Gitlab, Gitea }

#[derive(Clone,Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct PrivateAccess { pub provider:Provider, pub repository_url:String }

#[derive(Clone)]
pub struct Scope { provider:Provider, origin:Url, api:Url, repository:Url }
pub struct Credential { pub provider:Provider, pub token:String }
#[derive(Serialize,Deserialize)]
struct Saved { account:String, token:String }
#[derive(Serialize)]
pub struct Account { account:String }

fn valid_https(value:&str)->Result<Url,String>{
    let url=Url::parse(value).map_err(|_|"Invalid provider URL.")?;
    if url.scheme()!="https"||url.host_str().is_none()||!url.username().is_empty()||url.password().is_some()||url.fragment().is_some(){
        return Err("Provider URLs require HTTPS without embedded credentials.".into());
    }
    Ok(url)
}
fn origin(value:&str)->Result<Url,String>{
    let url=valid_https(value)?;
    if url.path()!="/"||url.query().is_some(){return Err("Enter the HTTPS origin only, without a path or query.".into());}
    Ok(url)
}
fn valid_part(value:&str)->bool{
    !value.is_empty()&&value.len()<=256&&value!="."&&value!=".."&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
fn valid_token(token:&str)->bool{
    !token.is_empty()&&token.len()<=4096&&token.bytes().all(|b|(33..=126).contains(&b))
}
fn api_root(provider:Provider,base:&Url)->Result<Url,String>{
    if provider!=Provider::Github&&matches!(base.host_str(),Some("github.com"|"api.github.com")){return Err("GitHub hosts require the GitHub provider.".into());}
    match provider{
        Provider::Github=>{
            if base.host_str()!=Some("github.com")||base.port().is_some(){return Err("GitHub private access currently supports github.com only.".into());}
            Url::parse("https://api.github.com/").map_err(|_|"Invalid GitHub API URL.".into())
        }
        Provider::Gitlab=>base.join("api/v4/").map_err(|_|"Invalid GitLab API URL.".into()),
        Provider::Gitea=>base.join("api/v1/").map_err(|_|"Invalid Gitea API URL.".into()),
    }
}
impl Scope{
    pub fn from_access(access:&PrivateAccess)->Result<Self,String>{
        let repository=valid_https(&access.repository_url)?;
        if repository.query().is_some(){return Err("Private repository URL must not contain a query.".into());}
        let parts:Vec<_>=repository.path().trim_matches('/').split('/').collect();
        if parts.len()<2||parts.len()>16||!parts.iter().all(|part|valid_part(part))||
            (access.provider!=Provider::Gitlab&&parts.len()!=2){
            return Err("Invalid private repository identity.".into());
        }
        let base=origin(&repository.origin().ascii_serialization())?;
        let mut api=api_root(access.provider,&base)?;
        {
            let mut segments=api.path_segments_mut().map_err(|_|"Invalid provider API base.")?;
            segments.pop_if_empty();
            if access.provider==Provider::Gitlab{segments.push("projects").push(&parts.join("/"));}
            else{segments.push("repos").extend(parts.iter().copied());}
        }
        Ok(Self{provider:access.provider,origin:base,api,repository})
    }
    fn api_suffix<'a>(&self,url:&'a Url)->Option<&'a str>{
        if self.api.origin()!=url.origin(){return None;}
        let base=self.api.path();
        let path=url.path();
        if self.provider==Provider::Github{
            if path.len()<base.len()||!path.get(..base.len())?.eq_ignore_ascii_case(base){return None;}
            return path.get(base.len()..).filter(|suffix|suffix.is_empty()||suffix.starts_with('/'));
        }
        // Percent-encoded path separators in GitLab project identity are case-insensitive.
        if self.provider==Provider::Gitlab{
            let normalized=|s:&str|s.replace("%2f","%2F");
            if normalized(path.get(..base.len())?)!=normalized(base){return None;}
            return path.get(base.len()..).filter(|suffix|suffix.is_empty()||suffix.starts_with('/'));
        }
        path.strip_prefix(base).filter(|suffix|suffix.is_empty()||suffix.starts_with('/'))
    }
    pub fn validate_metadata(&self,url:&Url)->Result<(),String>{
        let mut keys=std::collections::HashSet::new();
        if url.query_pairs().any(|(key,value)|{
            let max=match key.as_ref(){"page"=>1000,"per_page"|"limit"=>100,_=>return true};
            !keys.insert(key.into_owned())||!value.parse::<u32>().is_ok_and(|n|n>0&&n<=max)
        }){
            return Err("Unsupported private provider query parameter.".into());
        }
        let suffix=self.api_suffix(url).ok_or("Private provider API does not match the tracked repository.")?;
        let valid_tag=|tag:&str|!tag.is_empty()&&tag.len()<=3072&&!tag.contains('/')&&!tag.contains("%25")&&!tag.to_ascii_lowercase().contains("%5c");
        if suffix.is_empty()||suffix=="/releases"||suffix.strip_prefix("/releases/tags/").is_some_and(valid_tag)||
            (self.provider==Provider::Gitlab&&suffix.strip_prefix("/releases/").is_some_and(valid_tag)){Ok(())}
        else{Err("Unsupported private repository metadata endpoint.".into())}
    }
    pub(crate) fn is_gitea(&self)->bool{self.provider==Provider::Gitea}
    fn gitea_asset_id(&self,url:&Url)->Option<u64>{
        if !self.is_gitea(){return None;}
        let suffix=self.api_suffix(url)?.strip_prefix("/releases/")?;
        let (release,asset)=suffix.split_once("/assets/")?;
        let number=|v:&str|if !v.is_empty()&&!v.starts_with('0')&&v.bytes().all(|b|b.is_ascii_digit()){v.parse::<u64>().ok().filter(|id|*id<=i64::MAX as u64)}else{None};
        number(release)?;
        number(asset)
    }
    /// Build asset metadata endpoints from IDs in an authenticated, scoped
    /// release response, never from a provider-supplied cross-origin URL.
    pub(crate) fn prepare_release_payload(&self,payload:&mut serde_json::Value){
        if !self.is_gitea(){return;}
        let valid_id=|v:&serde_json::Value|v.as_u64().filter(|id|*id>0&&*id<=i64::MAX as u64);
        let normalize=|release:&mut serde_json::Value|{
            let release_id=valid_id(&release["id"]);
            let Some(assets)=release.get_mut("assets").and_then(|v|v.as_array_mut())else{return;};
            for asset in assets{
                let Some(row)=asset.as_object_mut()else{continue;};
                row.remove("url");
                let Some((release_id,asset_id))=release_id.zip(row.get("id").and_then(valid_id))else{continue;};
                let mut url=self.api.clone();
                let Ok(mut segments)=url.path_segments_mut()else{continue;};
                segments.pop_if_empty().push("releases").push(&release_id.to_string()).push("assets").push(&asset_id.to_string());
                drop(segments);
                row.insert("url".into(),serde_json::Value::String(url.to_string()));
            }
        };
        if let Some(releases)=payload.as_array_mut(){for release in releases{normalize(release);}}else{normalize(payload);}
    }
    pub fn validate_asset(&self,url:&Url)->Result<(),String>{
        let lower=url.path().to_ascii_lowercase();
        if url.query().is_some()||url.fragment().is_some()||!url.username().is_empty()||url.password().is_some()||
            lower.contains("%25")||lower.contains("%5c")||lower.contains("%00")||lower.contains("%2e%2e"){
            return Err("Private asset endpoints must not contain credentials or query parameters.".into());
        }
        let allowed=match self.provider{
            Provider::Github=>self.api_suffix(url).and_then(|suffix|suffix.strip_prefix("/releases/assets/"))
                .is_some_and(|id|!id.starts_with('0')&&id.len()<=19&&id.bytes().all(|b|b.is_ascii_digit())&&id.parse::<u64>().is_ok_and(|v|v>0&&v<=i64::MAX as u64)),
            Provider::Gitlab=>{
                let api=self.api_suffix(url).and_then(|suffix|suffix.strip_prefix("/releases/")).is_some_and(|suffix|suffix.split_once("/downloads/").is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty()));
                let web=url.origin()==self.origin.origin()&&url.path().strip_prefix(self.repository.path().trim_end_matches('/')).and_then(|suffix|suffix.strip_prefix("/-/releases/")).is_some_and(|suffix|suffix.split_once("/downloads/").is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty()));
                api||web
            },
            Provider::Gitea=>self.gitea_asset_id(url).is_some()||
                url.origin()==self.origin.origin()&&url.path().strip_prefix(self.repository.path().trim_end_matches('/')).and_then(|suffix|suffix.strip_prefix("/releases/download/")).is_some_and(|suffix|suffix.split_once('/').is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty())),
        };
        if allowed{Ok(())}else{Err("The provider did not return a supported authenticated asset endpoint for this repository.".into())}
    }
    pub async fn credential(&self,github_tokens:&ApiTokenState)->Result<Credential,String>{
        let token=if self.provider==Provider::Github{
            github::api_token(github_tokens.clone()).await?.ok_or("Configure a GitHub API token with access to the private repository.")?
        }else{
            let provider=self.provider;let origin=self.origin.clone();
            tauri::async_runtime::spawn_blocking(move||load(provider,&origin)).await.map_err(|_|"Could not load private provider credentials.")??
                .ok_or("Configure a token for the selected provider origin in Settings.")?.token
        };
        if !valid_token(&token){return Err("Stored private provider token is invalid.".into());}
        Ok(Credential{provider:self.provider,token})
    }
}
pub fn apply(request:RequestBuilder,credential:&Credential)->Result<RequestBuilder,String>{
    match credential.provider{
        Provider::Github=>Ok(request.bearer_auth(&credential.token)),
        Provider::Gitlab|Provider::Gitea=>{
            let (name,value)=if credential.provider==Provider::Gitlab{("PRIVATE-TOKEN",credential.token.clone())}else{("Authorization",format!("token {}",credential.token))};
            let mut header=reqwest::header::HeaderValue::from_str(&value).map_err(|_|"Invalid provider credential header.".to_string())?;header.set_sensitive(true);Ok(request.header(name,header))
        },
    }
}
fn entry(provider:Provider,base:&Url)->Result<keyring::Entry,String>{
    let name=match provider{Provider::Gitlab=>"gitlab",Provider::Gitea=>"gitea",Provider::Github=>return Err("Use the existing GitHub API token settings.".into())};
    keyring::Entry::new("com.livrasand.updainium.private-provider",&format!("{name}:{}",base.origin().ascii_serialization())).map_err(|_|"Could not access system credential storage.".into())
}
fn load(provider:Provider,base:&Url)->Result<Option<Saved>,String>{
    match entry(provider,base)?.get_password(){
        Ok(value)=>serde_json::from_str::<Saved>(&value).map(Some).map_err(|_|"Stored private provider credential is invalid.".into()),
        Err(keyring::Error::NoEntry)=>Ok(None),
        Err(_)=>Err("Could not read the private provider credential.".into()),
    }
}
fn client()->Result<Client,String>{
    Client::builder().user_agent("Updainium").connect_timeout(Duration::from_secs(10)).timeout(Duration::from_secs(30)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"Could not initialize private provider HTTP client.".into())
}
async fn verify_account(provider:Provider,base:&Url,token:&str)->Result<String,String>{
    let endpoint=api_root(provider,base)?.join("user").map_err(|_|"Invalid provider account endpoint.")?;
    let credential=Credential{provider,token:token.into()};
    let mut response=apply(client()?.get(endpoint).header(ACCEPT,"application/json"),&credential)?.send().await.map_err(|_|"Private provider account request failed.")?;
    if !response.status().is_success(){return Err(format!("Private provider rejected the account request (HTTP {}).",response.status().as_u16()));}
    let mut data=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Could not read provider account response.")?{
        if chunk.len()>65536usize.saturating_sub(data.len()){return Err("Provider account response is too large.".into());}
        data.extend_from_slice(&chunk);
    }
    let value:serde_json::Value=serde_json::from_slice(&data).map_err(|_|"Provider returned invalid account information.")?;
    let account=value.get(if provider==Provider::Gitlab{"username"}else{"login"}).and_then(|v|v.as_str())
        .filter(|v|!v.is_empty()&&v.len()<=256&&!v.chars().any(char::is_control)).ok_or("Provider did not return an account identity.")?;
    Ok(account.into())
}
// Only the latest admitted mutation for an origin may commit a credential.
// The worker owns its lease even when the requesting view is destroyed.
#[derive(Default)]
struct CredentialMutation{generation:AtomicU64,commit:Mutex<()>}
type MutationRegistry=Mutex<HashMap<String,Weak<CredentialMutation>>>;
fn mutation_registry()->&'static MutationRegistry{
    static REGISTRY:OnceLock<MutationRegistry>=OnceLock::new();
    REGISTRY.get_or_init(||Mutex::new(HashMap::new()))
}
fn begin_mutation(provider:Provider,base:&Url)->Result<(Arc<CredentialMutation>,u64),String>{
    let key=format!("{provider:?}:{}",base.origin().ascii_serialization());
    let mut registry=mutation_registry().lock().map_err(|_|"Credential mutation state unavailable.")?;
    registry.retain(|_,value|value.strong_count()>0);
    let state=if let Some(state)=registry.get(&key).and_then(Weak::upgrade){state}else{
        if registry.len()>=128{return Err("Too many active credential mutations.".into());}
        let state=Arc::new(CredentialMutation::default());
        registry.insert(key,Arc::downgrade(&state));state
    };
    let generation=state.generation.fetch_add(1,Ordering::SeqCst)+1;
    Ok((state,generation))
}
impl CredentialMutation{
    fn apply<T>(&self,generation:u64,work:impl FnOnce()->Result<T,String>)->Result<T,String>{
        let _guard=self.commit.lock().map_err(|_|"Credential mutation state unavailable.")?;
        if self.generation.load(Ordering::SeqCst)!=generation{return Err("A newer credential change superseded this request.".into());}
        work()
    }
}
#[tauri::command]
pub async fn private_provider_save(app:tauri::AppHandle,provider:Provider,provider_origin:String,access_token:String)->Result<Account,String>{
    if provider==Provider::Github{return Err("Use the existing GitHub API token settings.".into());}
    let base=origin(&provider_origin)?;let token=access_token.trim().to_owned();
    if !valid_token(&token){return Err("Enter a valid private provider access token.".into());}
    let (mutation,generation)=begin_mutation(provider,&base)?;
    let account=verify_account(provider,&base,&token).await?;
    let saved=Saved{account:account.clone(),token};
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        mutation.apply(generation,||{
        let text=serde_json::to_string(&saved).map_err(|_|"Could not serialize private provider credential.")?;
        entry(provider,&base)?.set_password(&text).map_err(|_|"Could not save private provider credential.".to_owned())
    })}).await.map_err(|_|"Could not save private provider credential.")??;
    Ok(Account{account})
}
#[tauri::command]
pub async fn private_provider_status(provider:Provider,provider_origin:String)->Result<Option<Account>,String>{
    let base=origin(&provider_origin)?;
    tauri::async_runtime::spawn_blocking(move||load(provider,&base).map(|saved|saved.map(|s|Account{account:s.account}))).await.map_err(|_|"Could not load private provider credential.")?
}
#[tauri::command]
pub async fn private_provider_clear(app:tauri::AppHandle,provider:Provider,provider_origin:String)->Result<(),String>{
    if provider==Provider::Github{return Err("Use the existing GitHub API token settings.".into());}
    let base=origin(&provider_origin)?;
    let (mutation,generation)=begin_mutation(provider,&base)?;
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        mutation.apply(generation,||match entry(provider,&base)?.delete_credential(){
        Ok(())|Err(keyring::Error::NoEntry)=>Ok(()),
        Err(_)=>Err("Could not remove private provider credential.".into()),
    })}).await.map_err(|_|"Could not remove private provider credential.")?
}
fn github_storage(url:&Url)->bool{
    matches!(url.host_str(),Some("release-assets.githubusercontent.com"|"objects.githubusercontent.com"|"github-releases.githubusercontent.com"))&&url.port().is_none()
}
#[derive(Debug)]
pub enum DownloadError{Transient(String),Rejected(String)}
impl From<String> for DownloadError{fn from(value:String)->Self{Self::Rejected(value)}}
impl From<&str> for DownloadError{fn from(value:&str)->Self{Self::Rejected(value.into())}}
impl From<DownloadError> for String{fn from(value:DownloadError)->Self{match value{DownloadError::Transient(message)|DownloadError::Rejected(message)=>message}}}
fn gitea_attachment_target(scope:&Scope,metadata:&Url,name:&str,value:&serde_json::Value)->Result<Url,String>{
    scope.validate_asset(metadata)?;
    let id=scope.gitea_asset_id(metadata).ok_or("Invalid scoped Gitea attachment metadata endpoint.")?;
    if value["id"].as_u64()!=Some(id)||value["name"].as_str()!=Some(name){return Err("Gitea attachment identity or name changed.".into());}
    let uuid=value["uuid"].as_str().filter(|v|{
        v.len()==36&&v.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()})
    }).ok_or("This Gitea instance did not expose a valid attachment UUID.")?;
    scope.origin.join(&format!("/attachments/{uuid}")).map_err(|_|"Invalid Gitea attachment URL.".into())
}
async fn resolve_gitea_attachment(client:&Client,scope:&Scope,credential:&Credential,metadata:&Url,name:&str)->Result<Url,DownloadError>{
    let request=apply(client.get(metadata.clone()).header(ACCEPT,"application/json"),credential)?;
    let mut response=request.send().await.map_err(|e|if e.is_timeout()||e.is_connect(){DownloadError::Transient("Gitea attachment metadata request timed out or failed to connect.".into())}else{DownloadError::Rejected("Gitea attachment metadata request failed.".into())})?;
    if !response.status().is_success(){return Err(format!("Gitea attachment metadata verification failed (HTTP {}).",response.status().as_u16()).into());}
    const LIMIT:usize=64*1024;
    if response.content_length().is_some_and(|v|v>LIMIT as u64){return Err("Gitea attachment metadata is too large.".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Could not read Gitea attachment metadata.")?{
        if chunk.len()>LIMIT.saturating_sub(bytes.len()){return Err("Gitea attachment metadata is too large.".into());}
        bytes.extend_from_slice(&chunk);
    }
    let value=serde_json::from_slice(&bytes).map_err(|_|"Invalid Gitea attachment metadata.")?;
    Ok(gitea_attachment_target(scope,metadata,name,&value)?)
}
pub async fn download(scope:&Scope,credential:&Credential,initial:Url,expected_name:&str,range:Option<String>,if_range:Option<String>)->Result<Response,DownloadError>{
    scope.validate_asset(&initial)?;
    let client=Client::builder().user_agent("Updainium").connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"Could not initialize private download.")?;
    let attachment=if scope.gitea_asset_id(&initial).is_some(){Some(resolve_gitea_attachment(&client,scope,credential,&initial,expected_name).await?)}else{None};
    let mut url=attachment.clone().unwrap_or(initial);let mut authenticate=true;
    for _ in 0..6{
        let mut request=client.get(url.clone()).header(ACCEPT,"application/octet-stream");
        if authenticate{request=apply(request,credential).map_err(DownloadError::Rejected)?;}
        if let Some(value)=&range{request=request.header(RANGE,value.as_str());}
        if let Some(value)=&if_range{request=request.header(IF_RANGE,value.as_str());}
        let response=request.send().await.map_err(|error|if error.is_timeout()||error.is_connect(){DownloadError::Transient("Private asset connection failed or timed out.".into())}else{DownloadError::Rejected("Private asset download request failed.".into())})?;
        if response.status().is_redirection(){
            let location=response.headers().get(LOCATION).and_then(|v|v.to_str().ok()).ok_or("Provider returned an invalid download redirect.")?;
            let next=url.join(location).map_err(|_|"Provider returned an invalid download redirect.")?;
            valid_https(next.as_str())?;
            let token=credential.token.as_str();
            if next.as_str().contains(token)||next.query_pairs().any(|(key,value)|key.contains(token)||value.contains(token)){
                return Err("Provider redirected with a credential in the download URL.".into());
            }
            if next.origin()==url.origin()&&authenticate{
                if attachment.as_ref()!=Some(&next){scope.validate_asset(&next)?;if scope.gitea_asset_id(&next).is_some(){return Err("Unexpected Gitea metadata redirect during binary download.".into());}}
            }else{
                // Only a server-issued cross-origin download location is followed; no credentials or referrer are forwarded.
                if scope.provider==Provider::Github&&!github_storage(&next){return Err("GitHub returned an unexpected private asset storage origin.".into());}
                if scope.provider!=Provider::Github&&next.query().is_none(){return Err("Provider redirected to an unsigned external asset URL.".into());}
                authenticate=false;
            }
            url=next;continue;
        }
        if response.status().is_success(){
            let mime=response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
            if mime.contains("text/html")||mime.contains("application/json"){return Err("Provider returned a login page or metadata instead of the binary release asset.".into());}
        }
        return Ok(response);
    }
    Err("Too many private asset download redirects.".into())
}

#[cfg(test)]
mod tests{
    use super::*;
    fn scope(provider:Provider,url:&str)->Scope{Scope::from_access(&PrivateAccess{provider,repository_url:url.into()}).unwrap()}
    #[test]fn private_repository_provider_host_and_delimiters_are_checked(){
        for provider in [Provider::Gitlab,Provider::Gitea]{
            for host in ["github.com","api.github.com"]{
                let base=origin(&format!("https://{host}")).unwrap();
                assert!(api_root(provider,&base).is_err());
                assert!(Scope::from_access(&PrivateAccess{provider,repository_url:format!("https://{host}/owner/project")}).is_err());
            }
        }
        for suffix in ["?","#","?token=synthetic","#fragment"]{
            assert!(Scope::from_access(&PrivateAccess{provider:Provider::Github,repository_url:format!("https://github.com/owner/project{suffix}")}).is_err());
        }
        assert!(Scope::from_access(&PrivateAccess{provider:Provider::Gitea,repository_url:"https://git.example:8443/user/project".into()}).is_ok());
    }
    #[test]fn private_metadata_is_scoped(){
        let scope=scope(Provider::Github,"https://github.com/Owner/Repo");
        assert!(scope.validate_metadata(&Url::parse("https://api.github.com/repos/owner/repo/releases?page=2").unwrap()).is_ok());
        for url in ["https://api.github.com/repos/owner/other/releases","https://api.github.com/repos/owner/repo2/releases","https://evil.example/repos/owner/repo/releases","https://api.github.com/repos/owner/repo/releases?token=abc","https://api.github.com/repos/owner/repo/releases?page=0","https://api.github.com/repos/owner/repo/releases?page=1&page=2","https://api.github.com/repos/owner/repo/releases?per_page=101","https://api.github.com/repos/owner/repo/releases?page=1001"]{assert!(scope.validate_metadata(&Url::parse(url).unwrap()).is_err());}
        assert!(scope.validate_asset(&Url::parse("https://api.github.com/repos/owner/repo/releases/assets/123").unwrap()).is_ok());
        for id in ["0","001","9223372036854775808"]{assert!(scope.validate_asset(&Url::parse(&format!("https://api.github.com/repos/owner/repo/releases/assets/{id}")).unwrap()).is_err());}
        assert!(scope.validate_asset(&Url::parse("https://github.com/owner/repo/releases/download/v1/app.zip").unwrap()).is_err());
    }
    #[test]fn gitea_attachment_identity_is_bound_to_scoped_release_and_exact_name(){
        let scope=scope(Provider::Gitea,"https://forge.example/owner/repo");
        let mut payload=serde_json::json!({"id":7,"assets":[{"id":2,"name":"app.zip","browser_download_url":"https://external.example/app.zip","url":"https://evil.example/metadata"}]});
        scope.prepare_release_payload(&mut payload);
        let url=Url::parse(payload["assets"][0]["url"].as_str().unwrap()).unwrap();
        assert_eq!(url.as_str(),"https://forge.example/api/v1/repos/owner/repo/releases/7/assets/2");
        let value=serde_json::json!({"id":2,"name":"app.zip","uuid":"550e8400-e29b-41d4-a716-446655440000"});
        let target=gitea_attachment_target(&scope,&url,"app.zip",&value).unwrap();
        assert_eq!(target.as_str(),"https://forge.example/attachments/550e8400-e29b-41d4-a716-446655440000");
        assert!(scope.validate_asset(&target).is_err());
        assert!(gitea_attachment_target(&scope,&url,"different.zip",&value).is_err());
        let mut changed=value.clone();changed["id"]=3.into();assert!(gitea_attachment_target(&scope,&url,"app.zip",&changed).is_err());
        changed=value;changed["uuid"]="../invalid".into();assert!(gitea_attachment_target(&scope,&url,"app.zip",&changed).is_err());
        for url in ["https://forge.example/api/v1/repos/owner/other/releases/7/assets/2","https://forge.example/api/v1/repos/owner/repo/releases/0/assets/2","https://forge.example/api/v1/repos/owner/repo/releases/7/assets/2?token=abc"]{assert!(scope.validate_asset(&Url::parse(url).unwrap()).is_err());}
        let mut partial=serde_json::json!({"id":0,"assets":[{"id":2,"url":"https://evil.example/metadata"}]});scope.prepare_release_payload(&mut partial);assert!(partial["assets"][0]["url"].is_null());
    }
    #[test]fn gitlab_and_gitea_keep_exact_origin_and_project(){
        let gitlab=scope(Provider::Gitlab,"https://git.example:8443/group/sub/repo");
        assert!(gitlab.validate_metadata(&Url::parse("https://git.example:8443/api/v4/projects/group%2Fsub%2Frepo/releases").unwrap()).is_ok());
        assert!(gitlab.validate_asset(&Url::parse("https://git.example:8443/group/sub/repo/-/releases/v1/downloads/app.zip").unwrap()).is_ok());
        assert!(gitlab.validate_asset(&Url::parse("https://git.example/group/sub/repo/-/releases/v1/downloads/app.zip").unwrap()).is_err());
        let gitea=scope(Provider::Gitea,"https://forge.example/owner/repo");
        assert!(gitea.validate_asset(&Url::parse("https://forge.example/owner/repo/releases/download/v1/app.zip").unwrap()).is_ok());
        assert!(gitea.validate_asset(&Url::parse("https://forge.example/owner/other/releases/download/v1/app.zip").unwrap()).is_err());
    }
}

#[cfg(test)]
#[test]
fn credential_mutation_rejects_late_save_after_clear_or_replacement(){
    let base=origin("https://mutation-regression.invalid").unwrap();
    let other=origin("https://other-mutation-regression.invalid").unwrap();
    let (old,a)=begin_mutation(Provider::Gitlab,&base).unwrap();
    let (independent,x)=begin_mutation(Provider::Gitlab,&other).unwrap();
    let (clear,b)=begin_mutation(Provider::Gitlab,&base).unwrap();
    assert!(Arc::ptr_eq(&old,&clear));
    assert!(old.apply(a,||->Result<(),String>{panic!("superseded credential must not write")}).is_err());
    assert_eq!(clear.apply(b,||Ok("cleared")).unwrap(),"cleared");
    let (new,c)=begin_mutation(Provider::Gitlab,&base).unwrap();
    assert!(clear.apply(b,||->Result<(),String>{panic!("superseded clear must not write")}).is_err());
    assert_eq!(new.apply(c,||Ok("new")).unwrap(),"new");
    assert_eq!(independent.apply(x,||Ok("other")).unwrap(),"other");
}
