//! Public GitHub theme package v1. A single JSON asset, exactly one palette CSS file.
use crate::{github::ApiTokenState,provider_http::{self,PageCache,Mode},theme_manager::{self,ThemeState}};
use reqwest::{Client,Url};
use serde::{Deserialize,Serialize};
use serde_json::Value;
use sha2::{Digest,Sha256};
use std::{collections::BTreeMap,time::Duration};
const PACKAGE_LIMIT:usize=192*1024;
pub(crate) const PREFIX:&str="/* UPDAINIUM_THEME_V1 ";
const KEYS:[&str;9]=["bg","surface","surface-raised","surface-muted","text","muted","subtle","border","accent"];
#[derive(Clone,Debug,Serialize,Deserialize,PartialEq,Eq)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Descriptor{
    id:String,name:String,author:String,version:String,source:String,css_entry:String,
    min_app_version:String,max_app_version_exclusive:String,tag:String,css_sha256:String,
}
#[derive(Deserialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
struct Package{
    format:String,schema_version:u32,id:String,name:String,author:String,version:String,source:String,
    css_entry:String,min_app_version:String,max_app_version_exclusive:String,files:BTreeMap<String,String>,
}
#[derive(Clone,Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Choice{tag:String,version:String,asset:String,changelog:String,published_sha256:Option<String>}
struct Release{choice:Choice,url:Url}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Discovery{source:String,choices:Vec<Choice>,complete:bool}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub(crate) struct Preview{descriptor:Descriptor,filename:String,css:String,package_sha256:String,publisher_verified:bool,changelog:String}
fn hash(data:impl AsRef<[u8]>)->String{format!("{:x}",Sha256::digest(data))}
fn version(value:&str)->Option<[u32;3]>{
    let p:Vec<_>=value.split('.').collect();
    if p.len()!=3||p.iter().any(|s|s.is_empty()||s.len()>9||s.len()>1&&s.starts_with('0')||!s.bytes().all(|b|b.is_ascii_digit())){return None;}
    Some([p[0].parse().ok()?,p[1].parse().ok()?,p[2].parse().ok()?])
}
fn tag_version(tag:&str)->Option<&str>{let v=tag.strip_prefix('v').unwrap_or(tag);version(v).map(|_|v)}
fn safe_id(value:&str)->bool{!value.is_empty()&&value.len()<=64&&value.as_bytes()[0].is_ascii_alphanumeric()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-".contains(&b))}
fn safe_label(value:&str)->bool{!value.trim().is_empty()&&value.len()<=120&&!value.chars().any(|c|c.is_control()||matches!(c,'\\'|'/'|'*'))}
fn repo_part(value:&str)->bool{!value.is_empty()&&value.len()<=100&&value!="."&&value!=".."&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))}
fn source_url(raw:&str)->Result<(String,Option<String>),String>{
    if raw.len()>512||raw.chars().any(|c|c.is_control()||c.is_whitespace()||c=='\\'){return Err("Invalid GitHub theme URL.".into());}
    let url=Url::parse(raw).map_err(|_|"Invalid GitHub theme URL.")?;
    if url.scheme()!="https"||url.host_str()!=Some("github.com")||url.port().is_some()||!url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some(){return Err("Use a public HTTPS GitHub repository or release URL.".into());}
    let parts:Vec<_>=url.path().trim_end_matches('/').trim_start_matches('/').split('/').collect();
    if parts.len()<2||!parts[..2].iter().all(|v|repo_part(v)){return Err("Invalid GitHub repository.".into());}
    let tag=match &parts[2..]{[]|["releases"]|["releases","latest"]=>None,["releases","tag",tag] if tag_version(tag).is_some()=>Some((*tag).to_owned()),_=>return Err("Use a repository or a stable numeric release tag URL.".into())};
    Ok((format!("https://github.com/{}/{}",parts[0].to_ascii_lowercase(),parts[1].to_ascii_lowercase()),tag))
}
pub(crate) fn compatible(d:&Descriptor,app:&str)->bool{
    match (version(&d.min_app_version),version(&d.max_app_version_exclusive),version(app)){
        (Some(min),Some(max),Some(current))=>min<max&&min<=current&&current<max,_=>false
    }
}
fn valid_descriptor(d:&Descriptor)->bool{
    safe_id(&d.id)&&safe_label(&d.name)&&safe_label(&d.author)&&version(&d.version).is_some()&&
    source_url(&d.source).is_ok_and(|(source,tag)|source==d.source&&tag.is_none())&&
    crate::appearance::name_valid(&d.css_entry)&&tag_version(&d.tag)==Some(d.version.as_str())&&
    version(&d.min_app_version).zip(version(&d.max_app_version_exclusive)).is_some_and(|(a,b)|a<b)&&
    d.css_sha256.len()==64&&d.css_sha256.bytes().all(|b|b.is_ascii_hexdigit())
}
fn palette(css:&str)->Result<String,String>{
    if css.len()>16*1024||!crate::appearance::css_valid(css){return Err("Unsafe theme CSS.".into());}
    let text=css.trim();
    let (selector,body)=text.split_once('{').ok_or("Theme must contain a :root palette.")?;
    if selector.trim()!=":root"||!body.ends_with('}'){return Err("Remote themes support only one :root color palette.".into());}
    let body=&body[..body.len()-1];
    let mut colors=BTreeMap::new();
    for declaration in body.split(';').map(str::trim).filter(|s|!s.is_empty()){
        let (key,value)=declaration.split_once(':').ok_or("Invalid palette declaration.")?;
        let key=key.trim().strip_prefix("--up-").ok_or("Unsupported theme variable.")?;
        let color=value.trim();
        if !KEYS.contains(&key)||!matches!(color.len(),4|5|7|9)||!color.starts_with('#')||!color[1..].bytes().all(|b|b.is_ascii_hexdigit())||colors.insert(key,color).is_some(){return Err("Remote palettes require unique literal hexadecimal colors.".into());}
    }
    if colors.len()!=KEYS.len(){return Err("Theme must define all nine palette colors.".into());}
    Ok(format!(":root{{{}}}\n",KEYS.iter().map(|k|format!("--up-{k}:{};",colors[k])).collect::<String>()))
}
pub(crate) fn filename(d:&Descriptor)->String{format!("github-{}-{}.css",d.id.to_ascii_lowercase(),&hash(format!("{}|{}",d.source,d.id))[..16])}
pub(crate) fn stored_descriptor(css:&str)->Result<Option<Descriptor>,String>{
    let Some(rest)=css.strip_prefix(PREFIX)else{return Ok(None);};
    let (header,body)=rest.split_once(" */\n").ok_or("Invalid managed theme header.")?;
    if header.len()>4096{return Err("Invalid managed theme header.".into());}
    let d:Descriptor=serde_json::from_str(header).map_err(|_|"Invalid managed theme metadata.")?;
    if !valid_descriptor(&d)||palette(body)?!=body||hash(body)!=d.css_sha256{return Err("Managed theme content changed or is unsafe.".into());}
    Ok(Some(d))
}
fn stored_css(d:&Descriptor,css:&str)->Result<String,String>{
    let header=serde_json::to_string(d).map_err(|_|"Invalid theme descriptor.")?;
    if header.contains("*/"){return Err("Invalid theme descriptor.".into());}
    Ok(format!("{PREFIX}{header} */\n{css}"))
}
fn parse_package(bytes:&[u8],source:&str,tag:&str,app:&str)->Result<(Descriptor,String),String>{
    if bytes.len()>PACKAGE_LIMIT{return Err("Theme package exceeds its limit.".into());}
    let package:Package=serde_json::from_slice(bytes).map_err(|_|"Malformed or unsupported theme package.")?;
    if package.format!="updainium-theme"||package.schema_version!=1||package.source!=source||tag_version(tag)!=Some(package.version.as_str())||package.files.len()!=1||!crate::appearance::name_valid(&package.css_entry){return Err("Theme package identity, version or CSS entry does not match the release.".into());}
    let css=palette(package.files.get(&package.css_entry).ok_or("Theme CSS entry is missing.")?)?;
    let d=Descriptor{id:package.id,name:package.name,author:package.author,version:package.version,source:package.source,css_entry:package.css_entry,min_app_version:package.min_app_version,max_app_version_exclusive:package.max_app_version_exclusive,tag:tag.to_owned(),css_sha256:hash(&css)};
    if !valid_descriptor(&d){return Err("Invalid theme descriptor.".into());}
    if !compatible(&d,app){return Err("Theme is incompatible with this Updainium version.".into());}
    Ok((d,css))
}
fn release(source:&str,value:&Value)->Result<Option<Release>,String>{
    if value["draft"].as_bool()!=Some(false)||value["prerelease"].as_bool()!=Some(false){return Ok(None);}
    let Some(tag)=value["tag_name"].as_str().filter(|v|tag_version(v).is_some())else{return Ok(None);};
    let assets=value["assets"].as_array().filter(|v|v.len()<=1000).ok_or("Invalid release assets.")?;
    let matching:Vec<_>=assets.iter().filter(|v|v["name"].as_str()==Some("updainium-theme.json")).collect();
    if matching.is_empty(){return Ok(None);}
    if matching.len()!=1{return Err("Ambiguous theme release asset.".into());}
    let asset=matching[0];
    if !asset["size"].as_u64().is_some_and(|v|v>0&&v<=PACKAGE_LIMIT as u64){return Err("Theme release asset exceeds its size limit.".into());}
    let expected=format!("{source}/releases/download/{tag}/updainium-theme.json");
    let actual=Url::parse(asset["browser_download_url"].as_str().ok_or("Theme release download is missing.")?).map_err(|_|"Invalid theme release download.")?;
    let target=Url::parse(&expected).map_err(|_|"Invalid theme release identity.")?;
    let actual_parts:Vec<_>=actual.path().split('/').collect();
    let target_parts:Vec<_>=target.path().split('/').collect();
    // GitHub owner/repository names are case-insensitive, but release tags and asset names are exact identities.
    let exact_path=actual_parts.len()==target_parts.len()&&actual_parts.len()>=3&&actual_parts[1].eq_ignore_ascii_case(target_parts[1])&&actual_parts[2].eq_ignore_ascii_case(target_parts[2])&&actual_parts[3..]==target_parts[3..];
    if actual.origin()!=target.origin()||actual.query().is_some()||actual.fragment().is_some()||!actual.username().is_empty()||actual.password().is_some()||!exact_path{return Err("Theme release download identity changed.".into());}
    let digest=match asset.get("digest"){
        None|Some(Value::Null)=>None,
        Some(v)=>Some(v.as_str().and_then(|s|s.strip_prefix("sha256:")).filter(|s|s.len()==64&&s.bytes().all(|b|b.is_ascii_hexdigit())).ok_or("Invalid publisher checksum.")?.to_ascii_lowercase()),
    };
    let changelog=value["body"].as_str().unwrap_or("").chars().take(12000).collect();
    Ok(Some(Release{choice:Choice{tag:tag.into(),version:tag_version(tag).unwrap().into(),asset:"updainium-theme.json".into(),changelog,published_sha256:digest},url:actual}))
}
async fn releases(cache:&PageCache,tokens:&ApiTokenState,source:&str,tag:Option<&str>)->Result<(Vec<Release>,bool),String>{
    let repo=source.strip_prefix("https://github.com/").ok_or("Invalid source.")?;
    let endpoint=match tag{Some(v)=>format!("https://api.github.com/repos/{repo}/releases/tags/{v}"),None=>format!("https://api.github.com/repos/{repo}/releases?per_page=20&page=1")};
    let page=if tag.is_some(){provider_http::fetch_page(cache,tokens,vec![endpoint],Mode::History,None).await?}else{provider_http::fetch_release_list(cache,tokens,vec![endpoint],Mode::History,None).await?};
    let mut rows=Vec::new();
    if let Some(tag)=tag{
        if page.payload["tag_name"].as_str()!=Some(tag){return Err("GitHub release tag changed.".into());}
        if let Some(row)=release(source,&page.payload)?{rows.push(row);}
    }else{
        let values=page.payload.as_array().filter(|v|v.len()<=100).ok_or("Invalid release list.")?;
        for value in values{if let Some(row)=release(source,value)?{rows.push(row);}}
    }
    let mut tags=std::collections::BTreeSet::new();
    if rows.iter().any(|row|!tags.insert(row.choice.tag.clone())){return Err("Duplicate theme release tag.".into());}
    rows.sort_by(|a,b|version(&b.choice.version).cmp(&version(&a.choice.version)));
    Ok((rows,tag.is_some()||page.has_next==Some(false)))
}
fn asset_client()->Result<Client,String>{
    Client::builder().no_proxy().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(25))
    .redirect(reqwest::redirect::Policy::custom(|attempt|{
        let url=attempt.url();
        if attempt.previous().len()<4&&url.scheme()=="https"&&url.port().is_none()&&url.username().is_empty()&&url.password().is_none()&&url.fragment().is_none()&&matches!(url.host_str(),Some("release-assets.githubusercontent.com"|"objects.githubusercontent.com"|"github-releases.githubusercontent.com")){attempt.follow()}else{attempt.stop()}
    })).build().map_err(|_|"Theme download client unavailable.".into())
}
async fn download(client:Client,url:Url,expected:Option<&str>)->Result<Vec<u8>,String>{
    let mut response=client.get(url).header("User-Agent","Updainium").send().await.map_err(|_|"Theme download failed.".to_owned())?;
    if !response.status().is_success(){return Err(format!("Theme download failed (HTTP {}).",response.status().as_u16()));}
    if response.content_length().is_some_and(|v|v>PACKAGE_LIMIT as u64){return Err("Theme download exceeds its limit.".into());}
    let mut bytes=Vec::new();
    while let Some(chunk)=response.chunk().await.map_err(|_|"Theme download interrupted.")?{
        if chunk.len()>PACKAGE_LIMIT.saturating_sub(bytes.len()){return Err("Theme download exceeds its limit.".into());}
        bytes.extend_from_slice(&chunk);
    }
    if expected.is_some_and(|v|v!=hash(&bytes).as_str()){return Err("Theme publisher checksum mismatch.".into());}
    Ok(bytes)
}
async fn preview(cache:&PageCache,tokens:&ApiTokenState,source:&str,tag:&str)->Result<Preview,String>{
    if tag_version(tag).is_none(){return Err("Use a stable numeric release tag.".into());}
    let (rows,_)=releases(cache,tokens,source,Some(tag)).await?;
    let row=rows.into_iter().next().ok_or("No compatible theme package on this release.")?;
    let bytes=download(asset_client()?,row.url,row.choice.published_sha256.as_deref()).await?;
    let (descriptor,css)=parse_package(&bytes,source,tag,env!("CARGO_PKG_VERSION"))?;
    let filename=filename(&descriptor);
    Ok(Preview{descriptor,filename,css,package_sha256:hash(&bytes),publisher_verified:row.choice.published_sha256.is_some(),changelog:row.choice.changelog})
}
#[tauri::command]
pub(crate) async fn theme_discover(source:String,cache:tauri::State<'_,PageCache>,tokens:tauri::State<'_,ApiTokenState>,request_id:Option<String>,requests:tauri::State<'_,provider_http::MetadataRequests>)->Result<Discovery,String>{
    let (source,tag)=source_url(&source)?;
    let (rows,complete)=requests.run(request_id,releases(&cache,&tokens,&source,tag.as_deref())).await?;
    let choices=rows.into_iter().map(|row|row.choice).collect();
    Ok(Discovery{source,choices,complete})
}
#[tauri::command]
pub(crate) async fn theme_preview_remote(source:String,tag:String,cache:tauri::State<'_,PageCache>,tokens:tauri::State<'_,ApiTokenState>,request_id:Option<String>,requests:tauri::State<'_,provider_http::MetadataRequests>)->Result<Preview,String>{
    let (source,explicit)=source_url(&source)?;
    if explicit.as_deref().is_some_and(|v|v!=tag){return Err("Theme release selection changed.".into());}
    requests.run(request_id,preview(&cache,&tokens,&source,&tag)).await
}
fn commit(config:&std::path::Path,review:&Preview,expected:Option<&str>)->Result<ThemeState,String>{
    let state=theme_manager::snapshot(config)?;
    if let Some(old)=state.themes.iter().find(|row|row.name.eq_ignore_ascii_case(&review.filename)){
        let descriptor=stored_descriptor(&old.css)?.ok_or("A local theme occupies this name.")?;
        if descriptor.source!=review.descriptor.source||descriptor.id!=review.descriptor.id||old.revision.as_str()!=expected.unwrap_or(""){return Err("Installed theme changed or belongs to another source.".into());}
    }else if expected.is_some(){return Err("Installed theme disappeared; review again.".into());}
    if !compatible(&review.descriptor,env!("CARGO_PKG_VERSION"))||filename(&review.descriptor)!=review.filename{return Err("Theme package is incompatible or its local identity changed.".into());}
    let css=stored_css(&review.descriptor,&review.css)?;
    theme_manager::install(config,&review.filename,&css,expected)
}
#[tauri::command]
pub(crate) async fn theme_install_remote(app:tauri::AppHandle,source:String,tag:String,package_sha256:String,expected:Option<String>,cache:tauri::State<'_,PageCache>,tokens:tauri::State<'_,ApiTokenState>)->Result<ThemeState,String>{
    let (source,explicit)=source_url(&source)?;
    if explicit.as_deref().is_some_and(|v|v!=tag){return Err("Theme release selection changed.".into());}
    let reviewed=preview(&cache,&tokens,&source,&tag).await?;
    if reviewed.package_sha256!=package_sha256{return Err("Theme package changed since preview; review again.".into());}
    theme_manager::worker(app,move|dir|commit(dir,&reviewed,expected.as_deref())).await
}
#[cfg(test)]mod tests{
    use super::*;
    fn example()->Vec<u8>{include_bytes!("../../examples/theme/updainium-theme.json").to_vec()}
    #[test]fn package_contract_and_stored_descriptor(){
        let bytes=example();let source="https://github.com/example/updainium-theme";
        let (d,css)=parse_package(&bytes,source,"v1.0.0","2.0.1").unwrap();
        assert_eq!(stored_descriptor(&stored_css(&d,&css).unwrap()).unwrap(),Some(d.clone()));
        assert!(parse_package(&bytes,source,"v1.0.1","2.0.1").is_err());
        assert!(parse_package(&bytes,source,"v1.0.0","3.0.0").is_err());
        assert!(parse_package(&bytes,"https://github.com/other/theme","v1.0.0","2.0.1").is_err());
        for v in ["body{display:none}",":root{--up-bg:url(x)}",":root{--up-bg:#fff;--up-bg:#000;}"]{assert!(palette(v).is_err());}
        let mut bad:Value=serde_json::from_slice(&bytes).unwrap();bad["files"]["../escape.js"]=Value::String("alert(1)".into());
        assert!(parse_package(&serde_json::to_vec(&bad).unwrap(),source,"v1.0.0","2.0.1").is_err());
        let mut corrupt=stored_css(&d,&css).unwrap();corrupt.push_str("body{display:none}");assert!(stored_descriptor(&corrupt).is_err());
    }
    #[test]fn installed_package_replacement_preserves_active_selection_and_rejects_stale_revision(){
        let dir=std::env::temp_dir().join(format!("updainium-theme-package-{}-{}",std::process::id(),crate::external_store::now_ms()));
        std::fs::create_dir(&dir).unwrap();
        let source="https://github.com/example/updainium-theme";
        let bytes=example();let (descriptor,css)=parse_package(&bytes,source,"v1.0.0",env!("CARGO_PKG_VERSION")).unwrap();
        let name=filename(&descriptor);
        let first=Preview{descriptor,filename:name.clone(),css,package_sha256:hash(&bytes),publisher_verified:false,changelog:String::new()};
        let state=commit(&dir,&first,None).unwrap();
        let revision=state.themes[0].revision.clone();
        theme_manager::apply(&dir,Some(&name),Some(&revision)).unwrap();
        let mut next:Value=serde_json::from_slice(&bytes).unwrap();next["version"]="1.1.0".into();
        next["files"]["palette.css"]=next["files"]["palette.css"].as_str().unwrap().replace("#1e1e2e","#123456").into();
        let next=serde_json::to_vec(&next).unwrap();
        let (descriptor,css)=parse_package(&next,source,"v1.1.0",env!("CARGO_PKG_VERSION")).unwrap();
        let update=Preview{descriptor,filename:name.clone(),css,package_sha256:hash(&next),publisher_verified:false,changelog:String::new()};
        assert!(commit(&dir,&update,Some("stale")).is_err());
        assert_eq!(theme_manager::snapshot(&dir).unwrap().themes[0].revision,revision);
        let updated=commit(&dir,&update,Some(&revision)).unwrap();
        assert_eq!(updated.active.as_deref(),Some(name.as_str()));
        assert_eq!(updated.themes[0].descriptor.as_ref().unwrap().version,"1.1.0");
        assert_ne!(updated.themes[0].revision,revision);
        assert!(commit(&dir,&first,Some(&revision)).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn http_fixture(status:&str,body:&[u8])->(Url,std::thread::JoinHandle<String>){
        use std::io::{Read,Write};
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();let address=listener.local_addr().unwrap();
        let mut response=format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",body.len()).into_bytes();response.extend_from_slice(body);
        let task=std::thread::spawn(move||{
            let (mut stream,_)=listener.accept().unwrap();stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            let mut request=Vec::new();let mut buf=[0;1024];
            while !request.ends_with(b"\r\n\r\n"){let n=stream.read(&mut buf).unwrap();if n==0{break;}request.extend_from_slice(&buf[..n]);assert!(request.len()<16384);}
            let _=stream.write_all(&response);
            String::from_utf8(request).unwrap()
        });
        (Url::parse(&format!("http://{address}/theme")).unwrap(),task)
    }
    #[test]fn mocked_package_transport_verifies_bytes_and_limits(){
        tauri::async_runtime::block_on(async{
            let client=Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(4)).build().unwrap();
            let data=example();let digest=hash(&data);
            let (url,task)=http_fixture("200 OK",&data);
            assert_eq!(download(client.clone(),url,Some(&digest)).await.unwrap(),data);
            assert!(!task.join().unwrap().to_ascii_lowercase().contains("authorization:"));
            let (url,task)=http_fixture("200 OK",&data);
            assert!(download(client.clone(),url,Some(&"0".repeat(64))).await.unwrap_err().contains("checksum"));task.join().unwrap();
            let (url,task)=http_fixture("200 OK",&vec![b'x';PACKAGE_LIMIT+1]);
            assert!(download(client.clone(),url,None).await.is_err());task.join().unwrap();
            let (url,task)=http_fixture("404 Not Found",b"");
            assert!(download(client,url,None).await.is_err());task.join().unwrap();
        });
    }
    #[test]fn release_and_source_bindings_are_exact(){
        assert_eq!(source_url("https://github.com/Owner/Theme/releases/tag/v1.0.0").unwrap(),("https://github.com/owner/theme".into(),Some("v1.0.0".into())));
        for raw in ["https://evil.example/owner/theme","https://github.com/owner/theme?token=x","https://github.com/owner/theme/releases/download/v1.0.0/file","https://github.com/owner/theme/releases/tag/../other"]{assert!(source_url(raw).is_err());}
        let source="https://github.com/example/updainium-theme";
        let mut value=serde_json::json!({"draft":false,"prerelease":false,"tag_name":"v1.0.0","assets":[{"name":"updainium-theme.json","size":100,"browser_download_url":format!("{source}/releases/download/v1.0.0/updainium-theme.json"),"digest":format!("sha256:{}","a".repeat(64))}]});
        assert!(release(source,&value).unwrap().is_some());
        value["assets"][0]["browser_download_url"]="https://github.com/Example/Updainium-Theme/releases/download/v1.0.0/updainium-theme.json".into();
        assert!(release(source,&value).unwrap().is_some());
        for path in ["V1.0.0/updainium-theme.json","v1.0.0/Updainium-theme.json"]{
            value["assets"][0]["browser_download_url"]=format!("{source}/releases/download/{path}").into();
            assert!(release(source,&value).is_err());
        }
        value["assets"][0]["browser_download_url"]="https://evil.example/updainium-theme.json".into();
        assert!(release(source,&value).is_err());
    }
}
