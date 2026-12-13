//! Shared built-in release selection for GUI refresh and closed-GUI live checks.
//! Custom providers and arbitrary user regex policies retain the JS engine;
//! closed-GUI checks additionally support the two shared extraction templates.
use crate::{external,private_provider::{PrivateAccess,Provider,Scope},version_semantics};
use reqwest::Url;
use serde::Serialize;
use serde_json::{Value,json};
use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone,Debug,Serialize)]
struct Asset{
    name:String,browser_download_url:String,
    #[serde(skip_serializing_if="Option::is_none")]sha256:Option<String>,
    #[serde(rename="apiUrl",skip_serializing_if="Option::is_none")]api_url:Option<String>,
    #[serde(rename="integrityInvalid",skip_serializing_if="Option::is_none")]integrity_invalid:Option<bool>,
}
#[derive(Clone,Debug,Serialize)]
struct Release{
    #[serde(skip_serializing_if="Option::is_none")]tag_name:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]name:Option<String>,
    #[serde(rename="webUrl",skip_serializing_if="Option::is_none")]web_url:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]published_at:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]body:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]prerelease:Option<bool>,
    assets:Vec<Asset>,
}
impl Release{
    fn tag(&self)->&str{self.tag_name.as_deref().or(self.name.as_deref()).unwrap_or("")}
}
#[derive(Clone,Debug,Serialize)]
pub(crate) struct Choice{
    release:Release,asset:Option<Asset>,
    #[serde(rename="downloadUrl",skip_serializing_if="Option::is_none")]download_url:Option<String>,
}
fn field(v:&Value,key:&str)->Option<String>{v[key].as_str().filter(|s|!s.is_empty()).map(str::to_owned)}
fn digest(v:&Value)->Result<Option<String>,String>{
    let mut previous=None;
    for key in ["digest","sha256"]{
        if v[key].is_null(){continue;}
        let raw=v[key].as_str().ok_or("Malformed published checksum.")?;
        let normalized=crate::normalize_expected_sha256(Some(raw.to_owned()))?.ok_or("Missing published checksum.")?;
        if previous.as_ref().is_some_and(|value|value!=&normalized){return Err("Conflicting published checksums.".into());}
        previous=Some(normalized);
    }
    Ok(previous)
}
fn asset(v:&Value,links:bool)->Option<Asset>{
    let (sha256,integrity_invalid)=match digest(v){Ok(value)=>(value,None),Err(_)=>(None,Some(true))};
    if !v.is_object(){return None;}
    Some(Asset{name:field(v,"name").unwrap_or_default(),browser_download_url:if links{field(v,"direct_asset_url").or_else(||field(v,"url")).unwrap_or_default()}else{field(v,"browser_download_url").unwrap_or_default()},sha256,integrity_invalid,api_url:if links{None}else{field(v,"url")}})
}
fn normalize(v:&Value)->Option<Release>{
    if !v.is_object()||["draft","prerelease"].iter().any(|key|!v[*key].is_null()&&!v[*key].is_boolean())||v["draft"].as_bool()==Some(true){return None;}
    let assets=if let Some(a)=v["assets"].as_array(){a.iter().filter_map(|a|asset(a,false)).collect()}
        else if let Some(a)=v["assets"]["links"].as_array(){a.iter().filter_map(|a|asset(a,true)).collect()}else{vec![]};
    Some(Release{tag_name:field(v,"tag_name"),name:field(v,"name"),web_url:field(v,"html_url").or_else(||field(&v["_links"],"self")),
        published_at:field(v,"published_at").or_else(||field(v,"released_at")).or_else(||field(v,"created_at")),
        body:field(v,"body").or_else(||field(v,"description")),prerelease:v["prerelease"].as_bool(),assets})
}
pub(crate) fn access(source:&Value)->Result<Option<PrivateAccess>,String>{
    let Some(provider)=source["privateProvider"].as_str()else{
        return if source["privateProvider"].is_null(){Ok(None)}else{Err("Invalid private provider.".into())};
    };
    serde_json::from_value(json!({"provider":provider,"repositoryUrl":source["url"]})).map(Some).map_err(|_|"Invalid private provider.".into())
}
fn safe_url(asset:&Asset,scope:Option<&Scope>,private_github:bool)->Option<String>{
    let raw=if private_github{asset.api_url.as_deref()?}else if scope.is_some_and(Scope::is_gitea){asset.api_url.as_deref().unwrap_or(&asset.browser_download_url)}else{&asset.browser_download_url};
    let url=Url::parse(raw).ok()?;
    if url.scheme()!="https"||url.host_str().is_none()||!url.username().is_empty()||url.password().is_some()||url.fragment().is_some(){return None;}
    if url.query_pairs().any(|(key,_)|matches!(key.to_ascii_lowercase().as_str(),"token"|"access_token"|"private_token"|"api_key"|"apikey"|"password"|"auth"|"authorization")){return None;}
    if let Some(scope)=scope{scope.validate_asset(&url).ok()?;}
    Some(url.to_string())
}
fn safe_assets<'a>(release:&'a Release,scope:Option<&Scope>,private_github:bool)->Vec<(&'a Asset,String)>{
    if release.assets.len()>1000{return vec![];}
    let mut urls=HashMap::<String,usize>::new();let mut browser=HashMap::<String,usize>::new();let mut names=HashMap::<String,usize>::new();
    let mut candidates=Vec::new();
    for a in &release.assets{
        let name=(!a.name.trim().is_empty()).then(||a.name.to_lowercase());
        let b=safe_url(a,None,false);
        let u=safe_url(a,scope,private_github);
        if let Some(name)=&name{*names.entry(name.clone()).or_default()+=1;}
        if let Some(b)=&b{*browser.entry(b.clone()).or_default()+=1;}
        if let Some(u)=&u{*urls.entry(u.clone()).or_default()+=1;}
        if let (Some(name),Some(b),Some(u))=(name,b,u){candidates.push((a,name,b,u));}
    }
    candidates.into_iter().filter(|(a,n,b,u)|names.get(n)==Some(&1)&&browser.get(b)==Some(&1)&&urls.get(u)==Some(&1)&&
        a.integrity_invalid!=Some(true)&&a.name.len()<=1024&&!a.name.chars().any(|c|c.is_control()||matches!(c,'/'|'\\'))).map(|(a,_,_,u)|(a,u)).collect()
}
const ARCH:&[(&str,&[&str])]=&[("x86_64",&["x86_64","amd64","x64"]),("aarch64",&["aarch64","arm64","armv8"]),("x86",&["i386","i686","ia32","x86"]),("arm",&["armv7","armhf","arm"])];
const OS:&[(&str,&[&str])]=&[("windows",&["windows","win32","win64","win"]),("linux",&["linux"]),("macos",&["macos","darwin","osx","mac"])];
#[derive(Clone,Copy)]enum Boundary{Marker,Word,Universal,Channel}
fn mentions(s:&str,word:&str,boundary:Boundary)->bool{
    s.match_indices(word).any(|(i,_)|{
        let b=s.as_bytes();let end=i+word.len();
        let alphabet=|v:u8|match boundary{Boundary::Channel=>v.is_ascii_alphabetic(),_=>v.is_ascii_alphanumeric()};
        let left=i==0||!alphabet(b[i-1]);
        let right=end==b.len()||(!alphabet(b[end])&&match boundary{
            Boundary::Word=>b[end]!=b'_'||!b.get(end+1).is_some_and(u8::is_ascii_digit),
            Boundary::Universal=>b[end]!=b'_',_=>true
        });
        left&&right
    })
}
fn any(s:&str,words:&[&str],boundary:Boundary)->bool{words.iter().any(|w|mentions(s,w,boundary))}
fn os_words(os:&str)->&'static [&'static str]{OS.iter().find(|(name,_)|*name==os).map(|(_,words)|*words).unwrap_or(&[])}
fn aliases(arch:&str)->&'static [&'static str]{ARCH.iter().find(|(name,_)|*name==arch).map(|(_,words)|*words).unwrap_or(&[])}
fn specificity(name:&str,arch:&str)->Option<u8>{
    let n=name.to_ascii_lowercase();let own=any(&n,aliases(arch),Boundary::Word);
    let known=ARCH.iter().any(|(_,words)|any(&n,words,Boundary::Word));
    let universal=any(&n,&["universal","universal2"],Boundary::Universal);
    if known&&!own&&!universal{return None;}Some(if own{0}else if universal{1}else{2})
}
fn foreign(n:&str,os:&str,boundary:Boundary)->bool{
    OS.iter().any(|(other,words)|*other!=os&&any(n,words,boundary))||any(n,&["android","ios","freebsd","openbsd","netbsd"],boundary)
}
fn formats(os:&str,managed:bool)->&'static [&'static str]{
    match (os,managed){
        ("windows",true)=>&[".zip",".exe"],("linux",true)=>&[".appimage",".zip",".tar.gz"],("macos",true)=>&[".zip",".dmg"],
        ("windows",false)=>&[".msi",".exe",".zip"],("linux",false)=>&[".appimage",".deb",".rpm"],("macos",false)=>&[".dmg",".pkg"],_=>&[]
    }
}
fn best(mut candidates:Vec<(usize,u8,usize)>)->Option<usize>{
    candidates.sort_by_key(|(rank,specificity,_)|(*rank,*specificity));
    let first=candidates.first()?;
    if candidates.get(1).is_some_and(|v|v.0==first.0&&v.1==first.1){None}else{Some(first.2)}
}
fn select_asset(assets:&[(&Asset,String)],source:&Value,os:&str,arch:&str)->Option<usize>{
    let managed=source["portableDirectory"].as_str().is_some_and(|s|!s.is_empty());
    let selected=source["assetArchitecture"].as_str().filter(|s|*s!="auto").unwrap_or(arch);
    let extension=source["assetExtension"].as_str().filter(|s|!s.is_empty()).map(str::to_ascii_lowercase);
    let extension=if managed{Some(extension.unwrap_or_else(||formats(os,true)[0].to_owned()))}else{extension};
    let pattern=source["assetPattern"].as_str().filter(|s|!s.is_empty()).map(str::trim).map(str::to_ascii_lowercase);
    let local:Vec<usize>=(0..assets.len()).filter(|&i|{
        let a=assets[i].0;
        if !managed{return true;}
        let n=a.name.to_ascii_lowercase();
        let e=extension.as_deref().unwrap_or("");
        formats(os,true).contains(&e)&&n.ends_with(e)&&!foreign(&n,os,Boundary::Marker)&&
            (e!=".exe"||source["portableExecutable"].as_str().is_some_and(|s|!s.trim().is_empty())&&!any(&n,&["setup","installer","uninstaller"],Boundary::Marker)&&!installer_name(&n))
    }).collect();
    if let Some(pattern)=pattern{
        let mut matches=local.iter().copied().filter(|&i|{let a=assets[i].0;a.name.eq_ignore_ascii_case(&pattern)&&extension.as_deref().map_or(true,|e|a.name.to_ascii_lowercase().ends_with(e))&&specificity(&a.name,selected).is_some()});
        let first=matches.next()?;
        return matches.next().is_none().then_some(first);
    }
    if managed{
        let binary:Vec<_>=local.iter().copied().filter(|&i|{
            let n=assets[i].0.name.to_ascii_lowercase();
            !any(&n,&["source","sources","src","debug","symbols","pdb","sdk","checksum","checksums","sha256","sha512","signature","signatures","readme","license","changelog","notice"],Boundary::Marker)&&
                !(os=="windows"&&extension.as_deref()==Some(".zip")&&(any(&n,&["setup","installer","uninstaller"],Boundary::Marker)||installer_name(&n)))
        }).collect();
        let native:Vec<_>=binary.iter().copied().filter(|&i|any(&assets[i].0.name.to_ascii_lowercase(),os_words(os),Boundary::Marker)).collect();
        if !native.is_empty(){
            return best(native.iter().filter_map(|&i|specificity(&assets[i].0.name,selected).map(|s|(0,s,i))).collect());
        }
        let mut compatible=binary.iter().copied().filter(|&i|specificity(&assets[i].0.name,selected).is_some());
        let first=compatible.next()?;return compatible.next().is_none().then_some(first);
    }
    if let Some(extension)=extension{
        return best(local.iter().filter_map(|&i|{let a=assets[i].0;a.name.to_ascii_lowercase().ends_with(extension.as_str()).then(||specificity(&a.name,selected).map(|s|(0,s,i))).flatten()}).collect());
    }
    let candidates:Vec<_>=local.iter().filter_map(|&i|{
        let n=assets[i].0.name.to_ascii_lowercase();
        if foreign(&n,os,Boundary::Word)||any(&n,&["source","sources","src","debug","symbols","pdb","sdk","checksum","checksums","sha256","sha512","signature","signatures","readme","license","changelog","notice"],Boundary::Marker){return None;}
        specificity(&n,selected).map(|s|(i,n,s))
    }).collect();
    let extensions:Vec<_>=candidates.iter().filter_map(|(i,n,s)|formats(os,false).iter().position(|e|n.ends_with(*e)).map(|rank|(rank,*s,*i))).collect();
    if !extensions.is_empty(){return best(extensions);}
    let extensionless:Vec<_>=candidates.iter().filter(|(_,n,_)|!n.rsplit_once('.').is_some_and(|(_,suffix)|!suffix.is_empty()&&!suffix.contains('/'))).collect();
    let named:Vec<_>=extensionless.iter().filter(|(_,n,_)|any(n,os_words(os),Boundary::Word)).map(|(i,_,s)|(0,*s,*i)).collect();
    if !named.is_empty(){return best(named);}
    if assets.len()==1&&extensionless.len()==1{Some(extensionless[0].0)}else{None}
}
fn installer_name(name:&str)->bool{
    static RE:OnceLock<regex::Regex>=OnceLock::new();
    RE.get_or_init(||regex::Regex::new(r"(?:^|[^a-z0-9])unins[0-9]*(?:$|[^a-z0-9])").expect("fixed marker")).is_match(name)
}
fn preview(r:&Release)->bool{
    static RE:OnceLock<regex::Regex>=OnceLock::new();
    let tag=r.tag().split('+').next().unwrap_or("").to_ascii_lowercase();
    r.prerelease==Some(true)||any(&tag,&["beta","alpha","rc","pre","dev","nightly","preview","canary"],Boundary::Channel)||
        r.prerelease!=Some(false)&&RE.get_or_init(||regex::Regex::new(r"^v?[0-9]+(?:\.[0-9]+)*-").expect("fixed marker")).is_match(&tag)
}
fn channel_matches(r:&Release,channel:&str)->bool{
    let tag=r.tag().split('+').next().unwrap_or("").to_ascii_lowercase();
    match channel{"stable"=>!preview(r),"pre-release"=>true,"nightly"=>any(&tag,&["nightly","canary","dev"],Boundary::Channel),"alpha"|"beta"=>mentions(&tag,channel,Boundary::Channel),_=>false}
}
fn skipped(source:&Value,tag:&str)->bool{
    source["skippedVersions"].as_array().is_some_and(|a|a.iter().any(|v|v.as_str()==Some(tag)))||
    source["skippedVersion"].as_str().is_some_and(|s|version_semantics::equivalent(s,tag))
}
#[cfg(test)]
fn supported(source:&Value,os:&str,arch:&str)->bool{supported_policy(source,os,arch,false)}
fn supported_policy(source:&Value,os:&str,arch:&str,templates:bool)->bool{
    let absent=|key:&str|source[key].is_null()||source[key].as_str()==Some("");
    let extraction=absent("versionExtractionPattern")||templates&&source["versionExtractionPattern"].as_str().is_some_and(version_semantics::template_supported)&&
        (source["versionExtractionSource"].is_null()||matches!(source["versionExtractionSource"].as_str(),Some("tag"|"asset")));
    !formats(os,false).is_empty()&&!aliases(arch).is_empty()&&
    absent("releaseTagPattern")&&extraction&&
    (absent("assetPattern")||source["assetPatternMode"].as_str()==Some("exact")&&source["assetPattern"].as_str().is_some_and(|s|s.is_ascii()&&!s.trim().is_empty()&&s.len()<=1024))&&
    (source["assetArchitecture"].is_null()||source["assetArchitecture"].as_str().is_some_and(|s|s=="auto"||!aliases(s).is_empty()))&&
    (source["updateChannel"].is_null()||matches!(source["updateChannel"].as_str(),Some("stable"|"pre-release"|"alpha"|"beta"|"nightly")))&&
    (source["assetExtension"].is_null()||source["assetExtension"].as_str().is_some_and(|s|s.is_ascii()&&s.len()<=64))
}
pub(crate) fn select(payload:&Value,source:&Value,os:&str,arch:&str)->Result<Option<Choice>,String>{
    select_policy(payload,source,os,arch,false)
}
fn selected_normalization(source:&Value,release:&Release,asset:&Asset)->Option<String>{
    let pattern=source["versionExtractionPattern"].as_str().filter(|v|!v.is_empty())?;
    let input=if source["versionExtractionSource"].as_str()==Some("asset"){asset.name.as_str()}else{release.tag()};
    version_semantics::template_extract(pattern,input)
}
fn bounded_selection_value(value:&Value,remaining:&mut usize,depth:usize)->bool{
    if depth>64{return false;}
    let charge=match value{Value::String(s)=>s.len().saturating_add(16),_=>16};
    let Some(left)=remaining.checked_sub(charge)else{return false;};*remaining=left;
    match value{
        Value::Array(rows)=>rows.iter().all(|row|bounded_selection_value(row,remaining,depth+1)),
        Value::Object(rows)=>rows.iter().all(|(key,row)|{
            let Some(left)=remaining.checked_sub(key.len().saturating_add(8))else{return false;};*remaining=left;
            bounded_selection_value(row,remaining,depth+1)
        }),
        _=>true,
    }
}
fn validate_selection_input(payload:&Value,source:&Value)->Result<(),String>{
    const LIMIT:usize=8*1024*1024; // Includes per-node overhead, not just string bytes.
    let mut budget=LIMIT;
    if !bounded_selection_value(payload,&mut budget,0)||!bounded_selection_value(source,&mut budget,0){return Err("Release selection input exceeds its bounded complexity.".into());}
    let valid_row=|row:&Value|row["assets"].as_array().or_else(||row["assets"]["links"].as_array()).is_none_or(|assets|assets.len()<=1000);
    if !payload.as_array().map_or_else(||valid_row(payload),|rows|rows.len()<=500&&rows.iter().all(valid_row)){return Err("Release selection exceeds the release or asset count limit.".into());}
    Ok(())
}
fn select_policy(payload:&Value,source:&Value,os:&str,arch:&str,templates:bool)->Result<Option<Choice>,String>{
    validate_selection_input(payload,source)?;
    if !supported_policy(source,os,arch,templates){return Ok(None);}
    let access=access(source)?;let scope=access.as_ref().map(Scope::from_access).transpose()?;
    let private_github=access.as_ref().is_some_and(|a|a.provider==Provider::Github);
    let mut releases:Vec<_>=match payload.as_array(){Some(a)=>a.iter().filter_map(normalize).collect(),None=>normalize(payload).into_iter().collect()};
    // Native ASCII filename boundaries match the shared GUI rules for this supported subset.
    if releases.len()>500||releases.iter().any(|r|r.assets.len()>1000||r.assets.iter().any(|a|!a.name.is_ascii()||a.name.len()>1024)){return Ok(None);}
    if templates&&source["versionExtractionPattern"].as_str().is_some_and(|v|!v.is_empty())&&source["versionExtractionSource"].as_str()!=Some("asset")&&releases.iter().any(|r|!r.tag().is_ascii()||r.tag().len()>1024){return Ok(None);}
    let mut tags=HashMap::<String,usize>::new();
    let raw:Vec<&Value>=match payload.as_array(){Some(rows)=>rows.iter().collect(),None=>vec![payload]};
    for row in raw{
        if let Some(tag)=row["tag_name"].as_str().filter(|tag|valid_exact_tag(tag)){*tags.entry(tag.to_owned()).or_default()+=1;}
    }
    let channel=source["updateChannel"].as_str().unwrap_or("stable");
    releases.retain(|r|r.tag_name.as_ref().is_some_and(|tag|valid_exact_tag(tag)&&tags.get(tag)==Some(&1))&&channel_matches(r,channel));
    releases.sort_by(|a,b|{
        let rank=|r:&Release|(if channel=="pre-release"&&!preview(r){1}else{0},std::cmp::Reverse(r.published_at.as_deref().and_then(version_semantics::timestamp_ms).unwrap_or(0)));
        rank(a).cmp(&rank(b))
    });
    let first=releases.first().ok_or("No published release matches the selected update channel.")?.clone();
    let mut first_compatible=None;
    let extraction=source["versionExtractionPattern"].as_str().is_some_and(|v|!v.is_empty());
    let mut extraction_failed=false;
    for release in releases{
        let selected={
            let safe=safe_assets(&release,scope.as_ref(),private_github);
            select_asset(&safe,source,os,arch).map(|i|(safe[i].0.clone(),safe[i].1.clone()))
        };
        let Some((asset,url))=selected else{continue};
        if extraction&&selected_normalization(source,&release,&asset).is_none(){extraction_failed=true;continue;}
        let blocked=skipped(source,release.tag());
        let choice=Choice{release,asset:Some(asset),download_url:Some(url)};
        if !blocked{return Ok(Some(choice));}
        first_compatible.get_or_insert(choice);
    }
    if first_compatible.is_none()&&extraction_failed{return Err("No compatible asset contains a version matching the built-in extraction template.".into());}
    Ok(Some(first_compatible.unwrap_or(Choice{release:first,asset:None,download_url:None})))
}

#[tauri::command]
pub(crate) async fn select_builtin_release(payload:Value,source:Value,os:String,arch:String)->Result<Option<Choice>,String>{
    static WORKERS:OnceLock<std::sync::Arc<tokio::sync::Semaphore>>=OnceLock::new();
    let permit=WORKERS.get_or_init(||std::sync::Arc::new(tokio::sync::Semaphore::new(2))).clone().try_acquire_owned().map_err(|_|"Release selection workers are busy. Retry after the current check settles.")?;
    tauri::async_runtime::spawn_blocking(move||{let _permit=permit;select(&payload,&source,&os,&arch)}).await.map_err(|_|"Release selection worker failed.".to_owned())?
}

fn endpoint(base:&Url,segments:&[&str],query:&str)->Result<String,String>{
    let mut u=base.clone();u.set_path("/");u.set_query(None);u.set_fragment(None);
    u.path_segments_mut().map_err(|_|"Invalid provider URL.")?.pop_if_empty().extend(segments.iter().copied());
    u.set_query(Some(query));Ok(u.to_string())
}
fn endpoints(source:&Value)->Result<(Vec<String>,Option<PrivateAccess>,Provider),String>{
    let raw=source["url"].as_str().ok_or("Missing repository URL.")?;
    let repo=external::repository_url(raw)?;
    let parts:Vec<_>=repo.path().trim_matches('/').split('/').collect();
    if parts.len()<2||parts.len()>16||parts.iter().any(|p|p.is_empty()||p.len()>256||*p=="."||*p==".."||!p.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))){return Err("Unsupported built-in repository identity.".into());}
    let access=access(source)?;
    let provider=access.as_ref().map(|a|a.provider).unwrap_or_else(||match repo.host_str(){Some("github.com")=>Provider::Github,Some("gitlab.com")=>Provider::Gitlab,_=>Provider::Gitea});
    let origin=Url::parse(&repo.origin().ascii_serialization()).map_err(|_|"Invalid repository origin.")?;
    let path=parts.join("/");
    let mut urls=Vec::new();
    match provider{
        Provider::Github=>{
            if repo.host_str()!=Some("github.com")||repo.port().is_some()||parts.len()!=2{return Err("Unsupported GitHub repository identity.".into());}
            urls.push(endpoint(&Url::parse("https://api.github.com/").expect("fixed URL"),&["repos",parts[0],parts[1],"releases"],"per_page=100")?);
        }
        Provider::Gitlab=>urls.push(endpoint(&origin,&["api","v4","projects",&path,"releases"],"per_page=100")?),
        Provider::Gitea=>{
            if access.is_some()&&parts.len()!=2{return Err("Unsupported private Gitea repository identity.".into());}
            let mut first=vec!["api","v1","repos"];first.extend(parts.iter().copied());first.push("releases");
            urls.push(endpoint(&origin,&first,"limit=100")?);
            if access.is_none(){
                let mut second=vec!["api","v3","repos"];second.extend(parts.iter().copied());second.push("releases");
                urls.push(endpoint(&origin,&second,"per_page=100")?);
                urls.push(endpoint(&origin,&["api","v4","projects",&path,"releases"],"per_page=100")?);
            }
        }
    }
    Ok((urls,access,provider))
}
fn valid_exact_tag(tag:&str)->bool{!tag.trim().is_empty()&&tag.len()<=1024&&!matches!(tag,"."|"..")&&!tag.chars().any(char::is_control)}
fn historical_endpoints(source:&Value,tag:&str)->Result<(Vec<String>,Option<PrivateAccess>),String>{
    if !valid_exact_tag(tag){return Err("Invalid exact release tag.".into());}
    let (urls,access,provider)=endpoints(source)?;
    let urls=urls.into_iter().map(|raw|{
        let mut url=Url::parse(&raw).map_err(|_|"Invalid historical endpoint.")?;
        url.set_query(None);
        let gitlab=provider==Provider::Gitlab||url.path().starts_with("/api/v4/projects/");
        let mut path=url.path_segments_mut().map_err(|_|"Invalid historical endpoint.")?;
        if !gitlab{path.push("tags");}
        path.push(tag);
        drop(path);
        Ok(url.to_string())
    }).collect::<Result<Vec<_>,String>>()?;
    Ok((urls,access))
}
fn historical_binding(source:&Value)->Value{
    Value::Array(["id","url","privateProvider","appIdentifier","portableDirectory","portableExecutable","installerDirectory","trackingOnly","packageIdentity","updateAuthority","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource"]
        .iter().map(|key|source[*key].clone()).collect())
}
/// This proof is never deserialized from the webview or written to settings.
pub(crate) struct HistoricalProof{
    binding:Value,tag:String,asset_url:String,name:String,digest:Option<String>,reviewed:std::time::Instant
}
impl HistoricalProof{
    pub(crate) fn matches(&self,source:&Value,tag:&str,url:&str,name:&str,digest:Option<&str>)->bool{
        self.reviewed.elapsed()<=std::time::Duration::from_secs(300)&&self.binding==historical_binding(source)&&self.tag==tag&&self.asset_url==url&&self.name==name&&self.digest.as_deref()==digest
    }
}
pub(crate) fn prove_historical_payload(source:&Value,payload:&Value,tag:&str,url:&str,name:&str,digest:Option<&str>)->Result<HistoricalProof,String>{
    let refuse=||"The exact historical asset is no longer published or does not match the reviewed release.".to_owned();
    if !valid_exact_tag(tag)||!source["id"].as_str().is_some_and(external::valid_id)||!version_semantics::policy_allows(source,Some(tag),false)||(!payload["draft"].is_null()&&!payload["draft"].is_boolean()){return Err(refuse());}
    let release=normalize(payload).ok_or_else(refuse)?;
    if release.tag_name.as_deref()!=Some(tag)||release.assets.len()>1000{return Err(refuse());}
    let access=access(source)?;
    let scope=access.as_ref().map(Scope::from_access).transpose()?;
    let private_github=access.as_ref().is_some_and(|a|a.provider==Provider::Github);
    let matching=safe_assets(&release,scope.as_ref(),private_github).into_iter().filter(|(asset,endpoint)|asset.name.as_str()==name&&endpoint.as_str()==url&&asset.sha256.as_deref()==digest).count();
    if matching!=1{return Err(refuse());}
    Ok(HistoricalProof{binding:historical_binding(source),tag:tag.into(),asset_url:url.into(),name:name.into(),digest:digest.map(str::to_owned),reviewed:std::time::Instant::now()})
}
pub(crate) async fn historical_proof(source:&Value,tag:&str,url:&str,name:&str,digest:Option<&str>,cache:&crate::provider_http::PageCache,tokens:&crate::github::ApiTokenState)->Result<HistoricalProof,String>{
    let (urls,access)=historical_endpoints(source,tag)?;
    let page=crate::provider_http::fetch_page(cache,tokens,urls,crate::provider_http::Mode::History,access).await?;
    prove_historical_payload(source,&page.payload,tag,url,name,digest)
}
fn release_page(source:&Value,choice:&Choice,provider:Provider)->Option<String>{
    let tag=choice.release.tag_name.as_deref()?;
    if tag.is_empty()||tag=="."||tag==".."||tag.chars().any(char::is_control){return None;}
    let mut url=external::repository_url(source["url"].as_str()?).ok()?;
    let gitlab=provider==Provider::Gitlab||provider==Provider::Gitea&&choice.release.web_url.as_deref().is_some_and(|s|s.starts_with(&format!("{}/-/releases/",url.as_str().trim_end_matches('/'))));
    let mut segments=url.path_segments_mut().ok()?;
    segments.pop_if_empty();
    if gitlab{segments.extend(["-","releases",tag]);}else{segments.extend(["releases","tag",tag]);}
    drop(segments);Some(url.to_string())
}
pub(crate) struct Observation{pub version:String,pub normalized_version:Option<String>,pub tag:Option<String>,pub date:Option<String>,pub notes:Option<String>,pub page:Option<String>,pub prerelease:Option<bool>,pub name:String,pub url:String,pub sha256:Option<String>}
pub(crate) async fn observe(source:&Value,cache:&crate::provider_http::PageCache,tokens:&crate::github::ApiTokenState)->Result<Observation,String>{
    let os=std::env::consts::OS;let arch=std::env::consts::ARCH;
    if !supported_policy(source,os,arch,true){return Err("This release policy still requires the GUI.".into());}
    let (urls,access,provider)=endpoints(source)?;
    let page=crate::provider_http::fetch_release_list(cache,tokens,urls,crate::provider_http::Mode::PublicTracking,access).await?;
    if page.has_next!=Some(false){return Err("Release search is incomplete after the page limit. Review exact releases in the GUI.".into());}
    let choice=select_policy(&page.payload,source,os,arch,true)?.ok_or("This release response still requires the GUI.")?;
    let asset=choice.asset.as_ref().ok_or("No unambiguous compatible release asset.")?;
    let version=choice.release.tag();
    if version.is_empty()||version.len()>1024||version.chars().any(char::is_control){return Err("Missing or invalid exact release version.".into());}
    Ok(Observation{version:version.into(),normalized_version:selected_normalization(source,&choice.release,asset),tag:choice.release.tag_name.clone(),date:choice.release.published_at.clone(),notes:choice.release.body.clone(),page:release_page(source,&choice,provider),prerelease:choice.release.prerelease,name:asset.name.clone(),url:choice.download_url.clone().ok_or("Missing validated download URL.")?,sha256:asset.sha256.clone()})
}
#[cfg(test)]mod tests{
    use super::*;
    fn app(name:&str)->Value{json!({"name":name,"browser_download_url":format!("https://example.com/{name}")})}
    #[test]fn historical_tag_endpoint_and_asset_provenance(){
        let source=json!({"id":"app","url":"https://github.com/a/b","assetExtension":".zip"});
        let tag="release/v1+build";
        let urls=historical_endpoints(&source,tag).unwrap().0;
        assert_eq!(urls,vec!["https://api.github.com/repos/a/b/releases/tags/release%2Fv1+build"]);
        let asset=app("app.zip");
        let payload=json!({"tag_name":tag,"assets":[asset.clone()]});
        let url="https://example.com/app.zip";
        let proof=prove_historical_payload(&source,&payload,tag,url,"app.zip",None).unwrap();
        assert!(proof.matches(&source,tag,url,"app.zip",None));
        assert!(!proof.matches(&source,tag,"https://other.example/app.zip","app.zip",None));
        let mut changed=source.clone();changed["privateProvider"]=json!("github");
        assert!(!proof.matches(&changed,tag,url,"app.zip",None));
        for bad in [json!({"tag_name":"v1","assets":[asset.clone()]}),json!({"tag_name":tag,"draft":true,"assets":[asset.clone()]}),json!({"tag_name":tag,"assets":[asset.clone(),asset.clone()]}),json!([payload.clone()])]{
            assert!(prove_historical_payload(&source,&bad,tag,url,"app.zip",None).is_err());
        }
        assert!(prove_historical_payload(&source,&payload,tag,url,"app.zip",Some(&"a".repeat(64))).is_err());
        assert!(historical_endpoints(&source,"..").is_err());
        let gitlab=json!({"id":"app","url":"https://git.example/group/sub/app","privateProvider":"gitlab"});
        assert_eq!(historical_endpoints(&gitlab,"v1").unwrap().0,vec!["https://git.example/api/v4/projects/group%2Fsub%2Fapp/releases/v1"]);
    }
    #[test]fn shared_selection_fixtures(){
        let fixtures:Value=serde_json::from_str(include_str!("../../tests/fixtures/builtin-release-selection.json")).unwrap();
        for c in fixtures.as_array().unwrap(){
            let choice=select(&c["payload"],&c["source"],c["platform"]["os"].as_str().unwrap(),c["platform"]["arch"].as_str().unwrap()).unwrap().unwrap();
            assert_eq!(choice.release.tag(),c["tag"].as_str().unwrap(),"{}",c["name"]);
            assert_eq!(choice.asset.as_ref().map(|a|a.name.as_str()),c["asset"].as_str(),"{}",c["name"]);
        }
    }
    #[test]fn standalone_and_skip_policy(){
        let payload=json!([{"tag_name":"4.0.0.9","published_at":"2026-10-04T00:00:00Z","assets":[app("ContextMenuManager.exe")]},{"tag_name":"4.0.0.8","published_at":"2026-08-01T00:00:00Z","assets":[app("ContextMenuManager.exe")]}]);
        let mut source=json!({"url":"https://github.com/Jack251970/ContextMenuManager","portableDirectory":"C:/apps/cmm","portableExecutable":"ContextMenuManager.exe","assetExtension":".exe"});
        assert_eq!(select(&payload,&source,"windows","x86_64").unwrap().unwrap().release.tag(),"4.0.0.9");
        source["skippedVersions"]=json!(["4.0.0.9"]);
        assert_eq!(select(&payload,&source,"windows","x86_64").unwrap().unwrap().release.tag(),"4.0.0.8");
        source["portableExecutable"]=Value::Null;
        assert!(select(&payload,&source,"windows","x86_64").unwrap().unwrap().asset.is_none());
    }
    #[test]fn managed_auto_selection_ignores_auxiliary_archives(){
        let source=json!({"url":"https://github.com/a/b","portableDirectory":"C:/apps/a"});
        for name in ["app-win-checksum.zip","app-win-sha256.zip","app-win-signature.zip","app-win-license.zip","app-win-readme.zip"]{
            let only=json!({"tag_name":"2.0","assets":[app(name)]});
            assert!(select(&only,&source,"windows","x86_64").unwrap().unwrap().asset.is_none());
            let pair=json!({"tag_name":"2.0","assets":[app(name),app("app.zip")]});
            assert_eq!(select(&pair,&source,"windows","x86_64").unwrap().unwrap().asset.unwrap().name,"app.zip");
        }
    }
    #[test]fn native_rank_and_ambiguous_names(){
        let source=json!({"url":"https://github.com/owner/app"});
        let payload=json!({"tag_name":"2.0","assets":[app("app-win-arm64.exe"),app("app-win-x64.exe"),app("app-linux-x64.exe")]});
        assert_eq!(select(&payload,&source,"windows","x86_64").unwrap().unwrap().asset.unwrap().name,"app-win-x64.exe");
        let p=json!({"tag_name":"2.0","assets":[app("a.exe"),app("b.exe")]});
        assert!(select(&p,&source,"windows","x86_64").unwrap().unwrap().asset.is_none());
    }
    #[test]fn headless_templates_preserve_exact_tags_and_skip_non_extractable_assets(){
        let template=serde_json::from_str::<Value>(include_str!("../../src/lib/extractionTemplates.json")).unwrap()[1]["pattern"].clone();
        let source=json!({"url":"https://github.com/a/b","assetExtension":".exe","versionExtractionPattern":template,"versionExtractionSource":"asset"});
        let payload=json!([{"tag_name":"opaque-newest","published_at":"2026-03-01T00:00:00Z","assets":[app("app.exe")]},{"tag_name":"opaque-release","published_at":"2026-02-01T00:00:00Z","assets":[app("app-4.0.0.9.exe")]}]);
        assert!(select(&payload,&source,"windows","x86_64").unwrap().is_none());
        let choice=select_policy(&payload,&source,"windows","x86_64",true).unwrap().unwrap();
        assert_eq!(choice.release.tag(),"opaque-release");
        assert_eq!(selected_normalization(&source,&choice.release,choice.asset.as_ref().unwrap()).as_deref(),Some("4.0.0.9"));
        let mut skipped=source.clone();skipped["skippedVersions"]=json!(["opaque-release"]);
        assert_eq!(select_policy(&payload,&skipped,"windows","x86_64",true).unwrap().unwrap().release.tag(),"opaque-release");
        let mut arbitrary=source;arbitrary["versionExtractionPattern"]=json!("(.*)");
        assert!(select_policy(&payload,&arbitrary,"windows","x86_64",true).unwrap().is_none());
    }
    #[test]fn endpoint_and_plugin_subset(){
        let source=json!({"url":"https://gitlab.com/group/sub/app","privateProvider":"gitlab"});
        assert_eq!(endpoints(&source).unwrap().0[0],"https://gitlab.com/api/v4/projects/group%2Fsub%2Fapp/releases?per_page=100");
        assert!(!supported(&json!({"assetPattern":"app.*","assetPatternMode":"regex"}),"windows","x86_64"));
    }
}

#[cfg(test)]
mod selection_admission_tests{
    use super::*;
    #[test]fn raw_counts_and_size_are_checked_before_normalization(){
        let source=json!({});
        assert!(validate_selection_input(&json!(vec![json!({"draft":true});501]),&source).is_err());
        assert!(validate_selection_input(&json!({"assets":{"links":vec![json!(null);1001]}}),&source).is_err());
        assert!(validate_selection_input(&json!({"body":"a".repeat(8*1024*1024)}),&source).is_err());
        assert!(validate_selection_input(&json!([{"tag_name":"v1","assets":[]}]),&source).is_ok());
    }
}
