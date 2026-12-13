use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use url::Url;

pub const API_VERSION: u32 = 1;
pub const SCHEME: &str = "updainium";
const MAX_LINK: usize = 6 * 1024 * 1024 + 4096;
const MAX_PAYLOAD: usize = 2 * 1024 * 1024;
const MAX_ARGUMENT: usize = 4096;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind { Open, Add, Library, Search, Refresh, Review, Launch, Remove, Settings, App, Apps, NativeInstall, NativeUpdate, NativeUninstall, NativeTrack, Update, Rollback, OpenFolder, ReleaseHistory, ReleaseReview, InstallTracked, Uninstall, Repair, VersionPolicy, QueueReview, QueuePause, QueueResume, QueueCancel, QueueSkip, MigrationReview, Catalog, SubscribeCatalog }

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Action { pub kind: Kind, pub payload: Option<String> }

fn kind(name: &str) -> Option<Kind> {
    Some(match name {
        "open" => Kind::Open, "add" | "install" => Kind::Add,
        "library" | "list" => Kind::Library, "search" => Kind::Search,
        "refresh" => Kind::Refresh, "review" => Kind::Review,
        "launch" => Kind::Launch, "remove" => Kind::Remove, "update"=>Kind::Update, "rollback"=>Kind::Rollback, "open-folder"=>Kind::OpenFolder,
        "release-history"=>Kind::ReleaseHistory, "release-review"=>Kind::ReleaseReview,
        "install-tracked"=>Kind::InstallTracked, "uninstall"=>Kind::Uninstall, "repair"=>Kind::Repair, "version-policy"=>Kind::VersionPolicy,
        "queue-review"=>Kind::QueueReview, "queue-pause"=>Kind::QueuePause, "queue-resume"=>Kind::QueueResume, "queue-cancel"=>Kind::QueueCancel, "queue-skip"=>Kind::QueueSkip,
        "migration-review"=>Kind::MigrationReview,
        "catalog"=>Kind::Catalog, "subscribe-catalog"=>Kind::SubscribeCatalog,
        "settings" => Kind::Settings, "app" => Kind::App, "apps" => Kind::Apps,
        "native-install"=>Kind::NativeInstall,"native-update"=>Kind::NativeUpdate,"native-uninstall"=>Kind::NativeUninstall,"native-track"=>Kind::NativeTrack,
        _ => return None,
    })
}

fn decode(value: &str, plus: bool) -> Result<String, String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' => {
                let hex = |b: u8| (b as char).to_digit(16).map(|v| v as u8);
                if i + 2 >= bytes.len() { return Err("Malformed percent encoding.".into()); }
                let hi = hex(bytes[i+1]).ok_or("Malformed percent encoding.")?;
                let lo = hex(bytes[i+2]).ok_or("Malformed percent encoding.")?;
                out.push((hi << 4) | lo);
                i += 3;
            }
            b'+' if plus => { out.push(b' '); i += 1; }
            b => { out.push(b); i += 1; }
        }
    }
    String::from_utf8(out).map_err(|_| "Invalid UTF-8 argument.".into())
}

pub fn valid_id(id: &str) -> bool {
    id.len()<=128&&id.as_bytes().first().is_some_and(|b|b.is_ascii_alphanumeric())&&
        id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'-'|b'_'|b'.'))&&
        !matches!(id,"constructor"|"prototype"|"toString"|"toLocaleString"|"valueOf"|"hasOwnProperty"|"isPrototypeOf"|"propertyIsEnumerable")
}


pub fn repository_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value).map_err(|_| "Invalid repository URL.")?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty()
        || url.password().is_some() || url.query().is_some() || url.fragment().is_some()
        || url.path_segments().map(|p| p.filter(|s| !s.is_empty()).count()).unwrap_or(0) < 2
        || value.len() > MAX_ARGUMENT || value.chars().any(char::is_control) {
        return Err("Expected an HTTPS repository URL without credentials, query, or fragment.".into());
    }
    Ok(url)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReleaseReview { id:String,tag:String }
fn valid_review_tag(tag:&str)->bool{
    !tag.chars().all(|c|c.is_whitespace()||c=='\u{feff}')&&tag.len()<=1024&&!matches!(tag,"."|"..")&&!tag.chars().any(char::is_control)
}
fn release_review(payload:&str)->Result<ReleaseReview,String>{
    let value:ReleaseReview=serde_json::from_str(payload).map_err(|_|"Invalid release review.")?;
    if !valid_id(&value.id)||!valid_review_tag(&value.tag){return Err("Invalid release review identity.".into());}
    Ok(value)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct VersionPolicyRequest { id:String,operation:String,#[serde(default,deserialize_with="explicit_version")]version:Option<String> }
fn explicit_version<'de,D:serde::Deserializer<'de>>(deserializer:D)->Result<Option<String>,D::Error>{
    String::deserialize(deserializer).map(Some)
}
fn version_policy(payload:&str)->Result<VersionPolicyRequest,String>{
    let value:VersionPolicyRequest=serde_json::from_str(payload).map_err(|_|"Invalid version policy request.")?;
    if !valid_id(&value.id)||!match value.operation.as_str(){
        "unpin"=>value.version.is_none(),
        "pin"|"skip"|"unskip"=>value.version.as_deref().is_some_and(valid_review_tag),
        _=>false
    }{return Err("Invalid version policy request.".into());}
    Ok(value)
}
impl Action {
    pub fn new(kind: Kind, payload: Option<String>) -> Result<Self, String> {
        let p = payload.as_deref();
        if let Some(value) = p {
            let max = if matches!(kind, Kind::App | Kind::Apps) { MAX_PAYLOAD } else { MAX_ARGUMENT };
            if value.len() > max || value.contains('\0') ||
                (!matches!(kind, Kind::App | Kind::Apps) && value.chars().any(char::is_control)) {
                return Err("Invalid or oversized action argument.".into());
            }
        }
        match kind {
            Kind::Add => { if let Some(value) = p { repository_url(value)?; } }
            Kind::Catalog | Kind::SubscribeCatalog => { crate::shared_catalog::public_url(p.ok_or("Missing public catalog URL.")?)?; }
            Kind::Search => {}
            Kind::Refresh | Kind::Review => {
                if p.is_some_and(|id| !valid_id(id)) { return Err("Invalid application ID.".into()); }
            }
            Kind::Launch | Kind::Remove | Kind::Update | Kind::Rollback | Kind::OpenFolder | Kind::ReleaseHistory | Kind::InstallTracked | Kind::Uninstall | Kind::Repair | Kind::QueueSkip | Kind::MigrationReview | Kind::NativeInstall | Kind::NativeUpdate | Kind::NativeUninstall => {
                if !p.is_some_and(valid_id) { return Err("A valid application ID is required.".into()); }
            }
            Kind::ReleaseReview=>{release_review(p.ok_or("Missing release review.")?)?;}
            Kind::VersionPolicy=>{version_policy(p.ok_or("Missing version policy request.")?)?;}
            Kind::NativeTrack => {
                let payload=p.ok_or("Missing package identity JSON.")?;
                let value:serde_json::Value=serde_json::from_str(payload).map_err(|_|"Invalid package identity JSON.")?;
                if !crate::package_managers::valid_package_identity(&value){return Err("Invalid package identity.".into());}
            }
            Kind::App | Kind::Apps => {
                let v: serde_json::Value = serde_json::from_str(p.ok_or("Missing import JSON.")?)
                    .map_err(|_| "Invalid import JSON.")?;
                let entries=if kind==Kind::App {
                    if !v.is_object(){return Err("Invalid import payload shape.".into());}
                    std::slice::from_ref(&v)
                }else{
                    v.as_array().map(Vec::as_slice).ok_or("Invalid import payload shape.")?
                };
                if entries.is_empty()||entries.len()>1000{return Err("Import must contain 1–1000 repositories.".into());}
                for entry in entries {
                    repository_url(entry.as_object().and_then(|row|row.get("url")).and_then(serde_json::Value::as_str).ok_or("Every imported application must include a repository URL.")?)?;
                }
            }
            _ => { if p.is_some() { return Err("Unexpected action argument.".into()); } }
        }
        Ok(Self { kind, payload })
    }

    pub fn to_uri(&self) -> String {
        let (name, key) = match self.kind {
            Kind::Open => ("open", None), Kind::Library => ("library", None),
            Kind::Settings => ("settings", None), Kind::QueueReview=>("queue-review",None), Kind::QueuePause=>("queue-pause",None), Kind::QueueResume=>("queue-resume",None), Kind::QueueCancel=>("queue-cancel",None), Kind::QueueSkip=>("queue-skip",Some("id")), Kind::MigrationReview=>("migration-review",Some("id")), Kind::Add => ("add", Some("url")),
            Kind::Search => ("search", Some("q")), Kind::Refresh => ("refresh", Some("id")),
            Kind::Review => ("review", Some("id")), Kind::Launch => ("launch", Some("id")),
            Kind::Remove => ("remove", Some("id")), Kind::Update=>("update",Some("id")), Kind::Rollback=>("rollback",Some("id")), Kind::OpenFolder=>("open-folder",Some("id")), Kind::App => ("app", Some("json")),
            Kind::Apps => ("apps", Some("json")), Kind::Catalog=>("catalog",Some("url")), Kind::SubscribeCatalog=>("subscribe-catalog",Some("url")), Kind::ReleaseHistory=>("release-history",Some("id")), Kind::ReleaseReview=>("release-review",Some("json")), Kind::VersionPolicy=>("version-policy",Some("json")),
            Kind::InstallTracked=>("install-tracked",Some("id")),Kind::Uninstall=>("uninstall",Some("id")),Kind::Repair=>("repair",Some("id")),
            Kind::NativeInstall=>("native-install",Some("id")),Kind::NativeUpdate=>("native-update",Some("id")),Kind::NativeUninstall=>("native-uninstall",Some("id")),Kind::NativeTrack=>("native-track",Some("json")),
        };
        let mut uri = Url::parse(&format!("{SCHEME}://action/{name}")).expect("static scheme");
        if let (Some(key), Some(value)) = (key, &self.payload) {
            uri.query_pairs_mut().append_pair(key, value);
        }
        uri.to_string()
    }
}

pub fn parse_uri(raw: &str) -> Result<Action, String> {
    if raw.len() > MAX_LINK || raw.chars().any(char::is_control) {
        return Err("Invalid or oversized deep link.".into());
    }
    let url = Url::parse(raw).map_err(|_| "Invalid deep link.")?;
    if url.scheme() != SCHEME || !url.username().is_empty() || url.password().is_some()
        || url.port().is_some() || url.fragment().is_some() {
        return Err("Invalid Updainium deep link.".into());
    }
    let host = url.host_str().unwrap_or("");
    let path = url.path().trim_start_matches('/');
    let (name, tail) = path.split_once('/').map_or((path, None), |(n,t)| (n,Some(t)));
    let (name, legacy_tail) = if host == "action" {
        if tail.is_some() || name.is_empty() { return Err("Invalid action path.".into()); }
        (name, None)
    } else if name.is_empty() {
        (if host.is_empty() || host == "open" { "open" } else { host }, None)
    } else if kind(name).is_some() {
        (name, tail)
    } else {
        return Err("Unknown deep-link action.".into());
    };
    let kind = kind(name).ok_or("Unknown deep-link action.")?;
    let key = match kind {
        Kind::Add | Kind::Catalog | Kind::SubscribeCatalog => Some("url"), Kind::Search => Some("q"),
        Kind::Refresh | Kind::Review | Kind::Launch | Kind::Remove | Kind::Update | Kind::Rollback | Kind::OpenFolder | Kind::ReleaseHistory | Kind::InstallTracked | Kind::Uninstall | Kind::Repair | Kind::QueueSkip | Kind::MigrationReview | Kind::NativeInstall | Kind::NativeUpdate | Kind::NativeUninstall => Some("id"),
        Kind::NativeTrack|Kind::ReleaseReview|Kind::VersionPolicy=>Some("json"),
        Kind::App | Kind::Apps => Some("json"), _ => None,
    };
    let mut args = BTreeMap::new();
    if let Some(query) = url.query() {
        for pair in query.split('&') {
            let (k,v) = pair.split_once('=').ok_or("Invalid query argument.")?;
            let k = decode(k, true)?;
            let v = decode(v, true)?;
            if Some(k.as_str()) != key || args.insert(k, v).is_some() {
                return Err("Unknown or duplicate query argument.".into());
            }
        }
    }
    let payload = if let Some(tail) = legacy_tail {
        if !matches!(kind, Kind::App | Kind::Apps | Kind::Add) || !args.is_empty() {
            return Err("Ambiguous deep-link payload.".into());
        }
        Some(decode(tail, false)?)
    } else { args.into_values().next() };
    Action::new(kind, payload)
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckScope { All, Id(String), Favorites }

#[derive(Debug, PartialEq, Eq)]
pub enum Cli { Help, Version, Capabilities, Read(&'static str), History(Option<String>), LocalInventory, Check(CheckScope), AutomationTick, Managers, ManagerVersion(String), ManagerInstalled(String), ManagerUpdates(String), ManagerSearch(String,String), ManagerSearchMany(Vec<String>,String), ManagerCheckUpdate(crate::package_managers::manual::UpdateRequest), ManagerResolve(String,String,String), ProtocolStatus, RegisterProtocol, Interactive(Action) }

pub fn parse_cli(args: &[String]) -> Result<Cli, String> {
    let verb = args.first().map(String::as_str).unwrap_or("--help");
    let rest = args.get(1..).unwrap_or(&[]);
    let optional = || -> Result<Option<String>, String> {
        if rest.len() > 1 { return Err("Unexpected arguments.".into()); }
        Ok(rest.first().cloned())
    };
    match verb {
        "--help" | "-h" | "help" if rest.is_empty() => Ok(Cli::Help),
        "--version" | "-V" | "version" if rest.is_empty() => Ok(Cli::Version),
        "capabilities" if rest.is_empty() || rest == ["--json"] => Ok(Cli::Capabilities),
        "list" | "updates" | "status" if rest.is_empty() || rest == ["--json"] =>
            Ok(Cli::Read(match verb { "list" => "list", "updates" => "updates", _ => "status" })),
        "automation-tick" if rest.is_empty() || rest == ["--json"] => Ok(Cli::AutomationTick),
        "check" => {
            let args=rest.strip_suffix(&["--json".to_owned()]).unwrap_or(rest);
            let scope=match args {
                [flag] if flag=="--all"=>CheckScope::All,
                [flag] if flag=="--favorites"=>CheckScope::Favorites,
                [flag,id] if flag=="--id"&&valid_id(id)=>CheckScope::Id(id.clone()),
                _=>return Err("Use check --all|--favorites|--id ID [--json].".into()),
            };
            Ok(Cli::Check(scope))
        }
        "local-inventory" if rest.is_empty() || rest == ["--json"] => Ok(Cli::LocalInventory),
        "history" => {
            let args = rest.strip_suffix(&["--json".to_owned()]).unwrap_or(rest);
            match args {
                [] => Ok(Cli::History(None)),
                [flag, id] if flag == "--id" && valid_id(id) => Ok(Cli::History(Some(id.clone()))),
                _ => Err("Use history [--id ID] [--json].".into()),
            }
        }
        "managers" if rest.is_empty() || rest == ["--json"] => Ok(Cli::Managers),
        "manager-version" if rest.len()==1 && valid_id(&rest[0]) => Ok(Cli::ManagerVersion(rest[0].clone())),
        "manager-installed" if rest.len()==1 && valid_id(&rest[0]) => Ok(Cli::ManagerInstalled(rest[0].clone())),
        "manager-updates" if rest.len()==1 && valid_id(&rest[0]) => Ok(Cli::ManagerUpdates(rest[0].clone())),
        "manager-resolve" if rest.len()==3 && valid_id(&rest[0]) => Ok(Cli::ManagerResolve(rest[0].clone(),rest[1].clone(),rest[2].clone())),
        "manager-search" if rest.len()==2 && valid_id(&rest[0]) => Ok(Cli::ManagerSearch(rest[0].clone(),rest[1].clone())),
        "manager-search-many"|"package-search-many" => {let (managers,term)=crate::package_managers::manual::parse_search(rest)?;Ok(Cli::ManagerSearchMany(managers,term))},
        "manager-check-update"|"package-update" => Ok(Cli::ManagerCheckUpdate(crate::package_managers::manual::parse_update(rest)?)),
        "protocol-status" if rest.is_empty() || rest == ["--json"] => Ok(Cli::ProtocolStatus),
        "register-protocol" if rest.is_empty() => Ok(Cli::RegisterProtocol),
        "open" | "library" | "settings" | "queue-review" | "queue-pause" | "queue-resume" | "queue-cancel" if rest.is_empty() =>
            Ok(Cli::Interactive(Action::new(kind(verb).unwrap(), None)?)),
        "add" | "install" | "search" | "catalog" | "subscribe-catalog" =>
            Ok(Cli::Interactive(Action::new(kind(verb).unwrap(), optional()?)?)),
        "release-review" => match rest {
            [id_flag,id,tag_flag,tag] if id_flag=="--id"&&tag_flag=="--tag"=>Ok(Cli::Interactive(Action::new(Kind::ReleaseReview,Some(serde_json::json!({"id":id,"tag":tag}).to_string()))?)),
            _=>Err("Use release-review --id ID --tag TAG.".into()),
        },
        "pin"|"skip"|"unskip"|"unpin" => {
            let payload=match rest{
                [flag,id] if flag=="--id"&&verb=="unpin"=>serde_json::json!({"id":id,"operation":verb}),
                [flag,id,version_flag,version] if flag=="--id"&&version_flag=="--version"&&verb!="unpin"=>serde_json::json!({"id":id,"operation":verb,"version":version}),
                _=>return Err("Use pin|skip|unskip --id ID --version VERSION, or unpin --id ID.".into())
            };
            Ok(Cli::Interactive(Action::new(Kind::VersionPolicy,Some(payload.to_string()))?))
        },
        "native-track" if rest.len()==1=>Ok(Cli::Interactive(Action::new(Kind::NativeTrack,Some(rest[0].clone()))?)),
        "refresh" | "review" | "launch" | "remove" | "update" | "rollback" | "open-folder" | "release-history" | "install-tracked" | "uninstall" | "repair" | "queue-skip" | "migration-review" | "native-install" | "native-update" | "native-uninstall" => {
            let k = kind(verb).unwrap();
            let payload = match rest {
                [] if matches!(k, Kind::Refresh | Kind::Review) => None,
                [flag] if flag == "--all" && matches!(k, Kind::Refresh | Kind::Review) => None,
                [flag,id] if flag == "--id" => Some(id.clone()),
                _ => return Err("Use --id ID, or --all for refresh/review.".into()),
            };
            Ok(Cli::Interactive(Action::new(k, payload)?))
        }
        _ => Err("Unknown command or invalid arguments. See --help.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn legacy_query_names_dispatch_to_same_manual_contract(){
        let parse=|args:&[&str]|parse_cli(&args.iter().map(|s|s.to_string()).collect::<Vec<_>>());
        assert_eq!(parse(&["manager-search-many","winget,scoop","curl"]).unwrap(),parse(&["package-search-many","winget,scoop","curl","--json"]).unwrap());
        assert_eq!(parse(&["manager-check-update","ext-test","source","user","app"]).unwrap(),parse(&["package-update","ext-test","source","user","app","--json"]).unwrap());
        assert!(parse(&["package-search-many","winget,winget","curl"]).is_err());
        assert!(parse(&["package-update","ext-test","source","user","app","--force"]).is_err());
    }
    #[test]
    fn source_ids_match_shared_contract(){
        let cases:Vec<(String,bool)>=serde_json::from_str(include_str!("../../tests/fixtures/source-ids.json")).unwrap();
        for (id,expected) in cases{assert_eq!(valid_id(&id),expected,"{id:?}");}
    }
    #[test]
    fn canonical_roundtrip_and_legacy_links() {
        for action in [
            Action::new(Kind::Add, None).unwrap(),
            Action::new(Kind::Add, Some("https://github.com/a/b".into())).unwrap(),
            Action::new(Kind::Search, Some("тест + space".into())).unwrap(),
            Action::new(Kind::Review, Some("id-1".into())).unwrap(),
            Action::new(Kind::Apps, Some("[{\"url\":\"https://github.com/a/b\"}]".into())).unwrap(),
        ] { assert_eq!(parse_uri(&action.to_uri()).unwrap(), action); }
        assert_eq!(parse_uri("updainium://open/add?url=https%3A%2F%2Fgithub.com%2Fa%2Fb").unwrap().kind, Kind::Add);
        assert_eq!(parse_uri("updainium://open/app/%7B%22url%22%3A%22https%3A%2F%2Fgithub.com%2Fa%2Fb%22%7D").unwrap().kind, Kind::App);
        assert_eq!(parse_uri("updainium://add").unwrap().kind, Kind::Add);
    }
    #[test]
    fn invalid_links_never_create_actions() {
        for uri in [
            "https://action/add", "updainium://action/unknown", "updainium://action/launch",
            "updainium://action/remove?id=../x", "updainium://action/search?q=%FF",
            "updainium://action/search?q=%ZZ", "updainium://action/search?q=a&q=b",
            "updainium://action/open?extra=x", "updainium://action/add?url=http%3A%2F%2Fx%2Fa%2Fb",
            "updainium://action/add?url=https%3A%2F%2Fuser%3Asecret%40x%2Fa%2Fb",
            "updainium://action/app?json=%5B%5D",
        ] { assert!(parse_uri(uri).is_err(), "{uri}"); }
        assert!(parse_uri(&format!("updainium://action/search?q={}", "x".repeat(4097))).is_err());
    }
    #[test]
    fn import_payload_is_validated_before_queue_delivery(){
        use serde_json::json;
        let url="https://github.com/a/b";
        assert!(Action::new(Kind::App,Some(json!({"url":url,"launchEnvironment":"TOKEN=x"}).to_string())).is_ok());
        for raw in [format!("{url}?"),format!("{url}#"),format!("{url}\n"),format!("{url}\u{0085}"),format!("{url}/{}","x".repeat(4096)),"https://user:token@github.com/a/b".into(),"http://github.com/a/b".into(),"https://github.com/a".into()]{
            assert!(Action::new(Kind::App,Some(json!({"url":raw}).to_string())).is_err());
        }
        for value in [json!([]),json!([{}]),json!([null]),json!([{"url":url},{}]),json!(vec![json!({"url":url});1001])]{
            assert!(Action::new(Kind::Apps,Some(value.to_string())).is_err());
        }
        assert!(Action::new(Kind::Apps,Some(json!(vec![json!({"url":url});1000]).to_string())).is_ok());
        assert!(Action::new(Kind::App,Some(json!({"url":url,"extra":"x".repeat(MAX_PAYLOAD)}).to_string())).is_err());
    }
    #[test]
    fn exact_release_review_is_an_opaque_gui_request(){
        let args=["release-review","--id","app-1","--tag","release/版本+1"].map(str::to_owned);
        let Cli::Interactive(action)=parse_cli(&args).unwrap()else{panic!("expected GUI action");};
        assert_eq!(action.kind,Kind::ReleaseReview);
        assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
        assert_eq!(release_review(action.payload.as_deref().unwrap()).unwrap().tag,"release/版本+1");
        for payload in [r#"{"id":"../x","tag":"v1"}"#,r#"{"id":"app","tag":".."}"#,r#"{"id":"app","tag":"v1","url":"https://evil.example/x"}"#,r#"{"id":"app","tag":"v1","tag":"v2"}"#]{
            assert!(Action::new(Kind::ReleaseReview,Some(payload.into())).is_err());
        }
        assert!(parse_cli(&["release-review","--id","app"].map(str::to_owned)).is_err());
    }
    #[test]
    fn version_policy_is_exact_and_confirmed_in_gui(){
        for operation in ["pin","skip","unskip","unpin"]{
            let mut args=vec![operation.to_owned(),"--id".into(),"app-1".into()];
            if operation!="unpin"{args.extend(["--version".into(),"2:1.0-1".into()]);}
            let Cli::Interactive(action)=parse_cli(&args).unwrap()else{panic!("expected interactive action");};
            assert_eq!(action.kind,Kind::VersionPolicy);
            assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
            let request=version_policy(action.payload.as_deref().unwrap()).unwrap();
            assert_eq!(request.operation,operation);
        }
        for payload in [r#"{"id":"app","operation":"skip"}"#,r#"{"id":"app","operation":"unpin","version":"1"}"#,r#"{"id":"app","operation":"unpin","version":null}"#,r#"{"id":"app","operation":"install","version":"1"}"#,r#"{"id":"../x","operation":"unpin"}"#,r#"{"id":"app","operation":"pin","version":"1","extra":true}"#]{
            assert!(Action::new(Kind::VersionPolicy,Some(payload.into())).is_err());
        }
    }
    #[test]
    fn queue_review_is_read_only_gui_dispatch(){
        let action=Action::new(Kind::QueueReview,None).unwrap();
        assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
        assert_eq!(parse_cli(&["queue-review".into()]).unwrap(),Cli::Interactive(action));
        assert!(parse_uri("updainium://action/queue-review?id=app").is_err());
        for (verb,kind) in [("queue-pause",Kind::QueuePause),("queue-resume",Kind::QueueResume),("queue-cancel",Kind::QueueCancel)]{
            let action=Action::new(kind,None).unwrap();assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
            assert_eq!(parse_cli(&[verb.into()]).unwrap(),Cli::Interactive(action));
            assert!(parse_uri(&format!("updainium://action/{verb}?id=app")).is_err());
        }
        for (verb,kind) in [("queue-skip",Kind::QueueSkip),("migration-review",Kind::MigrationReview)]{
            let action=Action::new(kind,Some("app-1".into())).unwrap();assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
            assert_eq!(parse_cli(&[verb.into(),"--id".into(),"app-1".into()]).unwrap(),Cli::Interactive(action));
            assert!(parse_cli(&[verb.into()]).is_err());assert!(Action::new(kind,Some("../bad".into())).is_err());
        }
    }
    #[test]
    fn cli_contract() {
        let parse = |s: &[&str]| parse_cli(&s.iter().map(|x| x.to_string()).collect::<Vec<_>>());
        assert_eq!(parse(&["list","--json"]).unwrap(), Cli::Read("list"));
        assert_eq!(parse(&["check","--favorites","--json"]).unwrap(),Cli::Check(CheckScope::Favorites));
        assert_eq!(parse(&["check","--id","x"]).unwrap(),Cli::Check(CheckScope::Id("x".into())));
        assert!(parse(&["check"]).is_err());
        assert!(parse(&["check","--all","--favorites"]).is_err());
        assert_eq!(parse(&["managers","--json"]).unwrap(), Cli::Managers);
        assert_eq!(parse(&["history","--json"]).unwrap(), Cli::History(None));
        assert_eq!(parse(&["local-inventory","--json"]).unwrap(), Cli::LocalInventory);
        assert!(parse(&["local-inventory","--id","a"]).is_err());
        assert_eq!(parse(&["history","--id","app-1","--json"]).unwrap(), Cli::History(Some("app-1".into())));
        assert!(parse(&["history","--id","../other"]).is_err());
        assert!(parse(&["history","--json","--json"]).is_err());
        assert!(parse(&["managers","--install"]).is_err());
        assert_eq!(parse(&["review","--all"]).unwrap(), Cli::Interactive(Action::new(Kind::Review,None).unwrap()));
        assert!(parse(&["launch"]).is_err());
        for command in ["update","rollback","open-folder","release-history","install-tracked","uninstall","repair"]{
            let Cli::Interactive(action)=parse(&[command,"--id","app-1"]).unwrap()else{panic!("expected interactive action");};
            assert_eq!(parse_uri(&action.to_uri()).unwrap(),action);
            assert!(parse(&[command,"--all"]).is_err());
        }
        let native=Action::new(Kind::NativeInstall,Some("app-1".into())).unwrap();assert_eq!(parse_uri(&native.to_uri()).unwrap(),native);
        assert_eq!(parse(&["native-update","--id","app-1"]).unwrap(),Cli::Interactive(Action::new(Kind::NativeUpdate,Some("app-1".into())).unwrap()));
        assert!(parse(&["native-uninstall","--all"]).is_err());
        assert!(parse(&["native-track",r#"{"manager":"winget","id":"--help","source":"winget","scope":"user"}"#]).is_err());
        assert!(parse(&["native-track",r#"{"manager":"winget","id":"Vendor.App","source":"winget","scope":"user","token":"secret"}"#]).is_err());
        let track=Action::new(Kind::NativeTrack,Some(r#"{"manager":"winget","id":"Vendor.App","source":"winget","scope":"user"}"#.into())).unwrap();assert_eq!(parse_uri(&track.to_uri()).unwrap(),track);
        assert!(parse(&["remove","--id","x","extra"]).is_err());
        assert_eq!(parse(&["search","тест с пробелами"]).unwrap(), Cli::Interactive(Action::new(Kind::Search,Some("тест с пробелами".into())).unwrap()));
    }
}
