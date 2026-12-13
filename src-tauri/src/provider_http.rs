use crate::github::{self, ApiTokenState};
use futures_util::future::{AbortHandle,AbortRegistration,Abortable};
use crate::private_provider::{self, PrivateAccess, Scope, Credential, Provider};
use reqwest::{header::{HeaderMap, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED, ETAG, LINK}, Client, Url};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{collections::{HashMap, VecDeque},sync::{Arc,Weak,OnceLock,Mutex as StdMutex}, time::{Duration, Instant, SystemTime, UNIX_EPOCH}};
use tokio::sync::Mutex;
use tauri::Manager;

const MAX_BODY: usize = 2 * 1024 * 1024;
const MAX_CACHE: usize = 32;
const MAX_BUDGETS: usize = 128;
const TTL: Duration = Duration::from_secs(60);

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub payload: Value,
    pub has_next: Option<bool>,
    pub fetched_at: u64,
    pub cached: bool,
}
#[derive(Clone)]
struct Cached {
    page: Page,
    time: Instant,
    etag: Option<reqwest::header::HeaderValue>,
    last_modified: Option<reqwest::header::HeaderValue>,
}
#[derive(Default)]
struct State {
    pages: VecDeque<(String, Cached)>,
}
#[derive(Default)]
pub struct PageCache(Mutex<State>);

#[derive(Clone, Copy)]
pub enum Mode {
    PublicTracking,
    History,
    Search { allow_anonymous: bool },
}

fn now_epoch() -> u64 { SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() }
fn validated_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|_| "Invalid provider API URL.".to_owned())?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() ||
        url.password().is_some() || url.fragment().is_some() {
        return Err("Provider API URLs must use HTTPS without embedded credentials or fragments.".into());
    }
    // Credentials belong in the system keychain, never in URLs or cache keys.
    if url.query_pairs().any(|(key,_)| matches!(key.to_ascii_lowercase().as_str(),
        "token"|"access_token"|"private_token"|"api_key"|"apikey"|"password"|"auth"|"authorization")) {
        return Err("Provider API URLs must not contain credentials.".into());
    }
    Ok(url)
}
fn client(private: bool) -> Result<Client,String> {
    static PUBLIC:OnceLock<Client>=OnceLock::new();
    static PRIVATE:OnceLock<Client>=OnceLock::new();
    let slot=if private{&PRIVATE}else{&PUBLIC};
    if let Some(client)=slot.get(){return Ok(client.clone());}
    let built=Client::builder().connect_timeout(Duration::from_secs(8)).timeout(Duration::from_secs(25))
        .redirect(reqwest::redirect::Policy::custom(move |attempt| {
            if !private && attempt.previous().len() < 4 && attempt.url().scheme() == "https" &&
                attempt.url().username().is_empty() && attempt.url().password().is_none() &&
                attempt.previous().first().is_some_and(|url| url.origin() == attempt.url().origin()) {
                attempt.follow()
            } else { attempt.stop() }
        })).build().map_err(|_| "Could not initialize provider HTTP client.".to_owned())?;
    Ok(slot.get_or_init(||built).clone())
}
fn github_url(url: &Url) -> bool { url.host_str() == Some("api.github.com") && url.port().is_none() }
fn github_credential_endpoint(url:&Url)->bool{
    if !github_url(url){return false;}
    if url.path()=="/search/repositories"{return true;}
    let parts:Vec<_>=url.path().split('/').collect();
    let name=|value:&str|!value.is_empty()&&value.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b));
    matches!(parts.as_slice(),["","repos",owner,repo] | ["","repos",owner,repo,"releases"] if name(owner)&&name(repo))||matches!(parts.as_slice(),["","repos",owner,repo,"releases","tags",tag] if name(owner)&&name(repo)&&!tag.is_empty())
}
fn auth_scope(token: Option<&str>) -> String {
    token.map(|token| format!("{:x}", Sha256::digest(token.as_bytes()))).unwrap_or_else(|| "anonymous".into())
}
fn header_number(headers: &HeaderMap, name: &str) -> Option<u64> {
    headers.get(name)?.to_str().ok()?.parse().ok()
}
pub(crate) fn retry_seconds(headers: &HeaderMap, now: u64) -> Option<u64> {
    let retry = headers.get("retry-after").and_then(|v| v.to_str().ok()).and_then(|v| {
        v.parse::<u64>().ok().or_else(|| httpdate::parse_http_date(v).ok()
            .and_then(|date| date.duration_since(UNIX_EPOCH).ok())
            .map(|date| date.as_secs().saturating_sub(now)))
    });
    let reset = if header_number(headers, "x-ratelimit-remaining") == Some(0) {
        header_number(headers,"x-ratelimit-reset").map(|reset| reset.saturating_sub(now))
    } else { None };
    match (retry,reset) {
        (Some(a),Some(b)) => Some(a.max(b).max(1)),
        (a,b) => a.or(b).map(|seconds| seconds.max(1)),
    }
}
fn has_next(headers: &HeaderMap, url: &Url) -> Option<bool> {
    if let Some(value) = headers.get("x-next-page").and_then(|v| v.to_str().ok()) {
        return Some(!value.trim().is_empty() && value != "0");
    }
    if let Some(value) = headers.get(LINK).and_then(|v| v.to_str().ok()) {
        return Some(value.split(',').any(|entry| entry.split(';').skip(1)
            .any(|param| param.trim() == "rel=\"next\"" || param.trim() == "rel=next")));
    }
    github_url(url).then_some(false)
}
fn rate_key(url: &Url, token: Option<&str>, search: bool) -> String {
    format!("{}|{}|{}",url.origin().ascii_serialization(),auth_scope(token),if search {"search"} else {"core"})
}
pub(crate) fn github_core_budget(token:&str)->String{
    format!("https://api.github.com|{}|core",auth_scope((!token.is_empty()).then_some(token)))
}
#[derive(Default)]
struct RateBudgets{entries:HashMap<String,BudgetEntry>}
struct BudgetEntry{gate:Weak<Mutex<()>>,blocked_until:Option<Instant>}
impl RateBudgets{
    fn prune(&mut self,now:Instant){
        self.entries.retain(|_,entry|entry.gate.strong_count()>0||entry.blocked_until.is_some_and(|until|until>now));
    }
    fn check(&self,key:&str,now:Instant)->Result<(),String>{
        if let Some(until)=self.entries.get(key).and_then(|entry|entry.blocked_until).filter(|until|*until>now){
            let seconds=until.saturating_duration_since(now).as_secs().max(1);
            return Err(format!("Provider rate limit reached. Retry in at least {seconds} seconds."));
        }
        Ok(())
    }
    fn reserve(&mut self,key:&str,now:Instant)->Result<Arc<Mutex<()>>,String>{
        self.prune(now);
        self.check(key,now)?;
        if let Some(entry)=self.entries.get_mut(key){
            if let Some(gate)=entry.gate.upgrade(){return Ok(gate);}
            let gate=Arc::new(Mutex::new(()));entry.gate=Arc::downgrade(&gate);return Ok(gate);
        }
        if self.entries.len()>=MAX_BUDGETS{return Err("Provider rate-budget table is full; retry after existing requests or limits expire.".into());}
        let gate=Arc::new(Mutex::new(()));
        self.entries.insert(key.to_owned(),BudgetEntry{gate:Arc::downgrade(&gate),blocked_until:None});
        Ok(gate)
    }
    fn block(&mut self,key:&str,now:Instant,seconds:u64)->Result<(),String>{
        let entry=self.entries.get_mut(key).ok_or("Provider rate-budget lease is unavailable.")?;
        let until=now+Duration::from_secs(seconds.clamp(1,31_536_000));
        entry.blocked_until=Some(entry.blocked_until.map_or(until,|previous|previous.max(until)));
        Ok(())
    }
}
fn budgets()->&'static StdMutex<RateBudgets>{
    static BUDGETS:OnceLock<StdMutex<RateBudgets>>=OnceLock::new();
    BUDGETS.get_or_init(||StdMutex::new(RateBudgets::default()))
}
/// The same origin, credential and API resource group share one bounded lease
/// across release/history/search and native GitHub account/Gist requests.
pub(crate) async fn acquire_rate_budget(key:&str)->Result<tokio::sync::OwnedMutexGuard<()>,String>{
    let gate=budgets().lock().map_err(|_|"Provider rate-budget state is unavailable.")?.reserve(key,Instant::now())?;
    let guard=gate.lock_owned().await;
    budgets().lock().map_err(|_|"Provider rate-budget state is unavailable.")?.check(key,Instant::now())?;
    Ok(guard)
}
pub(crate) fn mark_blocked(key:&str,seconds:u64)->Result<(),String>{
    budgets().lock().map_err(|_|"Provider rate-budget state is unavailable.")?.block(key,Instant::now(),seconds)
}

fn put_cache(state: &mut State, key: String, entry: Cached) {
    state.pages.retain(|(old,_)| old != &key);
    state.pages.push_back((key,entry));
    while state.pages.len() > MAX_CACHE { state.pages.pop_front(); }
}

enum Failure { NotFound, Unauthorized, Other(String) }
impl Failure {
    fn message(self) -> String {
        match self {
            Self::NotFound => "The repository or requested page was not found or is not accessible.".into(),
            Self::Unauthorized => "The provider rejected the configured credentials. Check the token in Settings.".into(),
            Self::Other(message) => message,
        }
    }
}

// Project only confirmed public repositories before the response reaches the cache or WebView.
fn public_search_payload(payload:Value)->Result<Value,Failure>{
    let items=payload.get("items").and_then(Value::as_array).ok_or_else(||Failure::Other("GitHub returned an invalid repository search response.".into()))?;
    let mut public=Vec::new();
    let mut dropped=false;
    for row in items{
        if row.get("private").and_then(Value::as_bool)!=Some(false)||row.get("visibility").is_some_and(|v|v.as_str()!=Some("public")){
            dropped=true;continue;
        }
        let (Some(name),Some(url))=(row.get("full_name").and_then(Value::as_str),row.get("html_url").and_then(Value::as_str))else{dropped=true;continue;};
        let Ok(parsed)=validated_url(url)else{dropped=true;continue;};
        let segments:Vec<_>=name.split('/').collect();
        if parsed.origin().ascii_serialization()!="https://github.com"||parsed.query().is_some()||segments.len()!=2||
            segments.iter().any(|part|part.is_empty()||!part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)))||
            !parsed.path().strip_prefix('/').is_some_and(|path|path.eq_ignore_ascii_case(name)){
            dropped=true;continue;
        }
        let description=row.get("description").and_then(Value::as_str).map(|value|value.chars().take(500).collect::<String>());
        public.push(serde_json::json!({"private":false,"full_name":name,"html_url":parsed.as_str(),"description":description}));
    }
    Ok(serde_json::json!({"items":public,"incomplete_results":dropped||payload.get("incomplete_results").and_then(Value::as_bool)==Some(true)}))
}

async fn fetch_one(cache: &PageCache, client: &Client, url: Url, credential: Option<&Credential>, search: bool,private:bool) -> Result<Page,Failure> {
    let token=credential.map(|value|value.token.as_str());
    let key = format!("{}|{}|{}|{:?}",url.as_str(),auth_scope(token),private,credential.map(|value|value.provider));
    let budget = rate_key(&url,token,search);
    if !private {
        let state=cache.0.lock().await;
        if let Some((_,entry))=state.pages.iter().find(|(old,entry)|old==&key&&entry.time.elapsed()<TTL){
            let mut page=entry.page.clone();page.cached=true;return Ok(page);
        }
    }
    let _budget_lease=tokio::time::timeout(Duration::from_secs(30),acquire_rate_budget(&budget)).await
        .map_err(|_|Failure::Other("Provider request queue is busy; retry later.".into()))?.map_err(Failure::Other)?;
    let old={
        let state=cache.0.lock().await;
        let old=state.pages.iter().find(|(old,_)|old==&key).map(|(_,entry)|entry.clone());
        if let Some(entry)=&old{
            if !private&&entry.time.elapsed()<TTL{let mut page=entry.page.clone();page.cached=true;return Ok(page);}
        }
        old
    };
    let mut request = client.get(url.clone()).header("User-Agent","Updainium").header("Accept","application/json");
    if let Some(credential) = credential { request = private_provider::apply(request,credential).map_err(Failure::Other)?; }
    if let Some(entry) = &old {
        if let Some(etag) = &entry.etag { request = request.header(IF_NONE_MATCH,etag.clone()); }
        if let Some(modified) = &entry.last_modified { request = request.header(IF_MODIFIED_SINCE,modified.clone()); }
    }
    let mut response = request.send().await.map_err(|_| Failure::Other("Provider request failed or timed out.".into()))?;
    let status = response.status();
    let headers = response.headers().clone();
    if let Some(seconds) = retry_seconds(&headers,now_epoch()) { mark_blocked(&budget,seconds).map_err(Failure::Other)?; }
    if status.as_u16() == 304 {
        if let Some(mut entry) = old {
            entry.time = Instant::now();
            entry.page.fetched_at = now_epoch();
            entry.page.cached = true;
            if let Some(next) = has_next(&headers,&url) {
                if headers.contains_key(LINK) || headers.contains_key("x-next-page") {
                    entry.page.has_next = Some(next);
                }
            }
            let page = entry.page.clone();
            put_cache(&mut *cache.0.lock().await,key,entry);
            return Ok(page);
        }
        return Err(Failure::Other("Provider returned an unexpected not-modified response.".into()));
    }
    if private&&matches!(status.as_u16(),401|403|404){
        // Authorization may have changed across pages or repositories.
        // Remove all private pages for this credential, not just this URL.
        let suffix=format!("|{}|true|{:?}",auth_scope(token),credential.map(|value|value.provider));
        cache.0.lock().await.pages.retain(|(old,_)|!old.ends_with(&suffix));
    }
    if status.as_u16() == 404 { return Err(Failure::NotFound); }
    if status.as_u16() == 401 { return Err(Failure::Unauthorized); }
    if status.as_u16() == 429 || (status.as_u16() == 403 && retry_seconds(&headers,now_epoch()).is_some()) {
        let seconds = retry_seconds(&headers,now_epoch()).unwrap_or(60);
        mark_blocked(&budget,seconds).map_err(Failure::Other)?;
        return Err(Failure::Other(format!("Provider rate limit reached. Retry in {seconds} seconds.")));
    }
    if response.content_length().is_some_and(|size| size > MAX_BODY as u64) {
        return Err(Failure::Other("Provider response is too large; request a smaller page.".into()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Other("Provider response was interrupted.".into()))? {
        if chunk.len() > MAX_BODY.saturating_sub(body.len()) {
            return Err(Failure::Other("Provider response is too large; request a smaller page.".into()));
        }
        body.extend_from_slice(&chunk);
    }
    if !status.is_success() {
        if status.as_u16() == 403 && github_url(&url) {
            let message = serde_json::from_slice::<Value>(&body).ok()
                .and_then(|v| v.get("message").and_then(Value::as_str).map(str::to_ascii_lowercase)).unwrap_or_default();
            if message.contains("rate limit") || message.contains("abuse") {
                mark_blocked(&budget,60).map_err(Failure::Other)?;
                return Err(Failure::Other("GitHub secondary rate limit reached. Retry in at least 60 seconds.".into()));
            }
        }
        return Err(Failure::Other(format!("Provider API returned HTTP {}.",status.as_u16())));
    }
    let payload: Value = serde_json::from_slice(&body).map_err(|_| Failure::Other("Provider returned invalid JSON.".into()))?;
    let payload=if search{public_search_payload(payload)?}else{payload};
    let page = Page { payload, has_next: has_next(&headers,&url), fetched_at: now_epoch(), cached:false };
    put_cache(&mut *cache.0.lock().await,key,Cached {page:page.clone(),time:Instant::now(),etag:headers.get(ETAG).cloned(),last_modified:headers.get(LAST_MODIFIED).cloned()});
    Ok(page)
}

pub async fn fetch_page(cache: &PageCache, tokens: &ApiTokenState, urls: Vec<String>, mode: Mode, private_access: Option<PrivateAccess>) -> Result<Page,String> {
    fetch_page_inner(cache,tokens,urls,mode,private_access,false).await
}
/// Bounded continuation uses the successful endpoint, credential, cache,
/// rate scope and original deadline; never follow an arbitrary Link URL.
pub(crate) async fn fetch_release_list(cache:&PageCache,tokens:&ApiTokenState,urls:Vec<String>,mode:Mode,access:Option<PrivateAccess>)->Result<Page,String>{
    fetch_page_inner(cache,tokens,urls,mode,access,true).await
}
fn release_page_size(url:&Url)->Result<usize,String>{
    let sizes:Vec<_>=url.query_pairs().filter(|(k,_)|k=="per_page"||k=="limit").collect();
    if !url.path().ends_with("/releases")||sizes.len()!=1||url.query_pairs().any(|(k,v)|k=="page"&&v!="1"){return Err("Invalid paginated release endpoint.".into());}
    sizes[0].1.parse::<usize>().ok().filter(|v|matches!(*v,20|100)).ok_or_else(||"Invalid release page size.".into())
}
fn release_page_url(base:&Url,page:usize)->Url{
    let pairs:Vec<_>=base.query_pairs().filter(|(k,_)|k!="page").map(|(k,v)|(k.into_owned(),v.into_owned())).collect();
    let mut next=base.clone();next.set_query(None);next.query_pairs_mut().extend_pairs(pairs).append_pair("page",&page.to_string());next
}
fn release_page_more(page:&Page,size:usize)->Result<bool,String>{
    let count=page.payload.as_array().ok_or("Invalid release list.")?.len();
    if count>size{return Err("Provider exceeded the requested release page size.".into());}
    Ok(page.has_next.unwrap_or(count==size))
}
fn merge_release_pages(page:&mut Page,part:Page,size:usize,bytes:&mut usize)->Result<bool,String>{
    let more=release_page_more(&part,size)?;
    *bytes=bytes.saturating_add(serde_json::to_vec(&part.payload).map_err(|_|"Invalid release list.")?.len());
    if *bytes>8*1024*1024{return Err("Release search exceeded its bounded byte budget; results are incomplete.".into());}
    let rows=page.payload.as_array_mut().ok_or("Invalid release list.")?;
    let next=part.payload.as_array().ok_or("Invalid release list.")?;
    if rows.len().saturating_add(next.len())>500{return Err("Release search exceeded its bounded row budget.".into());}
    let mut tags=std::collections::HashSet::new();
    if rows.iter().chain(next.iter()).filter_map(|row|row["tag_name"].as_str()).any(|tag|!tags.insert(tag)){
        return Err("Duplicate release tag across provider pages; refresh for an unambiguous observation.".into());
    }
    rows.extend(next.iter().cloned());
    page.fetched_at=page.fetched_at.min(part.fetched_at);
    page.cached&=part.cached;
    page.has_next=Some(more);
    Ok(more)
}
async fn fetch_page_inner(cache:&PageCache,tokens:&ApiTokenState,urls:Vec<String>,mode:Mode,private_access:Option<PrivateAccess>,complete_list:bool)->Result<Page,String>{
    if urls.is_empty() || urls.len() > 5 { return Err("Invalid provider endpoint list.".into()); }
    let urls = urls.iter().map(|value| validated_url(value)).collect::<Result<Vec<_>,_>>()?;
    let search = matches!(mode,Mode::Search{..});
    if complete_list{if search{return Err("Invalid release-list request mode.".into());}for url in &urls{release_page_size(url)?;}}
    if search && urls.iter().any(|url| !github_url(url) || url.path() != "/search/repositories") {
        return Err("Invalid GitHub search endpoint.".into());
    }
    if !search && urls.iter().any(|url| github_url(url) && url.path().to_ascii_lowercase().starts_with("/search/")) {
        return Err("GitHub repository search requires the dedicated search command.".into());
    }
    let private_scope=private_access.as_ref().map(Scope::from_access).transpose()?;
    if let Some(scope)=&private_scope {
        if search {return Err("Private repository search is not enabled.".into());}
        for url in &urls {scope.validate_metadata(url)?;}
    }
    let private_credential=if let Some(scope)=&private_scope{Some(scope.credential(tokens).await?)}else{None};
    let token = if private_scope.is_none() && search {
        match github::api_token(tokens.clone()).await {
            Ok(token) => token,
            Err(error) => return Err(error),
        }
    } else { None };
    if let Mode::Search {allow_anonymous:false} = mode {
        if token.is_none() { return Err("Configure a GitHub API token or explicitly enable anonymous search.".into()); }
    }
    let public_credential=token.map(|token|Credential{provider:Provider::Github,token});
    let client = client(private_scope.is_some()||public_credential.is_some())?;
    // Rate-budget leases serialize requests within their scope, not across unrelated providers.
    let deadline=tokio::time::Instant::now()+Duration::from_secs(60);
    for url in urls {
        // A public release endpoint can return private repository metadata
        // when called with a broad GitHub token. Only explicitly private
        // tracking or public-only projected search may carry credentials.
        let credential = private_credential.as_ref().or_else(|| if search && github_credential_endpoint(&url) {public_credential.as_ref()} else {None});
        if let (Some(scope),Some(credential))=(&private_scope,&private_credential){
            if scope.credential(tokens).await?.token!=credential.token{return Err("Private provider credential changed; review again.".into());}
        }
        if search&&github::api_token(tokens.clone()).await?.as_deref()!=public_credential.as_ref().map(|value|value.token.as_str()){return Err("GitHub search credential changed; review again.".into());}
        let result = tokio::time::timeout_at(deadline,fetch_one(cache,&client,url.clone(),credential,search,private_scope.is_some())).await.map_err(|_|"Provider request deadline exceeded.".to_owned())?;
        if search&&github::api_token(tokens.clone()).await?.as_deref()!=public_credential.as_ref().map(|value|value.token.as_str()){return Err("GitHub search credential changed; review again.".into());}
        if let (Some(scope),Some(credential))=(&private_scope,&private_credential){
            if scope.credential(tokens).await?.token!=credential.token{return Err("Private provider credential changed; review again.".into());}
        }
        match result {
            Ok(mut page) => {
                if let Some(scope)=&private_scope{scope.prepare_release_payload(&mut page.payload);}
                if !complete_list{return Ok(page);}
                let size=release_page_size(&url)?;
                let mut more=release_page_more(&page,size)?;
                if !more{page.has_next=Some(false);return Ok(page);}
                let mut bytes=serde_json::to_vec(&page.payload).map_err(|_|"Invalid release list.")?.len();

                for number in 2..=5{
                    let next=release_page_url(&url,number);
                    if let (Some(scope),Some(credential))=(&private_scope,&private_credential){
                        scope.validate_metadata(&next)?;
                        if scope.credential(tokens).await?.token!=credential.token{return Err("Private provider credential changed; review again.".into());}
                    }
                    let mut part=tokio::time::timeout_at(deadline,fetch_one(cache,&client,next,credential,false,private_scope.is_some())).await
                        .map_err(|_|"Provider request deadline exceeded.".to_owned())?.map_err(|e|e.message())?;
                    if let (Some(scope),Some(credential))=(&private_scope,&private_credential){
                        if scope.credential(tokens).await?.token!=credential.token{return Err("Private provider credential changed; review again.".into());}
                        scope.prepare_release_payload(&mut part.payload);
                    }
                    more=merge_release_pages(&mut page,part,size,&mut bytes)?;
                    if !more{break;}
                }
                page.has_next=Some(more);
                return Ok(page);
            },
            Err(Failure::NotFound) => continue,
            Err(error) => return Err(error.message()),
        }
    }
    Err(Failure::NotFound.message())
}

#[tauri::command]
pub async fn fetch_provider_page(api_urls: Vec<String>, private_access: Option<PrivateAccess>, token_state: tauri::State<'_, ApiTokenState>,
    cache: tauri::State<'_, PageCache>,request_id:Option<String>,requests:tauri::State<'_,MetadataRequests>) -> Result<Page,String> {
    requests.run(request_id,fetch_page(&cache,&token_state,api_urls,Mode::History,private_access)).await
}

fn search_permission(root:&Value, requested_anonymous:bool)->Result<bool,String>{
    if !root.is_object() || root["version"] != 1 || !root["sources"].is_array() {
        return Err("Invalid local settings schema.".into());
    }
    match root["plugins"]["repositorySearch"]["mode"].as_str() {
        Some("disabled") => Err("GitHub repository search is disabled.".into()),
        Some("anonymous") => Ok(requested_anonymous),
        _ if requested_anonymous => Err("Enable anonymous GitHub repository search in Settings first.".into()),
        _ => Ok(false),
    }
}
#[derive(Default)]
struct SearchRegistry {
    active:HashMap<String,AbortHandle>,
    early:crate::request_registry::EarlyCancellation,
}
#[derive(Default)]
pub struct SearchRequests(StdMutex<SearchRegistry>);
struct SearchLease<'a>{requests:&'a SearchRequests,id:String}
impl Drop for SearchLease<'_>{
    fn drop(&mut self){if let Ok(mut state)=self.requests.0.lock(){state.active.remove(&self.id);}}
}
fn valid_search_id(id:&str)->bool{
    !id.is_empty()&&id.len()<=100&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')
}
impl SearchRequests{
    fn start(&self,id:String)->Result<(SearchLease<'_>,AbortRegistration),String>{
        if !valid_search_id(&id){return Err("Invalid repository search request ID.".into());}
        let mut state=self.0.lock().map_err(|_|"Repository search state unavailable.")?;
        state.early.check(&id)?;
        if state.active.len()>=4||state.active.contains_key(&id){return Err("Too many active or duplicate repository search requests.".into());}
        let (abort,registration)=AbortHandle::new_pair();
        state.active.insert(id.clone(),abort);
        Ok((SearchLease{requests:self,id},registration))
    }
    fn cancel(&self,id:String)->Result<(),String>{
        if !valid_search_id(&id){return Err("Invalid repository search request ID.".into());}
        let mut state=self.0.lock().map_err(|_|"Repository search state unavailable.")?;
        if let Some(abort)=state.active.get(&id){abort.abort();}
        state.early.remember(&id)?;
        Ok(())
    }
}
#[derive(Default)]
struct MetadataRegistry{
    active:HashMap<String,AbortHandle>,
    anonymous:usize,
    early:crate::request_registry::EarlyCancellation,
}
#[derive(Default)]
pub(crate) struct MetadataRequests(StdMutex<MetadataRegistry>);
struct MetadataLease<'a>{requests:&'a MetadataRequests,id:Option<String>}
impl Drop for MetadataLease<'_>{
    fn drop(&mut self){
        if let Ok(mut state)=self.requests.0.lock(){
            if let Some(id)=&self.id{state.active.remove(id);}
            else{state.anonymous=state.anonymous.saturating_sub(1);}
        }
    }
}
impl MetadataRequests{
    fn start(&self,id:String)->Result<(MetadataLease<'_>,AbortRegistration),String>{
        let mut state=self.0.lock().map_err(|_|"Metadata request registry unavailable.")?;
        state.early.check(&id)?;
        if state.active.len()+state.anonymous>=8||state.active.contains_key(&id){return Err("Too many active or duplicate metadata requests.".into());}
        let (abort,registration)=AbortHandle::new_pair();
        state.active.insert(id.clone(),abort);
        Ok((MetadataLease{requests:self,id:Some(id)},registration))
    }
    fn cancel(&self,id:&str)->Result<(),String>{
        let mut state=self.0.lock().map_err(|_|"Metadata request registry unavailable.")?;
        state.early.remember(id)?;
        if let Some(abort)=state.active.get(id){abort.abort();}
        Ok(())
    }
    fn start_anonymous(&self)->Result<MetadataLease<'_>,String>{
        let mut state=self.0.lock().map_err(|_|"Metadata request registry unavailable.")?;
        if state.active.len()+state.anonymous>=8{return Err("Too many active metadata requests.".into());}
        state.anonymous+=1;
        Ok(MetadataLease{requests:self,id:None})
    }
    pub(crate) async fn run<T>(&self,id:Option<String>,work:impl std::future::Future<Output=Result<T,String>>)->Result<T,String>{
        match id{
            Some(id)=>{let (_lease,registration)=self.start(id)?;
                Abortable::new(work,registration).await.unwrap_or_else(|_|Err("Metadata request cancelled.".into()))},
            None=>{let _lease=self.start_anonymous()?;work.await}
        }
    }
}
#[tauri::command]
pub(crate) fn cancel_metadata_request(request_id:String,requests:tauri::State<'_,MetadataRequests>)->Result<(),String>{requests.cancel(&request_id)}
#[tauri::command]
pub fn cancel_github_repository_search(request_id:String,requests:tauri::State<'_,SearchRequests>)->Result<(),String>{
    requests.cancel(request_id)
}
async fn stored_search_permission(directory:std::path::PathBuf,requested_anonymous:bool)->Result<bool,String>{
    tauri::async_runtime::spawn_blocking(move||{
        let text=crate::external_store::read_settings(&directory)?.ok_or("Local settings are not initialized.")?;
        let root:Value=serde_json::from_str(&text).map_err(|_|"Invalid local settings JSON.")?;
        search_permission(&root,requested_anonymous)
    }).await.map_err(|_|"Could not read repository search preferences.".to_owned())?
}
#[tauri::command]
pub async fn search_github_repositories(app:tauri::AppHandle, query: String, page: u32, allow_anonymous: bool, request_id:String,
    token_state: tauri::State<'_, ApiTokenState>, cache: tauri::State<'_, PageCache>,requests:tauri::State<'_,SearchRequests>) -> Result<Page,String> {
    let query = query.trim();
    if query.is_empty() || query.len() > 256 || query.chars().any(char::is_control) || !(1..=50).contains(&page) {
        return Err("Enter a search query of up to 256 bytes and a valid page.".into());
    }
    let mut url = Url::parse("https://api.github.com/search/repositories").map_err(|_| "Invalid search URL.")?;
    if query.split_whitespace().any(|term|{let term=term.to_ascii_lowercase();term=="is:private"||term=="visibility:private"}){return Err("Repository search is limited to public repositories.".into());}
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    let (_lease,registration)=requests.start(request_id)?;
    Abortable::new(async{
        let permission=stored_search_permission(directory.clone(),allow_anonymous).await?;
        let public_query=format!("{query} is:public");
        url.query_pairs_mut().append_pair("q",&public_query).append_pair("per_page","20").append_pair("page",&page.to_string());
        let result=fetch_page(&cache,&token_state,vec![url.to_string()],Mode::Search{allow_anonymous:permission},None).await?;
        if stored_search_permission(directory,allow_anonymous).await?!=permission{return Err("Repository search preference changed.".into());}
        Ok(result)
    },registration).await.unwrap_or_else(|_|Err("Repository search cancelled.".into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anonymous_and_named_metadata_share_the_same_admission_bound(){
        let requests=MetadataRequests::default();
        let mut anonymous=(0..7).map(|_|requests.start_anonymous().unwrap()).collect::<Vec<_>>();
        let (named,_)=requests.start("named".into()).unwrap();
        assert!(requests.start_anonymous().is_err());
        assert!(requests.start("other".into()).is_err());
        requests.cancel("named").unwrap();
        assert!(requests.start_anonymous().is_err());
        drop(named);
        let last=requests.start_anonymous().unwrap();
        assert!(requests.start("other".into()).is_err());
        drop(last);anonymous.pop();
        assert!(requests.start("other".into()).is_ok());
    }
    #[test]
    fn metadata_cancellation_isolated_and_early_cancel_is_sticky(){
        let requests=MetadataRequests::default();
        requests.cancel("early").unwrap();
        assert!(requests.start("early".into()).is_err());
        let (one,reg)=requests.start("one".into()).unwrap();
        let (_two,other)=requests.start("two".into()).unwrap();
        assert!(requests.start("one".into()).is_err());
        requests.cancel("one").unwrap();
        assert!(tauri::async_runtime::block_on(Abortable::new(async{42},reg)).is_err());
        assert_eq!(tauri::async_runtime::block_on(Abortable::new(async{42},other)).unwrap(),42);
        drop(one);assert!(requests.start("one".into()).is_err());
    }
    #[test]
    fn search_registry_bounds_cancellation_and_early_cancel(){
        let requests=SearchRequests::default();
        requests.cancel("early".into()).unwrap();
        assert!(requests.start("early".into()).is_err());
        let (lease,registration)=requests.start("active".into()).unwrap();
        assert!(requests.start("active".into()).is_err());
        requests.cancel("active".into()).unwrap();
        assert!(tauri::async_runtime::block_on(Abortable::new(async{42},registration)).is_err());
        drop(lease);
        assert!(requests.0.lock().unwrap().active.is_empty());
        assert!(requests.start("active".into()).is_err());
        let leases:Vec<_>=(0..4).map(|i|requests.start(format!("request-{i}")).unwrap()).collect();
        assert!(requests.start("overflow".into()).is_err());
        drop(leases);
        assert!(requests.start("new".into()).is_ok());
        for i in 0..=256{requests.cancel(format!("tombstone-{i}")).unwrap();}
        assert!(requests.start("early".into()).is_err());
        assert!(requests.start("fresh-after-saturation".into()).is_err());
    }
    #[test]
    fn search_projection_never_exports_private_or_unconfirmed_rows(){
        let payload=serde_json::json!({"total_count":9,"items":[
            {"private":false,"visibility":"public","full_name":"a/b","html_url":"https://github.com/a/b","description":"visible","owner":{"email":"not-exported"}},
            {"private":true,"full_name":"secret/private","html_url":"https://github.com/secret/private"},
            {"full_name":"secret/unknown","html_url":"https://github.com/secret/unknown"},
            {"private":false,"visibility":"internal","full_name":"secret/internal","html_url":"https://github.com/secret/internal"},
            {"private":false,"full_name":"a/b","html_url":"https://github.com/other/b"}
        ]});
        let projected=public_search_payload(payload).ok().unwrap();
        assert_eq!(projected["items"].as_array().unwrap().len(),1);
        assert_eq!(projected["incomplete_results"],true);
        let text=projected.to_string();assert!(!text.contains("secret")&&!text.contains("not-exported")&&!text.contains("total_count"));
        assert!(public_search_payload(serde_json::json!({})).is_err());
    }
    #[test]
    fn search_requires_the_persisted_device_preference() {
        let settings=|mode:Option<&str>| serde_json::json!({"version":1,"sources":[],"plugins":{"repositorySearch":{"mode":mode}}});
        assert_eq!(search_permission(&settings(None),false),Ok(false));
        assert!(search_permission(&settings(None),true).is_err());
        assert!(search_permission(&settings(Some("auto")),true).is_err());
        assert!(search_permission(&settings(Some("disabled")),false).is_err());
        assert!(search_permission(&settings(Some("disabled")),true).is_err());
        assert_eq!(search_permission(&settings(Some("anonymous")),true),Ok(true));
        assert_eq!(search_permission(&settings(Some("anonymous")),false),Ok(false));
        assert!(search_permission(&serde_json::json!({}),false).is_err());
    }
    #[test]
    fn credentials_and_non_https_urls_are_rejected() {
        for value in ["http://api.github.com/repositories","https://user:pass@api.github.com/a",
            "https://api.github.com/a?access_token=secret","https://api.github.com/a#secret"] {
            assert!(validated_url(value).is_err());
        }
        assert!(github_url(&validated_url("https://api.github.com/repos/a/b/releases").unwrap()));
        assert!(!github_url(&validated_url("https://api.github.com.example.org/a").unwrap()));
        assert!(!github_url(&validated_url("https://api.github.com:8443/a").unwrap()));
        assert!(github_credential_endpoint(&validated_url("https://api.github.com/repos/a/b/releases").unwrap()));
        assert!(!github_credential_endpoint(&validated_url("https://api.github.com/user/repos").unwrap()));
        assert!(!github_credential_endpoint(&validated_url("https://api.github.com/repos/a/b/contents/private").unwrap()));
    }
    #[test]
    fn shared_budget_preserves_active_limits_and_never_evicts_live_leases(){
        let mut table=RateBudgets::default();let now=Instant::now();
        let url=Url::parse("https://api.github.com/repos/a/b/releases").unwrap();
        let key=rate_key(&url,Some("token"),false);
        assert_eq!(key,github_core_budget("token"));
        assert_eq!(rate_key(&url,None,false),github_core_budget(""));
        assert_ne!(key,rate_key(&url,Some("token"),true));
        let one=table.reserve(&key,now).unwrap();
        let two=table.reserve(&key,now).unwrap();
        assert!(Arc::ptr_eq(&one,&two));
        table.block(&key,now,120).unwrap();
        table.block(&key,now+Duration::from_secs(10),5).unwrap();
        assert!(table.reserve(&key,now+Duration::from_secs(119)).is_err());
        assert!(table.reserve(&github_core_budget("other"),now).is_ok());
        drop(one);drop(two);
        assert!(table.reserve(&key,now+Duration::from_secs(119)).is_err());
        assert!(table.reserve(&key,now+Duration::from_secs(120)).is_ok());
        let leases=(0..MAX_BUDGETS).map(|i|table.reserve(&format!("scope-{i}"),now+Duration::from_secs(120)).unwrap()).collect::<Vec<_>>();
        assert!(table.reserve("extra",now+Duration::from_secs(120)).is_err());
        drop(leases);assert!(table.reserve("extra",now+Duration::from_secs(120)).is_ok());
    }
    #[tokio::test]
    async fn waiting_request_rechecks_a_limit_recorded_by_the_other_api(){
        let key=github_core_budget("shared-budget-test");
        let guard=acquire_rate_budget(&key).await.unwrap();
        let waiting=acquire_rate_budget(&key);
        tokio::pin!(waiting);
        assert!(tokio::time::timeout(Duration::from_millis(1),&mut waiting).await.is_err());
        mark_blocked(&key,60).unwrap();
        drop(guard);
        assert!(waiting.await.is_err());
    }
    // Disposable HTTP fixtures only: production URL validation stays HTTPS-only.
    // The test owns both listeners and synchronizes on actual accepted requests.
    fn local_response(
        responses:Vec<(&'static str,&'static str)>,
        hold_first:bool,
    )->(Url,tokio::sync::mpsc::UnboundedReceiver<String>,std::sync::mpsc::Sender<()>,std::thread::JoinHandle<usize>){
        use std::{io::{Read,Write},net::TcpListener};
        let listener=TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url=Url::parse(&format!("http://{}/releases",listener.local_addr().unwrap())).unwrap();
        let (seen_tx,seen_rx)=tokio::sync::mpsc::unbounded_channel();
        let (release_tx,release_rx)=std::sync::mpsc::channel();
        let worker=std::thread::spawn(move||{
            let deadline=Instant::now()+Duration::from_secs(8);
            let mut count=0;
            for (status,body) in responses{
                let mut stream=loop{
                    match listener.accept(){
                        Ok((stream,_))=>break stream,
                        Err(err) if err.kind()==std::io::ErrorKind::WouldBlock&&Instant::now()<deadline=>std::thread::sleep(Duration::from_millis(5)),
                        Err(err)=>panic!("fixture accept: {err}"),
                    }
                };
                // Accepted sockets can inherit the listener's nonblocking mode
                // on Windows. The fixture uses blocking I/O with bounded timeouts.
                stream.set_nonblocking(false).unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(4))).unwrap();
                stream.set_write_timeout(Some(Duration::from_secs(4))).unwrap();
                let mut header=Vec::new();
                while !header.ends_with(b"\r\n\r\n"){
                    assert!(header.len()<16384);
                    let mut byte=[0];
                    stream.read_exact(&mut byte).unwrap();header.push(byte[0]);
                }
                seen_tx.send(String::from_utf8(header).unwrap()).unwrap();
                if hold_first&&count==0{release_rx.recv_timeout(Duration::from_secs(5)).unwrap();}
                write!(stream,"HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
                count+=1;
            }
            count
        });
        (url,seen_rx,release_tx,worker)
    }
    fn local_client()->Client{
        Client::builder().no_proxy().timeout(Duration::from_secs(6)).build().unwrap()
    }
    async fn seen_request(rx:&mut tokio::sync::mpsc::UnboundedReceiver<String>)->String{
        tokio::time::timeout(Duration::from_secs(3),rx.recv()).await.unwrap().unwrap()
    }
    #[tokio::test]
    async fn independent_origins_and_same_key_cache_are_not_globally_serialized(){
        let (a,mut a_seen,a_release,a_worker)=local_response(vec![("200 OK","[1]")],true);
        let (b,mut b_seen,_b_release,b_worker)=local_response(vec![("200 OK","[2]")],false);
        let cache=PageCache::default();let client=local_client();
        let first=fetch_one(&cache,&client,a.clone(),None,false,false);
        tokio::pin!(first);
        // Poll the request concurrently with the accept signal, without relying
        // on wall-clock timings to establish which request arrived first.
        tokio::select!{
            _=seen_request(&mut a_seen)=>{},
            _=&mut first=>panic!("held response finished before release"),
        }
        let same=fetch_one(&cache,&client,a.clone(),None,false,false);
        tokio::pin!(same);
        assert!(tokio::time::timeout(Duration::from_millis(20),&mut same).await.is_err());
        let other=fetch_one(&cache,&client,b,None,false,false);
        let other=tokio::time::timeout(Duration::from_secs(3),other).await.unwrap().map_err(Failure::message).unwrap();
        assert_eq!(other.payload,serde_json::json!([2]));
        seen_request(&mut b_seen).await;
        a_release.send(()).unwrap();
        let page=first.await.map_err(Failure::message).unwrap();
        assert_eq!(page.payload,serde_json::json!([1]));assert!(!page.cached);
        let page=same.await.map_err(Failure::message).unwrap();
        assert!(page.cached);assert_eq!(page.payload,serde_json::json!([1]));
        assert_eq!(a_worker.join().unwrap(),1);assert_eq!(b_worker.join().unwrap(),1);
    }
    #[tokio::test]
    async fn private_same_key_reauthorizes_and_denial_purges_cached_payload(){
        let (url,mut seen,_release,worker)=local_response(vec![("200 OK","[1]"),("401 Unauthorized","{}")],false);
        let cache=PageCache::default();let client=local_client();
        let credential=Credential{provider:Provider::Github,token:"fixture-only-token".into()};
        let first=fetch_one(&cache,&client,url.clone(),Some(&credential),false,true).await.map_err(Failure::message).unwrap();
        assert!(!first.cached);assert_eq!(first.payload,serde_json::json!([1]));
        let first_header=seen_request(&mut seen).await.to_ascii_lowercase();
        assert!(first_header.contains("authorization: bearer fixture-only-token"));
        let second=fetch_one(&cache,&client,url,Some(&credential),false,true).await;
        assert!(matches!(second,Err(Failure::Unauthorized)));
        let second_header=seen_request(&mut seen).await.to_ascii_lowercase();
        assert!(second_header.contains("authorization: bearer fixture-only-token"));
        assert!(cache.0.lock().await.pages.is_empty());
        assert_eq!(worker.join().unwrap(),2);
    }
    #[tokio::test]
    async fn cancelled_rate_waiter_never_dispatches_and_releases_admission(){
        let (url,mut seen,_release,worker)=local_response(vec![("200 OK","[]")],false);
        let cache=PageCache::default();let client=local_client();
        let registry=MetadataRequests::default();
        let key=rate_key(&url,None,false);
        let gate=acquire_rate_budget(&key).await.unwrap();
        {
            let pending=registry.run(Some("cancel-fixture".into()),async{
                fetch_one(&cache,&client,url.clone(),None,false,false).await.map_err(Failure::message)
            });
            tokio::pin!(pending);
            assert!(tokio::time::timeout(Duration::from_millis(20),&mut pending).await.is_err());
            registry.cancel("cancel-fixture").unwrap();
            assert!(pending.await.is_err());
            assert!(seen.try_recv().is_err());
        }
        drop(gate);
        let page=registry.run(None,async{fetch_one(&cache,&client,url,None,false,false).await.map_err(Failure::message)}).await.unwrap();
        assert_eq!(page.payload,serde_json::json!([]));
        seen_request(&mut seen).await;assert_eq!(worker.join().unwrap(),1);
    }
    #[test]
    fn rate_limits_and_page_headers_are_interpreted() {
        let mut headers = HeaderMap::new();
        headers.insert("retry-after","15".parse().unwrap());
        headers.insert("x-ratelimit-remaining","0".parse().unwrap());
        headers.insert("x-ratelimit-reset","1030".parse().unwrap());
        assert_eq!(retry_seconds(&headers,1000),Some(30));
        headers.insert("retry-after",httpdate::fmt_http_date(UNIX_EPOCH + Duration::from_secs(1060)).parse().unwrap());
        assert_eq!(retry_seconds(&headers,1000),Some(60));
        let url = Url::parse("https://api.github.com/search/repositories").unwrap();
        assert_eq!(has_next(&headers,&url),Some(false));
        headers.insert(LINK,"<https://api.github.com/x?page=2>; rel=\"next\"".parse().unwrap());
        assert_eq!(has_next(&headers,&url),Some(true));
        headers.insert("x-next-page","".parse().unwrap());
        assert_eq!(has_next(&headers,&url),Some(false));
        assert_ne!(rate_key(&url,Some("secret"),true),rate_key(&url,Some("secret"),false));
        assert!(!rate_key(&url,Some("secret"),true).contains("secret"));
    }
}

#[cfg(test)]mod release_pagination_tests{
    use super::*;
    #[test]fn pagination_keeps_the_exact_endpoint_and_bounded_size(){
        let base=Url::parse("https://git.example/api/v4/projects/a%2Fb/releases?per_page=100&page=1").unwrap();
        assert_eq!(release_page_size(&base).unwrap(),100);
        let next=release_page_url(&base,2);
        assert_eq!(next.path(),base.path());
        assert_eq!(next.origin(),base.origin());
        assert_eq!(next.query(),Some("per_page=100&page=2"));
        assert!(release_page_size(&next).is_err());
        assert!(release_page_size(&Url::parse("https://git.example/releases?limit=999").unwrap()).is_err());
    }
    #[test]fn merged_pages_preserve_exact_tags_and_oldest_observation(){
        let mut first=Page{payload:serde_json::json!([{"tag_name":"v3","assets":[]}]),has_next:Some(true),fetched_at:200,cached:true};
        let second=Page{payload:serde_json::json!([{"tag_name":"v2","assets":[{"name":"app.zip"}]}]),has_next:Some(false),fetched_at:100,cached:false};
        let mut bytes=100;
        assert!(!merge_release_pages(&mut first,second,20,&mut bytes).unwrap());
        assert_eq!(first.payload.as_array().unwrap().len(),2);
        assert_eq!(first.payload[1]["assets"][0]["name"],"app.zip");
        assert_eq!(first.fetched_at,100);assert!(!first.cached);assert_eq!(first.has_next,Some(false));
        let duplicate=Page{payload:serde_json::json!([{"tag_name":"v2"}]),has_next:Some(false),fetched_at:300,cached:false};
        assert!(merge_release_pages(&mut first,duplicate,20,&mut bytes).is_err());
        assert_eq!(first.payload.as_array().unwrap().len(),2);
    }
    #[test]fn unknown_pagination_is_not_complete_on_a_saturated_page(){
        let mut page=Page{payload:serde_json::json!(vec![0;20]),has_next:None,fetched_at:0,cached:false};
        assert!(release_page_more(&page,20).unwrap());
        page.has_next=Some(false);assert!(!release_page_more(&page,20).unwrap());
        page.payload=serde_json::json!(vec![0;21]);assert!(release_page_more(&page,20).is_err());
        page.payload=serde_json::json!([]);page.has_next=Some(true);assert!(release_page_more(&page,20).unwrap());
    }
}
