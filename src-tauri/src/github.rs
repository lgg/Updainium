use crate::backup::{validate_backup_size, outbound_backup, MAX_BACKUP_BYTES};
use futures_util::future::{AbortHandle, Abortable};
use reqwest::{Client, Method};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    future::Future,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tauri::{Manager,State};
use std::path::Path;
use tokio::time::sleep;

const FILE_NAME: &str = "updainium-settings.json";

#[derive(Clone)]
pub struct GithubState(
    Arc<Mutex<Session>>,
    Arc<dyn CredentialStore>,
    RequestRegistry,
);

#[derive(Clone, Default)]
struct RequestRegistry(Arc<Mutex<RequestRegistryInner>>);

#[derive(Default)]
struct RequestRegistryInner {
    next_id: u64,
    handles: HashMap<u64, AbortHandle>,
}

impl RequestRegistry {
    fn register(&self, abort: AbortHandle) -> Result<u64, String> {
        let mut inner = self
            .0
            .lock()
            .map_err(|_| "GitHub request state is unavailable.")?;
        inner.next_id = inner.next_id.wrapping_add(1);
        let id = inner.next_id;
        inner.handles.insert(id, abort);
        Ok(id)
    }

    fn remove(&self, id: u64) {
        if let Ok(mut inner) = self.0.lock() {
            inner.handles.remove(&id);
        }
    }

    fn cancel_all(&self) -> Result<(), String> {
        let aborts: Vec<AbortHandle> = {
            let inner = self
                .0
                .lock()
                .map_err(|_| "GitHub request state is unavailable.")?;
            inner.handles.values().cloned().collect()
        };
        for abort in aborts {
            abort.abort();
        }
        Ok(())
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.0.lock().unwrap().handles.len()
    }
}

struct RequestGuard {
    registry: RequestRegistry,
    id: u64,
}

impl Drop for RequestGuard {
    fn drop(&mut self) {
        self.registry.remove(self.id);
    }
}

async fn github_operation<T>(
    state: &GithubState,
    future: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let (abort, registration) = AbortHandle::new_pair();
    let _guard = RequestGuard {
        id: state.2.register(abort)?,
        registry: state.2.clone(),
    };
    Abortable::new(future, registration)
        .await
        .unwrap_or_else(|_| Err("GitHub request cancelled.".into()))
}

#[tauri::command]
pub async fn github_cancel_request(state: State<'_, GithubState>) -> Result<(), String> {
    cancel_request(&state)?;
    wait_gist_idle().await
}
async fn wait_gist_idle()->Result<(),String>{
    let deadline=std::time::Instant::now()+Duration::from_secs(100);
    while crate::gist_git::WriteLease::busy(){
        if std::time::Instant::now()>=deadline{return Err("A cancelled Gist write has not settled; refresh before retrying.".into());}
        sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}

fn cancel_request(state: &GithubState) -> Result<(), String> {
    state.2.cancel_all()?;
    if let Ok(mut session) = state.0.try_lock() {
        session.generation = session.generation.wrapping_add(1);
    }
    Ok(())
}

impl Default for GithubState {
    fn default() -> Self {
        Self(
            Arc::default(),
            Arc::new(SystemCredentials),
            RequestRegistry::default(),
        )
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct SavedAccount {
    token: String,
    login: String,
}

trait CredentialStore: Send + Sync {
    fn load(&self) -> Result<Option<SavedAccount>, String>;
    fn save(&self, account: &SavedAccount) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

struct SystemCredentials;

impl CredentialStore for SystemCredentials {
    fn load(&self) -> Result<Option<SavedAccount>, String> {
        if crate::credential_revocation::blocked("github-gist")?{return Ok(None);}
        match credential_entry()?.get_password() {
            Ok(saved) => serde_json::from_str(&saved).map(Some)
                .map_err(|_| "Saved GitHub credentials are invalid. Disconnect and sign in again.".into()),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Could not read GitHub credentials. Unlock your system credential store and try again.".into()),
        }
    }
    fn save(&self, account: &SavedAccount) -> Result<(), String> {
        let saved = serde_json::to_string(account)
            .map_err(|_| "Could not prepare GitHub credentials for storage.")?;
        credential_entry()?.set_password(&saved)
            .map_err(|_| "Could not save GitHub credentials. Unlock your system credential store and try again.".to_owned())?;
        crate::credential_revocation::authorize("github-gist")
    }
    fn delete(&self) -> Result<(), String> {
        // Keep the marker even after successful deletion; only an explicit
        // verified sign-in may make a newly saved credential eligible.
        crate::credential_revocation::revoke("github-gist")?;
        match credential_entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("The in-memory session was cleared, but saved credentials could not be removed. Unlock the credential store and disconnect again.".into()),
        }
    }
}

fn credential_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("com.livrasand.updainium.github", "github-account")
        .map_err(|_| "Could not access the system credential store.")
        .map_err(str::to_owned)
}

#[derive(Default)]
struct Session {
    token: Option<String>,
    login: Option<String>,
    generation: u64,
    restore_blocked: bool,
}

#[derive(Deserialize, Serialize)]
pub struct Account {
    login: String,
}

#[derive(Deserialize, Serialize)]
pub struct GistSummary {
    id: String,
    description: Option<String>,
    updated_at: String,
    public: bool,
}

#[derive(Serialize)]
pub struct WrittenGist {
    #[serde(flatten)]
    gist:GistSummary,
    revision:Option<String>,
}

#[derive(Deserialize, Serialize)]
pub struct GistRevision {
    version: String,
    committed_at: String,
}

#[derive(Serialize)]
pub struct BackupInfo {
    gist: GistSummary,
    revision: String,
}

fn revision_id(revision: &str) -> Result<(), String> {
    if revision.len() != 40 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid gist revision.".into());
    }
    Ok(())
}

fn verify_revision(value: &Value, expected: &str) -> Result<(), String> {
    revision_id(expected)?;
    if value["history"][0]["version"].as_str() != Some(expected) {
        return Err("This backup changed on GitHub since you reviewed it. Refresh and review the latest update before uploading.".into());
    }
    Ok(())
}

fn verify_no_interleaving(value: &Value, expected: &str) -> Result<(), String> {
    let history = match value["history"].as_array() {
        Some(history) if !history.is_empty() => history,
        _ => return Err("GitHub did not return verifiable backup history; refresh the remote state.".into()),
    };
    if history
        .iter()
        .take(2)
        .filter_map(|entry| entry["version"].as_str())
        .any(|version| version == expected)
    {
        return Ok(());
    }
    Err("This backup changed on GitHub while your update was uploading. The upload may have overwritten a newer revision; refresh and review the latest update.".into())
}

#[tauri::command]
pub async fn github_backup_info(
    state: State<'_, GithubState>,
    id: String,
) -> Result<BackupInfo, String> {
    github_operation(&state, async {
        gist_id(&id)?;
        let value = api(&token(&state)?, Method::GET, &format!("/gists/{id}"), None).await?;
        if !value["files"][FILE_NAME].is_object() {
            return Err("This gist is not an Updainium backup.".into());
        }
        let revision = value["history"][0]["version"]
            .as_str()
            .ok_or("GitHub did not return the current backup revision.")?
            .to_owned();
        revision_id(&revision)?;
        Ok(BackupInfo {
            gist: summary(value)?,
            revision,
        })
    })
    .await
}

#[tauri::command]
pub async fn github_backup_history(
    state: State<'_, GithubState>,
    id: String,
) -> Result<Vec<GistRevision>, String> {
    github_operation(&state, async {
        gist_id(&id)?;
        let token = token(&state)?;
        let mut history = Vec::new();
        for page in 1..=100 {
            let value = api(&token, Method::GET, &format!("/gists/{id}/commits?per_page=100&page={page}"), None).await?;
            let revisions: Vec<GistRevision> = serde_json::from_value(value).map_err(|_| "GitHub returned invalid revision history.")?;
            let complete = revisions.len() < 100;
            history.extend(revisions);
            if complete { return Ok(history); }
        }
        Err("This gist has too many revisions to list. Open the gist to browse its complete history.".into())
    }).await
}

fn client() -> Result<Client, String> {
    Client::builder()
        .user_agent("Updainium")
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|_| "Could not initialize GitHub connection.".into())
}

struct ApiResponse {
    value: Value,
}

async fn response_json(response: reqwest::Response) -> Result<ApiResponse, String> {
    let status = response.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 => "GitHub credentials expired or are invalid. Sign in again.".into(),
            403 => "GitHub denied this request. Check gist permissions or try again after the rate limit resets.".into(),
            404 => "GitHub could not find this gist or you do not have access.".into(),
            412 => "This backup changed on GitHub since you reviewed it. Refresh and review the latest update before uploading.".into(),
            429 => "GitHub rate limit reached. Retry later.".into(),
            _ => format!("GitHub request failed (HTTP {status})."),
        });
    }
    let mut response = response;
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| "Could not read GitHub response.")?
    {
        if bytes.len() + chunk.len() > MAX_BACKUP_BYTES * 2 {
            return Err("GitHub response is too large.".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let value = serde_json::from_slice(&bytes)
        .map_err(|_| "GitHub returned an unreadable response.".to_owned())?;
    Ok(ApiResponse { value })
}

async fn api(
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<Value, String> {
    api_request(token, method, path, body)
        .await
        .map(|response| response.value)
}

async fn api_request(
    token: &str,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> Result<ApiResponse, String> {
    let scope=crate::provider_http::github_core_budget(token);
    let _budget_lease=crate::provider_http::acquire_rate_budget(&scope).await?;
    let mut request = client()?
        .request(method, format!("https://api.github.com{path}"))
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28");
    if !token.is_empty() {
        request = request.bearer_auth(token);
    }
    if let Some(ref body) = body {
        request = request.json(body);
    }
    let response=request.send().await.map_err(|_|"Could not connect to GitHub. Check your connection.")?;
    let status=response.status().as_u16();
    let now=SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let retry=crate::provider_http::retry_seconds(response.headers(),now);
    // Respect exhausted successful responses too. Do not retry a write, and do
    // not keep a user operation sleeping through a potentially long rate limit.
    let delay=retry.or_else(||(status==429).then_some(60));
    if let Some(seconds)=delay{
        crate::provider_http::mark_blocked(&scope,seconds)?;
        if status==429||status==403{return Err(format!("GitHub rate limit reached. Retry in at least {seconds} seconds."));}
    }
    if status==403&&delay.is_none(){
        // GitHub secondary-limit responses can omit both retry headers.
        // Inspect only a bounded error payload, never expose its contents.
        let mut response=response;
        let mut bytes=Vec::new();
        while let Some(chunk)=response.chunk().await.map_err(|_|"Could not read GitHub response.")?{
            if chunk.len()>65536usize.saturating_sub(bytes.len()){break;}
            bytes.extend_from_slice(&chunk);
        }
        let message=serde_json::from_slice::<Value>(&bytes).ok().and_then(|v|v.get("message").and_then(Value::as_str).map(str::to_ascii_lowercase)).unwrap_or_default();
        if message.contains("rate limit")||message.contains("abuse"){
            crate::provider_http::mark_blocked(&scope,60)?;
            return Err("GitHub secondary rate limit reached. Retry in at least 60 seconds.".into());
        }
        return Err("GitHub denied this request. Check gist permissions or try again after the rate limit resets.".into());
    }
    response_json(response).await
}

async fn account(token: &str) -> Result<Account, String> {
    serde_json::from_value(api(token, Method::GET, "/user", None).await?)
        .map_err(|_| "GitHub returned invalid account information.".into())
}

fn token(state: &GithubState) -> Result<String, String> {
    state
        .0
        .lock()
        .map_err(|_| "GitHub session is unavailable.")?
        .token
        .clone()
        .ok_or_else(|| "Sign in to GitHub first.".into())
}

fn login(state: &GithubState) -> Result<String, String> {
    state
        .0
        .lock()
        .map_err(|_| "GitHub session is unavailable.")?
        .login
        .clone()
        .ok_or_else(|| "Sign in to GitHub first.".into())
}

fn gist_id(id: &str) -> Result<(), String> {
    if id.is_empty() || id.len() > 64 || !id.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err("Invalid gist ID.".into());
    }
    Ok(())
}

async fn store_account(
    state: &GithubState,
    token: String,
    account: &Account,
    generation: u64,
    admission: Option<crate::shutdown_gate::MutationLease>,
) -> Result<(), String> {
    let state = state.clone();
    let login = account.login.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=admission;
        let mut session = state
            .0
            .lock()
            .map_err(|_| "GitHub session is unavailable.")?;
        if session.generation != generation {
            return Err("GitHub sign-in was cancelled.".into());
        }
        state.1.save(&SavedAccount {
            token: token.clone(),
            login: login.clone(),
        })?;
        session.token = Some(token);
        session.login = Some(login);
        session.restore_blocked=false;
        Ok(())
    })
    .await
    .map_err(|_| "Could not save GitHub credentials.".to_owned())?
}

#[tauri::command]
pub async fn github_status(state: State<'_, GithubState>) -> Result<Option<Account>, String> {
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || restore_saved_session(&state))
        .await
        .map_err(|_| "Could not load GitHub credentials.".to_owned())?
}

fn restore_saved_session(state: &GithubState) -> Result<Option<Account>, String> {
    let mut session = state
        .0
        .lock()
        .map_err(|_| "GitHub session is unavailable.")?;
    if session.restore_blocked{return Ok(None);}
    if session.token.is_none() {
        if let Some(saved) = state.1.load()? {
            session.token = Some(saved.token);
            session.login = Some(saved.login);
        }
    }
    Ok(session.login.clone().map(|login| Account { login }))
}

#[tauri::command]
pub async fn github_disconnect(app:tauri::AppHandle,state: State<'_, GithubState>) -> Result<(), String> {
    let admission=crate::admit_gui_mutation(&app)?;
    cancel_request(&state)?;
    wait_gist_idle().await?;
    let state = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {let _admission=admission;disconnect_session(&state)})
        .await
        .map_err(|_| "Could not remove GitHub credentials.".to_owned())?
}

fn disconnect_session(state: &GithubState) -> Result<(), String> {
    let mut session = state
        .0
        .lock()
        .map_err(|_| "GitHub session is unavailable.")?;
    let generation = session.generation.wrapping_add(1);
    *session = Session {
        generation,
        restore_blocked:true,
        ..Default::default()
    };
    state.1.delete()
}

#[tauri::command]
pub async fn github_connect_token(
    app:tauri::AppHandle,
    state: State<'_, GithubState>,
    access_token: String,
) -> Result<Account, String> {
    let admission=crate::admit_gui_mutation(&app)?;
    github_operation(&state, async {
        let access_token = access_token.trim().to_owned();
        if access_token.is_empty() || access_token.len() > 512 {
            return Err("Enter a valid GitHub token.".into());
        }
        let generation = {
            let mut session = state
                .0
                .lock()
                .map_err(|_| "GitHub session is unavailable.")?;
            session.generation = session.generation.wrapping_add(1);
            session.generation
        };
        let account = account(&access_token).await?;
        store_account(&state, access_token, &account, generation,Some(admission)).await?;
        Ok(account)
    })
    .await
}

#[derive(Default)]
struct ApiTokenCache { cached:Option<Option<String>>, generation:u64 }
#[derive(Clone)]
pub struct ApiTokenState(Arc<Mutex<ApiTokenCache>>, Arc<dyn TokenStore>);

impl ApiTokenState {
    fn begin_change(&self)->Result<u64,String>{
        let mut state=self.0.lock().map_err(|_|"GitHub token state is unavailable.")?;
        state.generation=state.generation.wrapping_add(1);
        Ok(state.generation)
    }
    pub(crate) fn generation(&self)->Result<u64,String>{
        self.0.lock().map(|state|state.generation).map_err(|_|"GitHub token state is unavailable.".into())
    }
    pub(crate) fn require_generation(&self,generation:u64)->Result<(),String>{
        self.with_generation(generation,||Ok(()))
    }
    // A generation comparison alone is insufficient if revocation can begin
    // between the comparison and an irreversible settings/notification commit.
    pub(crate) fn with_generation<T>(&self,generation:u64,commit:impl FnOnce()->Result<T,String>)->Result<T,String>{
        let state=self.0.lock().map_err(|_|"GitHub token state is unavailable.")?;
        if state.generation!=generation{return Err("GitHub token change was superseded.".into());}
        let result=commit();
        drop(state);
        result
    }
}

impl Default for ApiTokenState {
    fn default() -> Self {
        Self(Arc::default(), Arc::new(SystemTokenStore))
    }
}

trait TokenStore: Send + Sync {
    fn read(&self) -> Result<Option<String>, String>;
    fn write(&self, token: &str) -> Result<(), String>;
    fn delete(&self) -> Result<(), String>;
}

struct SystemTokenStore;

impl TokenStore for SystemTokenStore {
    fn read(&self) -> Result<Option<String>, String> {
        if crate::credential_revocation::blocked("github-api")?{return Ok(None);}
        match api_token_entry()?.get_password() {
            Ok(saved) if saved.is_empty() => Ok(None),
            Ok(saved) => Ok(Some(saved)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Could not read your GitHub token. Unlock your system credential store and try again.".into()),
        }
    }
    fn write(&self, token: &str) -> Result<(), String> {
        api_token_entry()?.set_password(token)
            .map_err(|_| "Could not save your GitHub token. Unlock your system credential store and try again.".to_owned())?;
        crate::credential_revocation::authorize("github-api")
    }
    fn delete(&self) -> Result<(), String> {
        crate::credential_revocation::revoke("github-api")?;
        match api_token_entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Your GitHub token was removed from memory, but could not be deleted from the credential store. Unlock it and try again.".into()),
        }
    }
}

fn api_token_entry() -> Result<keyring::Entry, String> {
    keyring::Entry::new("com.livrasand.updainium.github", "github-api-token")
        .map_err(|_| "Could not access the system credential store.")
        .map_err(str::to_owned)
}

pub async fn api_token(state: ApiTokenState) -> Result<Option<String>, String> {
    let cached = {
        let cache = state
            .0
            .lock()
            .map_err(|_| "GitHub token state is unavailable.".to_owned())?;
        cache.cached.clone()
    };
    if let Some(token) = cached {
        return Ok(token);
    }
    tauri::async_runtime::spawn_blocking(move || load_api_token(&state))
        .await
        .map_err(|_| "Could not load your GitHub token.".to_owned())?
}

fn load_api_token(state: &ApiTokenState) -> Result<Option<String>, String> {
    let mut cache = state
        .0
        .lock()
        .map_err(|_| "GitHub token state is unavailable.")?;
    if let Some(token) = cache.cached.clone() {
        return Ok(token);
    }
    let token = state.1.read()?;
    cache.cached = Some(token.clone());
    Ok(token)
}

fn store_api_token(state: &ApiTokenState, generation:u64, token: String) -> Result<(), String> {
    let mut cache=state.0.lock().map_err(|_|"GitHub token state is unavailable.")?;
    if cache.generation!=generation{return Err("GitHub token change was superseded.".into());}
    state.1.write(&token)?;
    cache.cached=Some(Some(token));
    Ok(())
}

fn remove_api_token(state: &ApiTokenState,generation:u64) -> Result<(), String> {
    let mut cache=state.0.lock().map_err(|_|"GitHub token state is unavailable.")?;
    if cache.generation!=generation{return Err("GitHub token change was superseded.".into());}
    // Never restore a token from a failing vault in this process after revocation.
    cache.cached=Some(None);
    state.1.delete()
}

async fn verify_api_token(token: &str) -> Result<(), String> {
    let response = client()?
        .get("https://api.github.com/user")
        .bearer_auth(token)
        .header("Accept", "application/vnd.github+json")
        .header("X-GitHub-Api-Version", "2022-11-28")
        .send()
        .await
        .map_err(|_| {
            "Could not verify the token with GitHub. Check your connection and try again."
        })?;
    match response.status().as_u16() {
        200 => Ok(()),
        401 => Err("GitHub rejected this token. Create a new personal access token and try again.".into()),
        403 => Err("GitHub denied this token. Check its permissions or try again after the rate limit resets.".into()),
        status => Err(format!("GitHub could not verify this token (HTTP {status}).")),
    }
}

#[tauri::command]
pub async fn github_api_token_status(state: State<'_, ApiTokenState>) -> Result<bool, String> {
    api_token(state.inner().clone())
        .await
        .map(|token| token.is_some())
}

#[tauri::command]
pub async fn github_api_token_save(
    app:tauri::AppHandle,
    state: State<'_, ApiTokenState>,
    access_token: String,
) -> Result<(), String> {
    let token = access_token.trim().to_owned();
    if token.is_empty() || token.len() > 512 || !token.bytes().all(|b|(33..=126).contains(&b)) {
        return Err("Enter a valid GitHub token.".into());
    }
    let generation=state.begin_change()?;
    verify_api_token(&token).await?;
    let tokens=state.inner().clone();
    let reviewed=token.clone();
    crate::shared_catalog::change_global_credential(&app,state.inner(),generation,Some(&reviewed),move||store_api_token(&tokens,generation,token)).await
}

#[tauri::command]
pub async fn github_api_token_clear(app:tauri::AppHandle,state: State<'_, ApiTokenState>) -> Result<(), String> {
    let generation=state.begin_change()?;
    let tokens=state.inner().clone();
    crate::shared_catalog::change_global_credential(&app,state.inner(),generation,None,move||remove_api_token(&tokens,generation)).await
}

#[tauri::command]
pub async fn github_api_token_validate(state: State<'_, ApiTokenState>) -> Result<bool, String> {
    match api_token(state.inner().clone()).await? {
        Some(token) => Ok(verify_api_token(&token).await.is_ok()),
        None => Ok(false),
    }
}

fn summary(value: Value) -> Result<GistSummary, String> {
    serde_json::from_value(value).map_err(|_| "GitHub returned invalid gist information.".into())
}

fn gist_write_payload(content: &str, visibility: Option<bool>) -> Value {
    let mut body = json!({ "description": "Updainium settings backup",
        "files": { FILE_NAME: { "content": content } } });
    if let Some(public) = visibility {
        body["public"] = json!(public);
    }
    body
}

#[tauri::command]
pub async fn github_list_backups(
    state: State<'_, GithubState>,
) -> Result<Vec<GistSummary>, String> {
    github_operation(&state, async {
        let token = token(&state)?;
        let mut backups = Vec::new();
        for page in 1..=100 {
            let value = api(
                &token,
                Method::GET,
                &format!("/gists?per_page=100&page={page}"),
                None,
            )
            .await?;
            let gists = value
                .as_array()
                .ok_or("GitHub returned an invalid gist list.")?;
            for gist in gists {
                if gist["files"][FILE_NAME].is_object() {
                    backups.push(summary(gist.clone())?);
                }
            }
            if gists.len() < 100 {
                return Ok(backups);
            }
        }
        Err("Too many gists to list. Use a gist ID to restore your backup.".into())
    })
    .await
}

#[tauri::command]
pub async fn github_read_backup(
    state: State<'_, GithubState>,
    id: String,
    revision: Option<String>,
    authenticated: Option<bool>,
) -> Result<String, String> {
    github_operation(&state, async {
        gist_id(&id)?;
        let path = if let Some(revision) = revision {
            revision_id(&revision)?;
            format!("/gists/{id}/{revision}")
        } else {
            format!("/gists/{id}")
        };
        let credential = if authenticated == Some(true) { token(&state)? } else { String::new() };
        let value = api(&credential, Method::GET, &path, None).await?;
        read_backup_value(&value,&id).await
    })
    .await
}

fn raw_backup_url(value:&Value,id:&str)->Result<reqwest::Url,String>{
    let raw=value["files"][FILE_NAME]["raw_url"].as_str().ok_or("GitHub did not provide the full backup URL.")?;
    let url=reqwest::Url::parse(raw).map_err(|_|"Invalid GitHub backup URL.")?;
    let parts:Vec<_>=url.path().split('/').collect();
    let owner=value["owner"]["login"].as_str();
    if url.origin().ascii_serialization()!="https://gist.githubusercontent.com"||!url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some()||
        !matches!(parts.as_slice(),["",login,gist,"raw",revision,file] if
            !login.is_empty()&&login.len()<=39&&login.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')&&
            owner.is_none_or(|v|v.eq_ignore_ascii_case(login))&&gist.eq_ignore_ascii_case(id)&&revision_id(revision).is_ok()&&*file==FILE_NAME){
        return Err("GitHub returned an unexpected or mutable backup URL.".into());
    }
    Ok(url)
}
async fn read_backup_value(value: &Value,id:&str) -> Result<String,String> {
    gist_id(id)?;
    if !value["id"].as_str().is_some_and(|v|v.eq_ignore_ascii_case(id)){return Err("GitHub returned a different Gist.".into());}
    let file = &value["files"][FILE_NAME];
    if file["truncated"].as_bool() == Some(true) {
        let url=raw_backup_url(value,id)?;
        let mut response = client()?
            .get(url)
            .send()
            .await
            .map_err(|_| "Could not download the full gist backup.")?;
        if !response.status().is_success() {
            return Err(
                "Could not download the full gist backup. Import the JSON file instead.".into(),
            );
        }
        let mut bytes = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|_| "Could not read the gist backup.")?
        {
            if bytes.len() + chunk.len() > MAX_BACKUP_BYTES {
                return Err("Backup exceeds the 5 MB limit.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        return String::from_utf8(bytes).map_err(|_| "Gist backup is not valid UTF-8.".into());
    }
    let content = file["content"]
        .as_str()
        .ok_or("This gist does not contain an Updainium backup.")?
        .to_owned();
    validate_backup_size(&content)?;
    Ok(content)
}

#[derive(Default)]
pub struct GistSyncRequest(Mutex<Option<AbortHandle>>);
struct SyncGuard<'a>(&'a GistSyncRequest);
impl Drop for SyncGuard<'_> { fn drop(&mut self) { if let Ok(mut handle)=self.0.0.lock(){*handle=None;} } }
async fn sync_operation<T>(sync:&GistSyncRequest,state:&GithubState,future:impl Future<Output=Result<T,String>>)->Result<T,String>{
    let (abort,registration)=AbortHandle::new_pair();
    {
        let mut active=sync.0.lock().map_err(|_|"Gist synchronization state is unavailable.")?;
        if active.is_some(){return Err("Another Gist synchronization request is active.".into());}
        *active=Some(abort);
    }
    let _guard=SyncGuard(sync);
    github_operation(state,async { Abortable::new(future,registration).await.unwrap_or_else(|_|Err("Gist synchronization cancelled.".into())) }).await
}
#[tauri::command]
pub async fn github_cancel_sync(sync:State<'_,GistSyncRequest>)->Result<(),String>{
    if let Some(abort)=sync.0.lock().map_err(|_|"Gist synchronization state is unavailable.")?.as_ref(){abort.abort();}
    let deadline=std::time::Instant::now()+Duration::from_secs(100);
    // Wait until Abortable has dropped the request, then wait for the worker
    // lease that outlives that future. No new manual sync operation may race it.
    loop{
        let active=sync.0.lock().map_err(|_|"Gist synchronization state is unavailable.")?.is_some();
        if !active{break;}
        if std::time::Instant::now()>=deadline{return Err("Gist synchronization has not settled.".into());}
        sleep(Duration::from_millis(50)).await;
    }
    wait_gist_idle().await
}
fn sync_permission(root:&Value,account:&str,id:&str)->Result<bool,String>{
    gist_id(id)?;
    if account.is_empty()||account.len()>39||!account.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid Gist account.".into());}
    if root["version"]!=1{return Err("Unsupported local settings schema.".into());}
    let config=&root["plugins"]["gistSync"];
    let login=account.to_ascii_lowercase();
    let main=root["mainBackups"].get(&login).and_then(Value::as_str);
    if !config["login"].as_str().is_some_and(|v|v.eq_ignore_ascii_case(account))||
        !config["gistId"].as_str().is_some_and(|v|v.eq_ignore_ascii_case(id))||
        !main.is_some_and(|v|v.eq_ignore_ascii_case(id))||
        !config["interval"].as_str().is_some_and(|v|matches!(v,"hourly"|"daily"|"weekly")){
        return Err("Automatic synchronization is not enabled for this account and main Gist.".into());
    }
    Ok(config["allowPrivateSources"].as_bool()==Some(true))
}
fn valid_backup_digest(value:&str)->bool{
    value.len()==64&&value.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f'))
}
fn backup_content_digest(content:&str)->String{
    use sha2::{Digest,Sha256};
    format!("{:x}",Sha256::digest(content.as_bytes()))
}
fn sync_write_permission(root:&Value,account:&str,id:&str,revision:&str,digest:&str,now:u64)->Result<bool,String>{
    let allowed=sync_permission(root,account,id)?;
    let config=&root["plugins"]["gistSync"];let pending=&config["pendingWrite"];
    if config["status"]!="writing"||
        !config["baselineHash"].as_str().is_some_and(valid_backup_digest)||
        !config["baselineRevision"].as_str().is_some_and(|v|revision_id(v).is_ok()&&v.eq_ignore_ascii_case(revision))||
        revision_id(revision).is_err()||!valid_backup_digest(digest)||
        pending["revision"].as_str()!=Some(revision)||pending["contentHash"].as_str()!=Some(digest)||
        pending["startedAt"].as_u64().filter(|v|*v>0).and_then(|at|now.checked_sub(at)).is_none_or(|age|age>300_000){
        return Err("Automatic Gist writes require a fresh exact durable write review.".into());
    }
    Ok(allowed)
}
fn stored_sync_permission_blocking(directory:&Path,account:&str,id:&str,write:Option<(&str,&str)>)->Result<bool,String>{
    let text=crate::external_store::read_settings(directory)?.ok_or("Local settings are unavailable.")?;
    let root:Value=serde_json::from_str(&text).map_err(|_|"Local settings are invalid.")?;
    if let Some((revision,digest))=write{sync_write_permission(&root,account,id,revision,digest,crate::external_store::now_ms())}else{sync_permission(&root,account,id)}
}
async fn stored_sync_permission(directory:&Path,account:&str,id:&str,write:Option<(&str,&str)>)->Result<bool,String>{
    let directory=directory.to_path_buf();let account=account.to_owned();let id=id.to_owned();
    let write=write.map(|(revision,digest)|(revision.to_owned(),digest.to_owned()));
    tauri::async_runtime::spawn_blocking(move||stored_sync_permission_blocking(&directory,&account,&id,write.as_ref().map(|(r,d)|(r.as_str(),d.as_str())))).await.map_err(|_|"Could not validate synchronization permissions.".to_owned())?
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct SyncSnapshot { revision:String, content:String }
#[tauri::command]
pub async fn github_sync_snapshot(app:tauri::AppHandle,state:State<'_,GithubState>,sync:State<'_,GistSyncRequest>,id:String,account_login:String)->Result<SyncSnapshot,String>{
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    sync_operation(&sync,&state,async {
        stored_sync_permission(&directory,&account_login,&id,None).await?;
        if !login(&state)?.eq_ignore_ascii_case(&account_login){return Err("Gist synchronization account changed.".into());}
        let value=api(&token(&state)?,Method::GET,&format!("/gists/{id}"),None).await?;
        if !value["owner"]["login"].as_str().is_some_and(|owner|owner.eq_ignore_ascii_case(&account_login)){
            return Err("Synchronization is only available for your own Gist.".into());
        }
        let revision=value["history"][0]["version"].as_str().ok_or("GitHub did not return a backup revision.")?.to_owned();
        revision_id(&revision)?;
        let content=read_backup_value(&value,&id).await?;
        let allowed=stored_sync_permission(&directory,&account_login,&id,None).await?;
        ensure_gist_private_consent(&content,allowed)?;
        if !login(&state)?.eq_ignore_ascii_case(&account_login){return Err("Gist synchronization account changed.".into());}
        Ok(SyncSnapshot{revision,content})
    }).await
}

#[tauri::command]
pub async fn github_atomic_backup_available() -> Result<bool,String> {
    tauri::async_runtime::spawn_blocking(crate::gist_git::available).await.map_err(|_| "Could not detect Git.".into())
}

fn ensure_gist_private_consent(content:&str,allowed:bool)->Result<(),String>{
    let backup:Value=serde_json::from_str(content).map_err(|_|"Invalid backup JSON.")?;
    let sources=backup["sources"].as_array().ok_or("Backup catalog is missing.")?;
    if !allowed&&sources.iter().any(|source|!source["privateProvider"].is_null()||source["privateCatalogOrigin"]==true){
        return Err("This backup contains private repository identities. Explicitly allow sharing them with this Gist, or export local JSON instead.".into());
    }
    Ok(())
}

#[tauri::command]
pub async fn github_write_backup(
    app:tauri::AppHandle,
    state: State<'_, GithubState>,
    id: Option<String>,
    content: String,
    is_public: bool,
    expected_revision: Option<String>,
    allow_private_sources:Option<bool>,
) -> Result<WrittenGist, String> {
    let admission=crate::admit_gui_mutation(&app)?;
    github_operation(&state, write_backup(&state,id,content,is_public,expected_revision,allow_private_sources==Some(true),None,admission)).await
}

#[tauri::command]
pub async fn github_sync_upload(app:tauri::AppHandle,state:State<'_,GithubState>,sync:State<'_,GistSyncRequest>,id:String,account_login:String,content:String,expected_revision:String,allow_private_sources:Option<bool>)->Result<WrittenGist,String>{
    let admission=crate::admit_gui_mutation(&app)?;
    let directory=app.path().app_config_dir().map_err(|_|"Could not locate application configuration.")?;
    sync_operation(&sync,&state,async {
        if !login(&state)?.eq_ignore_ascii_case(&account_login){return Err("Gist synchronization account changed.".into());}
        validate_backup_size(&content)?;
        let digest=backup_content_digest(&content);
        let allowed=stored_sync_permission(&directory,&account_login,&id,Some((&expected_revision,&digest))).await?;
        write_backup(&state,Some(id),content,false,Some(expected_revision),allowed&&allow_private_sources==Some(true),Some((&directory,&account_login)),admission).await
    }).await
}

async fn write_backup(state:&GithubState,id:Option<String>,content:String,is_public:bool,expected_revision:Option<String>,allow_private_sources:bool,sync_target:Option<(&Path,&str)>,admission:crate::shutdown_gate::MutationLease)->Result<WrittenGist,String>{
    let admission=Arc::new(admission);
    let lease=Arc::new(crate::gist_git::WriteLease::acquire()?);
    let content_digest=backup_content_digest(&content);
    let content=outbound_backup(&content)?;
    ensure_gist_private_consent(&content,allow_private_sources)?;
    let token = token(&state)?;
    let body = gist_write_payload(&content, id.is_none().then_some(is_public));
    let (value,revision) = if let Some(id) = id {
        gist_id(&id)?;
        let expected = expected_revision
            .as_deref()
            .ok_or("Review the latest backup before updating it.")?;
        let existing = api_request(&token, Method::GET, &format!("/gists/{id}"), None).await?;
        verify_revision(&existing.value, expected)?;
        if !existing.value["files"][FILE_NAME].is_object() {
            return Err("This gist is not an Updainium backup.".into());
        }
        if !existing.value["owner"]["login"].as_str().is_some_and(|owner| login(state).is_ok_and(|account|owner.eq_ignore_ascii_case(&account))) {
            return Err("You can only update your own backup gists.".into());
        }
        if let Some((directory,account))=sync_target{
            let allowed=stored_sync_permission(directory,account,&id,Some((expected,&content_digest))).await?;
            ensure_gist_private_consent(&content,allowed&&allow_private_sources)?;
            if !login(state)?.eq_ignore_ascii_case(account){return Err("Gist synchronization account changed.".into());}
        }
        let cancel = crate::gist_git::Cancel::new();
        let flag = cancel.flag();
        let owned_id = id.clone();
        let owned_expected = expected.to_owned();
        let owned_token = token.clone();
        let owned_state=(*state).clone();
        let owned_target=sync_target.map(|(directory,account)|(directory.to_path_buf(),account.to_owned()));
        let worker_lease=lease.clone();
        let worker_admission=admission.clone();
        let written = tauri::async_runtime::spawn_blocking(move || {
            let _lease=worker_lease;
            let _admission=worker_admission;
            crate::gist_git::update(&owned_id,&owned_expected,&owned_token,&content,flag,||{
                if self::token(&owned_state)?!=owned_token{return Err("GitHub account changed during backup.".into());}
                if let Some((directory,account))=owned_target.as_ref(){
                    let allowed=stored_sync_permission_blocking(directory,account,&owned_id,Some((&owned_expected,&content_digest)))?;
                    ensure_gist_private_consent(&content,allowed&&allow_private_sources)?;
                    if !login(&owned_state)?.eq_ignore_ascii_case(account){return Err("Gist synchronization account changed.".into());}
                }
                Ok(())
            })
        }).await.map_err(|_| "Gist update did not complete; refresh remote state.")??;
        drop(cancel);
        let updated = api(&token, Method::GET, &format!("/gists/{id}"), None).await?;
        if updated["history"][0]["version"].as_str()!=Some(written.as_str()) {
            return Err("Gist update was sent but the latest remote revision differs. Refresh before retrying.".into());
        }
        verify_no_interleaving(&updated, expected)?;
        revision_id(&written)?;
        (updated,Some(written))
    } else {
        let created=api(&token, Method::POST, "/gists", Some(body)).await?;
        let revision=created["history"][0]["version"].as_str().filter(|v|revision_id(v).is_ok()).map(str::to_owned);
        (created,revision)
    };
    Ok(WrittenGist{gist:summary(value)?,revision})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_gist_permissions_require_persisted_selection_and_consent(){
        let mut settings=json!({"version":1,"mainBackups":{"alice":"abc"},"plugins":{"gistSync":{"login":"alice","gistId":"abc","interval":"daily"}}});
        assert_eq!(sync_permission(&settings,"Alice","ABC"),Ok(false));
        settings["plugins"]["gistSync"]["allowPrivateSources"]=json!(true);
        assert_eq!(sync_permission(&settings,"alice","abc"),Ok(true));
        assert!(sync_permission(&settings,"bob","abc").is_err());
        assert!(sync_permission(&settings,"alice","def").is_err());
        settings["mainBackups"]["alice"]=json!("def");
        assert!(sync_permission(&settings,"alice","abc").is_err());
        settings["mainBackups"]["alice"]=json!("abc");
        settings["plugins"]["gistSync"]=Value::Null;
        assert!(sync_permission(&settings,"alice","abc").is_err());
    }
    #[test]
    fn automatic_write_needs_exact_pending_content_and_fresh_revision(){
        let revision="a".repeat(40);let digest=backup_content_digest("{\"name\":\"Приложение\"}");
        let mut root=json!({"version":1,"mainBackups":{"alice":"abc"},"plugins":{"gistSync":{"login":"alice","gistId":"abc","interval":"daily","status":"idle","baselineHash":"b".repeat(64),"baselineRevision":"c".repeat(40)}}});
        let check=|root:&Value|sync_write_permission(root,"alice","abc",&revision,&digest,1000);
        assert!(check(&root).is_err());
        root["plugins"]["gistSync"]["status"]=json!("writing");
        root["plugins"]["gistSync"]["pendingWrite"]=json!({"revision":revision,"contentHash":digest,"startedAt":900});
        // A durable journal cannot authorize a newer remote revision than the synchronized baseline.
        assert!(check(&root).is_err());
        root["plugins"]["gistSync"]["baselineRevision"]=json!(revision);
        assert_eq!(check(&root),Ok(false));
        assert!(sync_write_permission(&root,"alice","abc",&"d".repeat(40),&digest,1000).is_err());
        assert!(sync_write_permission(&root,"alice","abc",&revision,&backup_content_digest("{}"),1000).is_err());
        assert!(sync_write_permission(&root,"alice","abc",&revision,&digest,500_000).is_err());
        assert!(sync_write_permission(&root,"alice","abc",&revision,&digest,800).is_err());
        for status in ["review","incoming","conflict","unknown"]{
            root["plugins"]["gistSync"]["status"]=json!(status);
            assert!(sync_permission(&root,"alice","abc").is_ok());
            assert!(check(&root).is_err());
        }
    }
    #[test]
    fn raw_backup_fallback_requires_the_same_immutable_gist_and_file(){
        let revision="a".repeat(40);
        let valid=format!("https://gist.githubusercontent.com/alice/abc/raw/{revision}/{FILE_NAME}");
        let mut value=json!({"id":"abc","owner":{"login":"Alice"},"files":{(FILE_NAME):{"raw_url":valid}}});
        assert!(raw_backup_url(&value,"abc").is_ok());
        assert!(raw_backup_url(&value,"def").is_err());
        for url in [
            format!("https://gist.githubusercontent.com/alice/abc/raw/{FILE_NAME}"),
            format!("https://gist.githubusercontent.com/alice/abc/raw/{revision}/other.json"),
            format!("https://gist.githubusercontent.com/bob/abc/raw/{revision}/{FILE_NAME}"),
            format!("https://gist.githubusercontent.com/alice/abc/raw/{revision}/{FILE_NAME}?x=1"),
        ]{value["files"][FILE_NAME]["raw_url"]=json!(url);assert!(raw_backup_url(&value,"abc").is_err());}
    }
    #[test]
    fn revision_checks_reject_invalid_paths_and_stale_updates() {
        let current = "a".repeat(40);
        let older = "b".repeat(40);
        let gist = json!({ "history": [{ "version": current }] });
        assert!(verify_revision(&gist, &current).is_ok());
        assert!(verify_revision(&gist, &older)
            .unwrap_err()
            .contains("changed on GitHub"));
        assert!(verify_revision(&json!({}), &current).is_err());
        for revision in ["", "../other", "abc?token=x", "abcd"] {
            assert!(revision_id(revision).is_err());
        }
    }

    #[test]
    fn interleaving_check_accepts_our_update_and_flags_concurrent_writes() {
        let base = "a".repeat(40);
        let ours = "b".repeat(40);
        let theirs = "c".repeat(40);
        let updated = json!({ "history": [{ "version": ours }, { "version": base }] });
        assert!(verify_no_interleaving(&updated, &base).is_ok());
        let unchanged = json!({ "history": [{ "version": base }] });
        assert!(verify_no_interleaving(&unchanged, &base).is_ok());
        let clobbered = json!({ "history": [
            { "version": ours },
            { "version": theirs },
            { "version": base }
        ] });
        assert!(verify_no_interleaving(&clobbered, &base)
            .unwrap_err()
            .contains("while your update was uploading"));
        assert!(verify_no_interleaving(&json!({}), &base).is_err());
        assert!(verify_no_interleaving(&json!({ "history": [] }), &base).is_err());
    }

    #[test]
    fn cancel_stops_pending_request_and_allows_next_request() {
        let state = GithubState(
            Arc::default(),
            Arc::new(TestCredentials::default()),
            RequestRegistry::default(),
        );
        tauri::async_runtime::block_on(async {
            let waiting = github_operation(&state, std::future::pending::<Result<(), String>>());
            let cancelling = async {
                cancel_request(&state).unwrap();
            };
            let (result, ()) = futures_util::join!(waiting, cancelling);
            assert_eq!(result.unwrap_err(), "GitHub request cancelled.");
            assert_eq!(state.0.lock().unwrap().generation, 1);
            assert_eq!(state.2.len(), 0);
            assert_eq!(github_operation(&state, async { Ok(7) }).await.unwrap(), 7);
        });
    }

    #[test]
    fn concurrent_requests_keep_independent_cancel_handles() {
        let state = GithubState(
            Arc::default(),
            Arc::new(TestCredentials::default()),
            RequestRegistry::default(),
        );
        tauri::async_runtime::block_on(async {
            let first = github_operation(&state, std::future::pending::<Result<(), String>>());
            let second = github_operation(&state, std::future::pending::<Result<(), String>>());
            let inspect = async {
                assert_eq!(state.2.len(), 2);
                assert_eq!(github_operation(&state, async { Ok(7) }).await.unwrap(), 7);
                assert_eq!(state.2.len(), 2);
                cancel_request(&state).unwrap();
            };
            let (first, second, ()) = futures_util::join!(first, second, inspect);
            assert_eq!(first.unwrap_err(), "GitHub request cancelled.");
            assert_eq!(second.unwrap_err(), "GitHub request cancelled.");
            assert_eq!(state.2.len(), 0);
        });
    }

    #[test]
    fn gist_creation_respects_visibility_and_updates_preserve_it() {
        let secret = gist_write_payload("backup-json", Some(false));
        let public = gist_write_payload("backup-json", Some(true));
        let update = gist_write_payload("backup-json", None);
        assert_eq!(secret["public"], false);
        assert_eq!(public["public"], true);
        assert!(update.get("public").is_none());
        assert_eq!(update["files"][FILE_NAME]["content"], "backup-json");
        assert_eq!(update["files"].as_object().unwrap().len(), 1);
    }

    #[derive(Default)]
    struct TestCredentials(Mutex<Option<SavedAccount>>);
    impl CredentialStore for TestCredentials {
        fn load(&self) -> Result<Option<SavedAccount>, String> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, account: &SavedAccount) -> Result<(), String> {
            *self.0.lock().unwrap() = Some(account.clone());
            Ok(())
        }
        fn delete(&self) -> Result<(), String> {
            *self.0.lock().unwrap() = None;
            Ok(())
        }
    }

    #[test]
    fn sign_in_survives_restart_and_disconnect_removes_saved_credentials() {
        let credentials = Arc::new(TestCredentials::default());
        let first = GithubState(
            Arc::default(),
            credentials.clone(),
            RequestRegistry::default(),
        );
        tauri::async_runtime::block_on(store_account(
            &first,
            "test-token".into(),
            &Account {
                login: "alice".into(),
            },
            0, None
        ))
        .unwrap();
        drop(first);
        let restarted = GithubState(
            Arc::default(),
            credentials.clone(),
            RequestRegistry::default(),
        );
        assert_eq!(
            restore_saved_session(&restarted).unwrap().unwrap().login,
            "alice"
        );
        assert_eq!(token(&restarted).unwrap(), "test-token");
        disconnect_session(&restarted).unwrap();
        assert!(token(&restarted).is_err());
        let after_disconnect = GithubState(Arc::default(), credentials, RequestRegistry::default());
        assert!(restore_saved_session(&after_disconnect).unwrap().is_none());
    }

    #[test]
    fn cancelled_sign_in_cannot_save_credentials() {
        let credentials = Arc::new(TestCredentials::default());
        let state = GithubState(
            Arc::default(),
            credentials.clone(),
            RequestRegistry::default(),
        );
        state.0.lock().unwrap().generation = 1;
        assert!(tauri::async_runtime::block_on(store_account(
            &state,
            "test-token".into(),
            &Account {
                login: "alice".into()
            },
            0, None
        ))
        .is_err());
        assert!(credentials.load().unwrap().is_none());
        assert!(token(&state).is_err());
    }

    struct FailingDeleteCredentials;
    impl CredentialStore for FailingDeleteCredentials{
        fn load(&self)->Result<Option<SavedAccount>,String>{Ok(Some(SavedAccount{token:"old".into(),login:"alice".into()}))}
        fn save(&self,_:&SavedAccount)->Result<(),String>{Ok(())}
        fn delete(&self)->Result<(),String>{Err("vault locked".into())}
    }
    #[test]
    fn failed_gist_disconnect_does_not_restore_revoked_session(){
        let state=GithubState(Arc::default(),Arc::new(FailingDeleteCredentials),RequestRegistry::default());
        assert!(restore_saved_session(&state).unwrap().is_some());
        assert!(disconnect_session(&state).is_err());
        assert!(restore_saved_session(&state).unwrap().is_none());
        assert!(token(&state).is_err());
        let generation=state.0.lock().unwrap().generation;
        tauri::async_runtime::block_on(store_account(&state,"new".into(),&Account{login:"bob".into()},generation,None)).unwrap();
        assert_eq!(token(&state).unwrap(),"new");
    }
    struct TestTokenStore(Mutex<Option<String>>,bool);
    impl TokenStore for TestTokenStore{
        fn read(&self)->Result<Option<String>,String>{Ok(self.0.lock().unwrap().clone())}
        fn write(&self,token:&str)->Result<(),String>{*self.0.lock().unwrap()=Some(token.into());Ok(())}
        fn delete(&self)->Result<(),String>{if self.1{return Err("vault locked".into());}*self.0.lock().unwrap()=None;Ok(())}
    }
    #[test]
    fn delayed_token_save_cannot_resurrect_a_cleared_or_replaced_token(){
        let state=ApiTokenState(Arc::default(),Arc::new(TestTokenStore(Mutex::new(Some("old".into())),false)));
        let old=state.begin_change().unwrap();
        let clear=state.begin_change().unwrap();
        remove_api_token(&state,clear).unwrap();
        assert!(store_api_token(&state,old,"stale".into()).is_err());
        assert_eq!(load_api_token(&state).unwrap(),None);
        let first=state.begin_change().unwrap();
        let second=state.begin_change().unwrap();
        store_api_token(&state,second,"new".into()).unwrap();
        assert!(store_api_token(&state,first,"stale".into()).is_err());
        assert_eq!(load_api_token(&state).unwrap().as_deref(),Some("new"));
    }
    #[test]
    fn failed_api_token_delete_blocks_vault_reload_in_current_process(){
        let state=ApiTokenState(Arc::default(),Arc::new(TestTokenStore(Mutex::new(Some("old".into())),true)));
        let clear=state.begin_change().unwrap();
        assert!(remove_api_token(&state,clear).is_err());
        assert_eq!(load_api_token(&state).unwrap(),None);
    }

    #[test]
    fn rejects_gist_path_injection() {
        assert!(gist_id("abc123").is_ok());
        for id in [
            "",
            "../user",
            "abc?token=x",
            "https://github.com",
            "abc/def",
        ] {
            assert!(gist_id(id).is_err());
        }
    }
    #[test]
    fn private_repository_identities_require_gist_consent(){
        let private=r#"{"sources":[{"privateProvider":"github","url":"https://github.com/owner/private"}]}"#;
        let public=r#"{"sources":[{"url":"https://github.com/owner/public"}]}"#;
        assert!(ensure_gist_private_consent(private,false).is_err());
        assert!(ensure_gist_private_consent(private,true).is_ok());
        assert!(ensure_gist_private_consent(public,false).is_ok());
        assert!(ensure_gist_private_consent("{}",true).is_err());
    }

}
