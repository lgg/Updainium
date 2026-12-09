//! Explicit, repository-scoped credentials. Secrets never cross the read IPC boundary.
use reqwest::{Client,RequestBuilder,Response,Url,header::{HeaderMap,AUTHORIZATION,ACCEPT,LOCATION,HeaderValue}};
use serde::{Deserialize,Serialize};
use sha2::{Digest,Sha256};
use std::time::Duration;

#[derive(Clone,Copy,Debug,Deserialize,Serialize,PartialEq,Eq)]
#[serde(rename_all="lowercase")]
pub enum Provider { Github, Gitlab, Gitea }
impl Provider {
    fn name(self)->&'static str{match self{Self::Github=>"github",Self::Gitlab=>"gitlab",Self::Gitea=>"gitea"}}
}
#[derive(Clone,Debug)]
pub struct Scope {pub provider:Provider, repo:Url, api:Url, prefix:String}
fn atom(s:&str)->bool{!s.is_empty()&&s.len()<=256&&s!="."&&s!=".."&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn https(value:&str)->Result<Url,String>{
    let url=Url::parse(value).map_err(|_|"Invalid repository URL.")?;
    if url.scheme()!="https"||url.host_str().is_none()||!url.username().is_empty()||url.password().is_some()||url.fragment().is_some(){
        return Err("Repository requests require HTTPS without embedded credentials.".into());
    }
    Ok(url)
}
impl Scope{
    pub fn new(provider:Provider,repository:&str)->Result<Self,String>{
        let mut repo=https(repository)?;
        if repo.query().is_some(){return Err("Repository URL must not contain a query.".into());}
        let parts:Vec<_>=repo.path().trim_matches('/').split('/').collect();
        if parts.len()<2||parts.len()>16||parts.iter().any(|s|!atom(s))||
            (provider!=Provider::Gitlab&&parts.len()!=2){
            return Err("Use a canonical repository URL, without release or file suffixes.".into());
        }
        let path=parts.join("/");
        if provider==Provider::Github&&(repo.host_str()!=Some("github.com")||repo.port().is_some()){
            return Err("GitHub credentials are restricted to github.com.".into());
        }
        if provider!=Provider::Github&&matches!(repo.host_str(),Some("github.com"|"api.github.com")){
            return Err("Select the GitHub provider for GitHub repositories.".into());
        }
        repo.set_path(&format!("/{path}"));
        let mut api=repo.clone();
        let prefix=match provider{
            Provider::Github=>{api.set_host(Some("api.github.com")).map_err(|_|"Invalid GitHub endpoint.")?;format!("/repos/{path}")},
            Provider::Gitlab=>format!("/api/v4/projects/{}",path.replace('/',"%2F")),
            Provider::Gitea=>format!("/api/v1/repos/{path}"),
        };
        api.set_path("/");
        Ok(Self{provider,repo,api,prefix})
    }
    fn key(&self)->String{
        let repo=if self.provider==Provider::Github{self.repo.as_str().to_ascii_lowercase()}else{self.repo.to_string()};
        format!("{:x}",Sha256::digest(format!("{}\0{}",self.provider.name(),repo).as_bytes()))
    }
    fn entry(&self)->Result<keyring::Entry,String>{
        keyring::Entry::new("com.livrasand.updainium.private-repository",&self.key()).map_err(|_|"System credential store is unavailable.".into())
    }
    pub fn metadata_url(&self,value:&str)->Result<Url,String>{
        let url=https(value)?;
        if url.origin()!=self.api.origin(){return Err("Metadata endpoint is outside the authorized repository.".into());}
        let path=url.path();
        let normalized=if self.provider==Provider::Github{path.to_ascii_lowercase()}else{path.replace("%2f","%2F")};
        let prefix=if self.provider==Provider::Github{self.prefix.to_ascii_lowercase()}else{self.prefix.clone()};
        let tail=normalized.strip_prefix(&prefix).ok_or("Metadata endpoint is outside the authorized repository.")?;
        if !(tail.is_empty()||tail=="/releases"||tail.starts_with("/releases/tags/")||
            (self.provider==Provider::Gitlab&&tail.starts_with("/releases/"))){
            return Err("Unsupported private metadata endpoint.".into());
        }
        if tail.contains("/../")||tail.contains("/assets/")||tail.contains("/downloads/")||
            url.query_pairs().any(|(key,value)|!matches!(key.as_ref(),"per_page"|"page"|"limit")||value.parse::<u32>().is_err()){
            return Err("Invalid private metadata endpoint.".into());
        }
        Ok(url)
    }
    pub fn prepare_payload(&self,payload:&mut serde_json::Value){
        if let Some(releases)=payload.as_array_mut(){for release in releases{self.prepare_release(release);}}
        else{self.prepare_release(payload);}
    }
    fn prepare_release(&self,release:&mut serde_json::Value){
        use serde_json::Value;
        let tag=release["tag_name"].as_str().unwrap_or("").to_owned();
        let release_id=release["id"].as_u64().filter(|id|*id>0);
        if self.provider==Provider::Gitlab{
            if let Some(links)=release.get_mut("assets").and_then(|v|v.get_mut("links")).and_then(serde_json::Value::as_array_mut){
                links.retain_mut(|link|{
                    let direct=link["direct_asset_url"].as_str().and_then(|v|https(v).ok());
                    let path=link["direct_asset_path"].as_str().map(str::to_owned).or_else(||{
                        let url=direct.as_ref()?;
                        if url.origin()!=self.repo.origin()||url.query().is_some(){return None;}
                        let tail=url.path().strip_prefix(&format!("{}/-/releases/",self.repo.path()))?;
                        let (encoded_tag,file)=tail.split_once("/downloads/")?;
                        let mut tag_url=self.repo.clone();
                        tag_url.path_segments_mut().ok()?.clear().push(&tag);
                        if encoded_tag!=tag_url.path().trim_start_matches('/'){return None;}
                        Some(format!("/{file}"))
                    });
                    let Some(path)=path else{return false;};
                    let file=path.trim_start_matches('/');
                    if !safe_path(file)||tag.is_empty(){return false;}
                    let mut tag_url=self.repo.clone();
                    if let Ok(mut seg)=tag_url.path_segments_mut(){seg.clear().push(&tag);}else{return false;}
                    let endpoint=format!("{}{}{}{}{}",self.api.origin().ascii_serialization(),self.prefix,"/releases",tag_url.path(),format!("/downloads/{file}"));
                    if self.asset_url(&endpoint).is_err(){return false;}
                    link["direct_asset_url"]=Value::String(endpoint.clone());
                    link["url"]=Value::String(endpoint);
                    true
                });
            }
        }else if let Some(assets)=release.get_mut("assets").and_then(serde_json::Value::as_array_mut){
            assets.retain_mut(|asset|{
                let endpoint=match self.provider{
                    Provider::Github=>asset["id"].as_u64().map(|id|format!("{}{}/releases/assets/{id}",self.api.origin().ascii_serialization(),self.prefix)),
                    Provider::Gitea=>release_id.zip(asset["id"].as_u64().filter(|id|*id>0)).map(|(release_id,asset_id)|format!("{}{}/releases/{release_id}/assets/{asset_id}",self.api.origin().ascii_serialization(),self.prefix)),
                    _=>None,
                };
                let Some(endpoint)=endpoint else{return false;};
                if self.asset_url(&endpoint).is_err(){return false;}
                asset["browser_download_url"]=Value::String(endpoint.clone());
                if asset.get("url").is_some(){asset["url"]=Value::String(endpoint);}
                true
            });
        }
    }
    pub fn asset_url(&self,value:&str)->Result<Url,String>{
        let url=https(value)?;
        if url.query().is_some(){return Err("Private asset URLs must not contain query credentials.".into());}
        let path=url.path();
        let valid=match self.provider{
            Provider::Github=>{
                let prefix=format!("{}/releases/assets/",self.prefix.to_ascii_lowercase());
                url.origin()==self.api.origin()&&path.to_ascii_lowercase().strip_prefix(&prefix).is_some_and(|id|!id.is_empty()&&id.bytes().all(|b|b.is_ascii_digit()))
            },
            Provider::Gitlab=>{
                url.origin()==self.api.origin()&&path.replace("%2f","%2F").strip_prefix(&format!("{}/releases/",self.prefix))
                    .is_some_and(|rest|rest.split_once("/downloads/").is_some_and(|(tag,file)|!tag.is_empty()&&!tag.contains('/')&&safe_path(file)))
            },
            Provider::Gitea=>{
                url.origin()==self.api.origin()&&path.strip_prefix(&format!("{}/releases/",self.prefix))
                    .is_some_and(|rest|rest.split_once("/assets/").is_some_and(|(release,asset)|positive_id(release)&&positive_id(asset)))
            }
        };
        if !valid{return Err("Asset is outside the authorized repository or has no supported native download endpoint.".into());}
        Ok(url)
    }
}
fn safe_path(value:&str)->bool{
    !value.is_empty()&&value.len()<=2048&&value.split('/').all(|s|{
        !s.is_empty()&&s!="."&&s!=".."&&!s.to_ascii_lowercase().contains("%2e")&&!s.to_ascii_lowercase().contains("%2f")&&
        !s.to_ascii_lowercase().contains("%5c")&&!s.to_ascii_lowercase().contains("%00")
    })
}
fn positive_id(value:&str)->bool{!value.is_empty()&&value.bytes().all(|b|b.is_ascii_digit())&&value.parse::<u64>().is_ok_and(|n|n>0)}
fn uuid(value:&str)->bool{
    value.len()==36&&value.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()})
}
fn valid_token(token:&str)->bool{token.len()>=8&&token.len()<=2048&&token.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-~".contains(&b))}
fn percent_decoded_contains(value:&str,secret:&str)->bool{
    let bytes=value.as_bytes();let mut decoded=Vec::with_capacity(bytes.len());let mut i=0;
    while i<bytes.len(){
        if bytes[i]==b'%'&&i+2<bytes.len(){
            let hex=|b:u8|(b as char).to_digit(16).map(|n|n as u8);
            if let (Some(a),Some(b))=(hex(bytes[i+1]),hex(bytes[i+2])){decoded.push(a*16+b);i+=3;continue;}
        }
        decoded.push(bytes[i]);i+=1;
    }
    decoded.windows(secret.len()).any(|part|part==secret.as_bytes())
}
fn safe_redirect(current:&Url,location:&str,token:&str)->Result<Url,String>{
    let next=current.join(location).map_err(|_|"Invalid private asset redirect.")?;
    https(next.as_str())?;
    if percent_decoded_contains(next.as_str(),token)||next.path().ends_with("/login")||next.path().ends_with("/sign_in"){
        return Err("Private asset redirect contains credentials or requires unsupported interactive sign-in.".into());
    }
    Ok(next)
}
fn gitea_attachment(scope:&Scope,metadata_url:&Url,value:&serde_json::Value)->Result<Url,String>{
    scope.asset_url(metadata_url.as_str())?;
    let id=metadata_url.path().rsplit('/').next().and_then(|v|v.parse::<u64>().ok()).ok_or("Invalid Gitea attachment ID.")?;
    if value["id"].as_u64()!=Some(id){return Err("Gitea returned a different attachment identity.".into());}
    let uuid=value["uuid"].as_str().filter(|value|uuid(value)).ok_or("This instance did not expose a native attachment UUID.")?;
    // The global attachment endpoint is authorized only after proving membership
    // through the scoped repository/release/asset metadata API.
    scope.repo.join(&format!("/attachments/{uuid}")).map_err(|_|"Invalid Gitea attachment endpoint.".into())
}
async fn gitea_download_target(client:&Client,scope:&Scope,url:&Url,token:&str)->Result<Url,String>{
    let request=auth(client.get(url.clone()).header("User-Agent","Updainium").header(ACCEPT,"application/json"),Provider::Gitea,token)?;
    let mut response=request.send().await.map_err(|_|"Could not verify Gitea release attachment.")?;
    if !response.status().is_success(){return Err(format!("Gitea attachment verification failed (HTTP {}).",response.status().as_u16()));}
    const LIMIT:usize=64*1024;
    if response.content_length().is_some_and(|n|n>LIMIT as u64){return Err("Gitea attachment metadata exceeds its limit.".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Could not read Gitea attachment metadata.")?{
        if bytes.len().saturating_add(chunk.len())>LIMIT{return Err("Gitea attachment metadata exceeds its limit.".into());}
        bytes.extend_from_slice(&chunk);
    }
    let value:serde_json::Value=serde_json::from_slice(&bytes).map_err(|_|"Invalid Gitea attachment metadata.")?;
    gitea_attachment(scope,url,&value)
}
pub fn auth(request:RequestBuilder,provider:Provider,token:&str)->Result<RequestBuilder,String>{
    if !valid_token(token){return Err("Invalid repository access token.".into());}
    let (name,value)=match provider{
        Provider::Github=>(AUTHORIZATION,format!("Bearer {token}")),
        Provider::Gitlab=>(reqwest::header::HeaderName::from_static("private-token"),token.to_owned()),
        Provider::Gitea=>(AUTHORIZATION,format!("token {token}")),
    };
    let mut value=HeaderValue::from_str(&value).map_err(|_|"Invalid repository access token.")?;
    value.set_sensitive(true);
    Ok(request.header(name,value))
}
pub async fn token(scope:Scope)->Result<String,String>{
    tauri::async_runtime::spawn_blocking(move||{
        match scope.entry()?.get_password(){
            Ok(value) if valid_token(&value)=>Ok(value),
            Ok(_)|Err(keyring::Error::NoEntry)=>Err("Configure credentials for this private repository first.".into()),
            Err(_)=>Err("Cannot read repository credentials. Unlock the system credential store.".into())
        }
    }).await.map_err(|_|"Credential store task failed.")?
}
#[tauri::command]
pub async fn private_repository_status(provider:Provider,repository:String)->Result<bool,String>{
    let scope=Scope::new(provider,&repository)?;
    tauri::async_runtime::spawn_blocking(move||match scope.entry()?.get_password(){
        Ok(value)=>Ok(valid_token(&value)),Err(keyring::Error::NoEntry)=>Ok(false),Err(_)=>Err("Cannot read repository credentials.".into())
    }).await.map_err(|_|"Credential store task failed.")?
}
#[tauri::command]
pub async fn private_repository_save(provider:Provider,repository:String,access_token:String)->Result<(),String>{
    let scope=Scope::new(provider,&repository)?;
    let access_token=access_token.trim().to_owned();
    if !valid_token(&access_token){return Err("Enter a valid repository access token.".into());}
    // Check exactly the repository the user authorized. No redirects, no secret-bearing error text.
    let url=scope.api.join(&scope.prefix).map_err(|_|"Invalid repository endpoint.")?;
    let client=Client::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"Cannot create provider client.")?;
    let response=auth(client.get(url).header("User-Agent","Updainium").header(ACCEPT,"application/json"),provider,&access_token)?
        .send().await.map_err(|_|"Could not verify access to the private repository.")?;
    if !response.status().is_success(){return Err(format!("Repository access verification failed (HTTP {}).",response.status().as_u16()));}
    tauri::async_runtime::spawn_blocking(move||scope.entry()?.set_password(&access_token).map_err(|_|"Cannot save repository credentials.".into()))
        .await.map_err(|_|"Credential store task failed.")?
}
#[tauri::command]
pub async fn private_repository_clear(provider:Provider,repository:String)->Result<(),String>{
    let scope=Scope::new(provider,&repository)?;
    tauri::async_runtime::spawn_blocking(move||match scope.entry()?.delete_credential(){
        Ok(())|Err(keyring::Error::NoEntry)=>Ok(()),Err(_)=>Err("Cannot remove repository credentials.".into())
    }).await.map_err(|_|"Credential store task failed.")?
}
/// Send the authorization header only on the exact native asset endpoint.
/// A provider-supplied signed redirect is followed without credentials, even on the same origin.
pub async fn asset_response(scope:&Scope,url:&Url,token:&str,headers:HeaderMap)->Result<Response,String>{
    scope.asset_url(url.as_str())?;
    let client=Client::builder().connect_timeout(Duration::from_secs(20)).read_timeout(Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none()).build().map_err(|_|"Cannot initialize private asset client.")?;
    let mut current=if scope.provider==Provider::Gitea{gitea_download_target(&client,scope,url,token).await?}else{url.clone()};
    // Only the range validators are forwarded; never reuse an authorization or cookie header.
    let mut forwarded=HeaderMap::new();
    for name in [reqwest::header::RANGE,reqwest::header::IF_RANGE]{
        if let Some(value)=headers.get(&name){forwarded.insert(name,value.clone());}
    }
    for hop in 0..=8{
        let request=client.get(current.clone()).headers(forwarded.clone()).header("User-Agent","Updainium").header(ACCEPT,"application/octet-stream");
        let request=if hop==0{auth(request,scope.provider,token)?}else{request};
        let response=request.send().await.map_err(|_|"Authenticated asset request failed.")?;
        if response.status().is_redirection(){
            let location=response.headers().get(LOCATION).and_then(|v|v.to_str().ok()).ok_or("Private asset redirect has no destination.")?;
            current=safe_redirect(&current,location,token)?;
            continue;
        }
        if response.status()==reqwest::StatusCode::RANGE_NOT_SATISFIABLE&&headers.contains_key(reqwest::header::RANGE){return Ok(response);}
        if !response.status().is_success(){return Err(format!("Private asset access failed (HTTP {}).",response.status().as_u16()));}
        let content=response.headers().get(reqwest::header::CONTENT_TYPE).and_then(|v|v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
        if content.starts_with("text/html")||content.starts_with("application/json"){return Err("The provider returned metadata or a sign-in page instead of the release asset.".into());}
        return Ok(response);
    }
    Err("Private asset redirect limit exceeded.".into())
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn scope_blocks_wrong_repo_host_port_and_secret_urls(){
        let scope=Scope::new(Provider::Github,"https://github.com/acme/app").unwrap();
        assert!(scope.metadata_url("https://api.github.com/repos/acme/app/releases?per_page=20").is_ok());
        assert!(scope.asset_url("https://api.github.com/repos/acme/app/releases/assets/123").is_ok());
        for url in ["https://api.github.com/repos/acme/app2/releases","https://api.github.com:8443/repos/acme/app/releases",
            "https://api.github.com/repos/acme/app/releases?token=secret","https://evil.test/repos/acme/app/releases"]{
            assert!(scope.metadata_url(url).is_err());
        }
        assert!(scope.asset_url("https://api.github.com/repos/acme/other/releases/assets/123").is_err());
        assert!(scope.asset_url("https://api.github.com/repos/acme/app/releases/assets/123?token=secret").is_err());
    }
    #[test]fn private_assets_use_native_endpoints_and_reject_external_links(){
        let github=Scope::new(Provider::Github,"https://github.com/acme/app").unwrap();
        let mut payload=serde_json::json!([{"tag_name":"v1","assets":[{"id":123,"name":"a.zip","browser_download_url":"https://evil.test/file?secret=x"},{"name":"invalid"}]}]);
        github.prepare_payload(&mut payload);
        assert_eq!(payload[0]["assets"].as_array().unwrap().len(),1);
        assert_eq!(payload[0]["assets"][0]["browser_download_url"],"https://api.github.com/repos/acme/app/releases/assets/123");
        let gitlab=Scope::new(Provider::Gitlab,"https://git.example/group/app").unwrap();
        let mut payload=serde_json::json!({"tag_name":"v1","assets":{"links":[{"name":"a.zip","direct_asset_url":"https://git.example/group/app/-/releases/v1/downloads/bin/a.zip"},{"name":"b.zip","url":"https://evil.test/b.zip"}]}});
        gitlab.prepare_payload(&mut payload);
        assert_eq!(payload["assets"]["links"].as_array().unwrap().len(),1);
        assert_eq!(payload["assets"]["links"][0]["direct_asset_url"],"https://git.example/api/v4/projects/group%2Fapp/releases/v1/downloads/bin/a.zip");
    }
    #[test]fn gitea_attachment_identity_is_verified_and_redirects_never_carry_tokens(){
        let scope=Scope::new(Provider::Gitea,"https://git.example/acme/app").unwrap();
        let mut payload=serde_json::json!({"id":7,"tag_name":"v1","assets":[{"id":2,"name":"a.zip","browser_download_url":"https://external.test/a.zip"}]});
        scope.prepare_payload(&mut payload);
        let url=scope.asset_url(payload["assets"][0]["browser_download_url"].as_str().unwrap()).unwrap();
        assert_eq!(url.as_str(),"https://git.example/api/v1/repos/acme/app/releases/7/assets/2");
        let value=serde_json::json!({"id":2,"uuid":"550e8400-e29b-41d4-a716-446655440000","browser_download_url":"https://external.test/a.zip"});
        let target=gitea_attachment(&scope,&url,&value).unwrap();
        assert_eq!(target.as_str(),"https://git.example/attachments/550e8400-e29b-41d4-a716-446655440000");
        assert!(gitea_attachment(&scope,&url,&serde_json::json!({"id":3,"uuid":"550e8400-e29b-41d4-a716-446655440000"})).is_err());
        assert!(safe_redirect(&url,"https://other.test/file?token=%73ecret123","secret123").is_err());
        assert!(safe_redirect(&url,"https://other.test/file?sig=temporary","secret123").is_ok());
        assert!(!valid_token("bad\"token"));
    }
    #[test]fn gitlab_and_gitea_have_distinct_scopes(){
        let gitlab=Scope::new(Provider::Gitlab,"https://git.example/group/sub/app").unwrap();
        assert!(gitlab.asset_url("https://git.example/api/v4/projects/group%2Fsub%2Fapp/releases/v1/downloads/bin/a.zip").is_ok());
        assert!(gitlab.asset_url("https://git.example/api/v4/projects/group%2Fsub%2Fother/releases/v1/downloads/a.zip").is_err());
        let gitea=Scope::new(Provider::Gitea,"https://git.example/acme/app").unwrap();
        assert!(gitea.asset_url("https://git.example/api/v1/repos/acme/app/releases/1/assets/2").is_ok());
        assert!(gitea.asset_url("https://git.example/api/v1/repos/acme/other/releases/1/assets/2").is_err());
        assert!(gitea.asset_url("https://git.example/attachments/550e8400-e29b-41d4-a716-446655440000").is_err());
    }
}
