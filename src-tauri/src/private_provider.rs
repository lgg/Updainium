use reqwest::{Client, Url, RequestBuilder, Response, header::{ACCEPT,LOCATION,RANGE,IF_RANGE}};
use serde::{Deserialize,Serialize};
use std::time::Duration;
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
        if url.query_pairs().any(|(key,value)|!matches!(key.as_ref(),"per_page"|"page"|"limit")||value.parse::<u32>().is_err()){
            return Err("Unsupported private provider query parameter.".into());
        }
        let suffix=self.api_suffix(url).ok_or("Private provider API does not match the tracked repository.")?;
        if suffix.is_empty()||suffix=="/releases"||suffix.strip_prefix("/releases/tags/").is_some_and(|tag|!tag.is_empty()&&!tag.contains('/'))||
            (self.provider==Provider::Gitlab&&suffix.strip_prefix("/releases/").is_some_and(|tag|!tag.is_empty()&&!tag.contains('/'))){Ok(())}
        else{Err("Unsupported private repository metadata endpoint.".into())}
    }
    pub fn validate_asset(&self,url:&Url)->Result<(),String>{
        if url.query().is_some()||url.fragment().is_some()||!url.username().is_empty()||url.password().is_some(){
            return Err("Private asset endpoints must not contain credentials or query parameters.".into());
        }
        let allowed=match self.provider{
            Provider::Github=>self.api_suffix(url).and_then(|suffix|suffix.strip_prefix("/releases/assets/"))
                .is_some_and(|id|!id.is_empty()&&id.bytes().all(|b|b.is_ascii_digit())),
            Provider::Gitlab=>{
                let api=self.api_suffix(url).and_then(|suffix|suffix.strip_prefix("/releases/")).is_some_and(|suffix|suffix.split_once("/downloads/").is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty()));
                let web=url.origin()==self.origin.origin()&&url.path().strip_prefix(self.repository.path().trim_end_matches('/')).and_then(|suffix|suffix.strip_prefix("/-/releases/")).is_some_and(|suffix|suffix.split_once("/downloads/").is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty()));
                api||web
            },
            Provider::Gitea=>url.origin()==self.origin.origin()&&url.path().strip_prefix(self.repository.path().trim_end_matches('/')).and_then(|suffix|suffix.strip_prefix("/releases/download/")).is_some_and(|suffix|suffix.split_once('/').is_some_and(|(tag,path)|!tag.is_empty()&&!path.is_empty())),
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
#[tauri::command]
pub async fn private_provider_save(provider:Provider,provider_origin:String,access_token:String)->Result<Account,String>{
    if provider==Provider::Github{return Err("Use the existing GitHub API token settings.".into());}
    let base=origin(&provider_origin)?;let token=access_token.trim().to_owned();
    if !valid_token(&token){return Err("Enter a valid private provider access token.".into());}
    let account=verify_account(provider,&base,&token).await?;
    let saved=Saved{account:account.clone(),token};
    tauri::async_runtime::spawn_blocking(move||{
        let text=serde_json::to_string(&saved).map_err(|_|"Could not serialize private provider credential.")?;
        entry(provider,&base)?.set_password(&text).map_err(|_|"Could not save private provider credential.".to_owned())
    }).await.map_err(|_|"Could not save private provider credential.")??;
    Ok(Account{account})
}
#[tauri::command]
pub async fn private_provider_status(provider:Provider,provider_origin:String)->Result<Option<Account>,String>{
    let base=origin(&provider_origin)?;
    tauri::async_runtime::spawn_blocking(move||load(provider,&base).map(|saved|saved.map(|s|Account{account:s.account}))).await.map_err(|_|"Could not load private provider credential.")?
}
#[tauri::command]
pub async fn private_provider_clear(provider:Provider,provider_origin:String)->Result<(),String>{
    let base=origin(&provider_origin)?;
    tauri::async_runtime::spawn_blocking(move||match entry(provider,&base)?.delete_credential(){
        Ok(())|Err(keyring::Error::NoEntry)=>Ok(()),
        Err(_)=>Err("Could not remove private provider credential.".into()),
    }).await.map_err(|_|"Could not remove private provider credential.")?
}
fn github_storage(url:&Url)->bool{
    matches!(url.host_str(),Some("release-assets.githubusercontent.com"|"objects.githubusercontent.com"|"github-releases.githubusercontent.com"))&&url.port().is_none()
}
#[derive(Debug)]
pub enum DownloadError{Transient(String),Rejected(String)}
impl From<String> for DownloadError{fn from(value:String)->Self{Self::Rejected(value)}}
impl From<&str> for DownloadError{fn from(value:&str)->Self{Self::Rejected(value.into())}}
impl From<DownloadError> for String{fn from(value:DownloadError)->Self{match value{DownloadError::Transient(message)|DownloadError::Rejected(message)=>message}}}
pub async fn download(scope:&Scope,credential:&Credential,initial:Url,range:Option<String>,if_range:Option<String>)->Result<Response,DownloadError>{
    scope.validate_asset(&initial)?;
    let client=Client::builder().user_agent("Updainium").connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60)).redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"Could not initialize private download.")?;
    let mut url=initial;let mut authenticate=true;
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
            if next.origin()==url.origin()&&authenticate{
                scope.validate_asset(&next)?;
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
    #[test]fn private_metadata_is_scoped(){
        let scope=scope(Provider::Github,"https://github.com/Owner/Repo");
        assert!(scope.validate_metadata(&Url::parse("https://api.github.com/repos/owner/repo/releases?page=2").unwrap()).is_ok());
        for url in ["https://api.github.com/repos/owner/other/releases","https://api.github.com/repos/owner/repo2/releases","https://evil.example/repos/owner/repo/releases","https://api.github.com/repos/owner/repo/releases?token=abc"]{assert!(scope.validate_metadata(&Url::parse(url).unwrap()).is_err());}
        assert!(scope.validate_asset(&Url::parse("https://api.github.com/repos/owner/repo/releases/assets/123").unwrap()).is_ok());
        assert!(scope.validate_asset(&Url::parse("https://github.com/owner/repo/releases/download/v1/app.zip").unwrap()).is_err());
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
