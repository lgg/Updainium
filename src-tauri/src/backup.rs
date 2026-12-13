use std::{fs,io::{Read,Write},path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering}};
use tauri::Manager;
use tauri_plugin_dialog::DialogExt;

pub const MAX_BACKUP_BYTES: usize = 5 * 1024 * 1024;

pub fn validate_backup_size(content: &str) -> Result<(), String> {
    if content.len() > MAX_BACKUP_BYTES {
        return Err("Backup exceeds the 5 MB limit.".into());
    }
    Ok(())
}

use serde_json::Value;

fn fields(value:&Value,allowed:&[&str])->Result<(),String>{
    if value.as_object().is_some_and(|row|row.keys().all(|key|allowed.contains(&key.as_str()))){Ok(())}
    else{Err("Unexpected nonportable backup field.".into())}
}
fn portable_labels(value:&Value,limit:usize)->bool{
    let mut seen=std::collections::HashSet::new();
    value.as_array().is_some_and(|items|items.len()<=limit&&items.iter().all(|item|{
        item.as_str().is_some_and(|label|!label.is_empty()&&label.encode_utf16().count()<=64&&
            !label.chars().any(char::is_control)&&
            label.trim_matches(|c:char|c.is_whitespace()||c=='\u{feff}')==label&&
            seen.insert(label.to_lowercase()))
    }))
}
fn portable_label_map(value:&Value,ids:&std::collections::HashSet<&str>,categories:Option<&Value>)->bool{
    value.as_object().is_some_and(|items|items.iter().all(|(id,labels)|{
        ids.contains(id.as_str())&&portable_labels(labels,30)&&categories.is_none_or(|allowed|{
            labels.as_array().is_some_and(|rows|rows.iter().all(|label|allowed.as_array().is_some_and(|names|names.contains(label))))
        })
    }))
}
fn check_preferences(value:&Value,ids:&std::collections::HashSet<&str>)->Result<(),String>{
    fields(value,&["sharedCatalogs","favorites","pinned","libraryOrganization","applicationView","sort","updateChecks","releaseNotes"])?;
    for key in ["favorites","pinned"]{
        if let Some(value)=value.get(key){
            let mut seen=std::collections::HashSet::new();
            if !value.as_array().is_some_and(|rows|rows.iter().all(|v|v.as_str().is_some_and(|id|ids.contains(id)&&seen.insert(id)))){return Err("Invalid or orphaned portable library IDs.".into());}
        }
    }
    if let Some(org)=value.get("libraryOrganization"){
        fields(org,&["categories","assignments","tags"])?;
        if !portable_labels(&org["categories"],100)||!portable_label_map(&org["assignments"],ids,Some(&org["categories"]))||!portable_label_map(&org["tags"],ids,None){return Err("Invalid portable organization.".into());}
    }
    if let Some(view)=value.get("applicationView"){if !matches!(view.as_str(),Some("all"|"ignored")){return Err("Invalid library view.".into());}}
    if let Some(sort)=value.get("sort"){
        fields(sort,&["sortBy","sortDirection"])?;
        if !matches!(sort["sortBy"].as_str(),Some("name"|"author"|"lastUpdated"|"updateStatus"|"pinned"|"favorites"|"provider"))||!matches!(sort["sortDirection"].as_str(),Some("asc"|"desc")){return Err("Invalid portable sorting.".into());}
    }
    if let Some(notes)=value.get("releaseNotes"){
        fields(notes,&["language"])?;
        let languages:Vec<String>=serde_json::from_str(include_str!("../../src/lib/releaseNotesLanguages.json")).map_err(|_|"Invalid compiled release notes language contract.")?;
        if !notes["language"].as_str().is_some_and(|language|languages.iter().any(|entry|entry==language)){
            return Err("Invalid portable release notes language.".into());
        }
    }
    if let Some(checks)=value.get("updateChecks"){
        fields(checks,&["interval","apps"])?;
        let interval=|v:&Value|matches!(v.as_str(),Some("disabled"|"hourly"|"daily"|"weekly"|"monthly"));
        if checks.get("interval").is_some_and(|v|!interval(v)){return Err("Invalid portable check interval.".into());}
        if let Some(apps)=checks.get("apps"){
            for (id,app) in apps.as_object().ok_or("Invalid portable app intervals.")?{
                fields(app,&["interval"])?;
                if !ids.contains(id.as_str())||!interval(&app["interval"]){return Err("Invalid portable app interval.".into());}
            }
        }
    }
    if let Some(catalogs)=value.get("sharedCatalogs"){
        let rows=catalogs.as_array().filter(|rows|rows.len()<=16).ok_or("Invalid portable subscriptions.")?;
        for row in rows{
            fields(row,&["location","intervalHours","paused","catalogId"])?;
            if row.get("catalogId").is_some_and(|v|!v.as_str().is_some_and(|s|!s.is_empty()&&s.len()<=80&&s.as_bytes()[0].is_ascii_alphanumeric()&&s.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))&&!matches!(s,"__proto__"|"constructor"|"prototype"))){return Err("Invalid portable catalog ID.".into());}
            let location=&row["location"];fields(location,&["kind","url"])?;
            let url=crate::shared_catalog::public_url(location["url"].as_str().ok_or("Invalid public subscription URL.")?)?;
            if location["kind"]!="public"||row["paused"]!=true||!row["intervalHours"].as_u64().is_some_and(|v|(1..=720).contains(&v))||
                url.scheme()!="https"||url.host_str().is_none()||!url.username().is_empty()||url.password().is_some()||url.query().is_some()||url.fragment().is_some()||url.port().is_some(){
                return Err("Only paused public subscriptions may be exported.".into());
            }
        }
    }
    Ok(())
}
/// Outbound v2 only. Legacy imports remain separately validated by the frontend.
/// Serialize the inspected value, never the original untrusted JSON bytes:
/// duplicate keys cannot smuggle an overwritten field into a file or Gist.
pub(crate) fn outbound_backup(content:&str)->Result<String,String>{
    validate_backup_size(content)?;
    let root:Value=serde_json::from_str(content).map_err(|_|"Invalid backup JSON.")?;
    fields(&root,&["format","version","exportedAt","settings","sources"])?;
    if root["format"]!="updainium-backup"||root["version"]!=2||!root["exportedAt"].is_string(){return Err("Expected a portable version 2 backup.".into());}
    let settings=&root["settings"];
    fields(settings,&["appearance","backgroundEnabled","startOnLogin","portableRollbackRetention","portableRollbackBudgetGiB","plugins"])?;
    if settings["backgroundEnabled"]!=false||settings["startOnLogin"]!=false{return Err("Device execution permissions cannot be exported.".into());}
    for (key,max) in [("portableRollbackRetention",5),("portableRollbackBudgetGiB",128)]{
        if settings.get(key).is_some_and(|v|!v.as_u64().is_some_and(|n|(1..=max).contains(&n))){return Err("Invalid portable retention preference.".into());}
    }
    if let Some(appearance)=settings.get("appearance"){
        let value:crate::appearance::Appearance=serde_json::from_value(appearance.clone()).map_err(|_|"Invalid portable appearance.")?;
        value.validate()?;
    }
    let classification:Value=serde_json::from_str(include_str!("../../src/lib/inventoryContract.json")).map_err(|_|"Invalid compiled inventory contract.")?;
    let sources=root["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid backup catalog.")?;
    let mut ids=std::collections::HashSet::new();
    let mut urls=std::collections::HashSet::new();
    for row in sources{
        fields(row,&["id","repo","url","privateProvider","privateCatalogOrigin","packageIdentity","trackingOnly","installationOrigin","updateAuthority","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","skippedVersion","skippedVersions","pinnedVersion","ignoredUntil","ignoreIndefinitely"])?;
        let id=row["id"].as_str().filter(|id|crate::external::valid_id(id)).ok_or("Invalid backup source ID.")?;
        if !ids.insert(id)||!row["repo"].as_str().is_some_and(|v|!v.trim().is_empty()){return Err("Invalid or duplicate backup source.".into());}
        let url=row["url"].as_str().ok_or("Invalid backup source URL.")?;
        let key=if let Some(identity)=row.get("packageIdentity"){
            fields(identity,&["manager","id","source","scope","variant"])?;
            if !crate::package_managers::valid_catalog_binding(row){return Err("Invalid native backup identity.".into());}
            crate::package_managers::catalog_identity_key(identity).ok_or("Invalid native backup identity.")?
        }else{
            let authority=url.get(..8).filter(|prefix|prefix.eq_ignore_ascii_case("https://")).and_then(|_|url.get(8..)).and_then(|rest|rest.split('/').next());
            if authority.is_none_or(|value|value.is_empty()||value.contains('@'))||url.trim()!=url||
                url.chars().any(|c|c=='\u{feff}'||c==' '||c=='\\'||c=='?'||c=='#'){
                return Err("Invalid portable repository URL.".into());
            }
            let parsed=crate::external::repository_url(url)?;
            let key=parsed.as_str().strip_suffix('/').unwrap_or(parsed.as_str());
            if parsed.host_str()==Some("github.com"){key.to_lowercase()}else{key.to_owned()}
        };
        if !urls.insert(key){return Err("Duplicate portable backup source identity.".into());}
        for key in ["privateProvider","installationOrigin","updateAuthority","assetExtension","assetArchitecture","assetPattern","assetPatternMode","updateChannel","releaseTagPattern","versionExtractionPattern","versionExtractionSource","skippedVersion","pinnedVersion","ignoredUntil"]{
            if row.get(key).is_some_and(|v|!v.is_string()){return Err("Invalid portable source field.".into());}
        }
        for (key,choices) in [("assetArchitecture",&["auto","x86_64","aarch64","x86","arm"][..]),("assetPatternMode",&["exact","regex"][..]),("updateChannel",&["stable","pre-release","beta","alpha","nightly","custom"][..]),("versionExtractionSource",&["tag","asset"][..])]{
            if row.get(key).is_some_and(|v|!v.as_str().is_some_and(|s|choices.contains(&s))){return Err("Invalid portable release preference.".into());}
        }
        for (field,section) in [("installationOrigin","origins"),("updateAuthority","authorities")]{
            if row.get(field).is_some_and(|v|!v.as_str().is_some_and(|key|classification[section].as_object().is_some_and(|entries|entries.contains_key(key)))){
                return Err("Invalid portable inventory classification.".into());
            }
        }
        let bounded_pattern=|value:&Value,max:usize|value.as_str().is_some_and(|s|s.len()<=max&&!s.chars().any(char::is_control));
        for key in ["releaseTagPattern","versionExtractionPattern"]{
            if row.get(key).is_some_and(|v|!bounded_pattern(v,256)){return Err("Portable release pattern exceeds its bounds.".into());}
        }
        if row.get("assetPattern").is_some_and(|v|!bounded_pattern(v,if row["assetPatternMode"]=="exact"{1024}else{256})){
            return Err("Portable filename pattern exceeds its bounds.".into());
        }
        if row["updateChannel"]=="custom"&&!row["releaseTagPattern"].as_str().is_some_and(|s|!s.trim_matches(|c:char|c.is_whitespace()||c=='\u{feff}').is_empty()){
            return Err("Custom release channel requires a nonempty pattern.".into());
        }
        for key in ["trackingOnly","ignoreIndefinitely"]{if row.get(key).is_some_and(|v|!v.is_boolean()){return Err("Invalid portable source flag.".into());}}
        let valid_tag=|value:&Value|value.as_str().is_some_and(|s|!s.trim().is_empty()&&s.len()<=1024&&!s.chars().any(char::is_control));
        for key in ["pinnedVersion","skippedVersion"]{
            if row.get(key).is_some_and(|v|!(key=="skippedVersion"&&v.as_str()==Some(""))&&!valid_tag(v)){return Err("Invalid portable version identity.".into());}
        }
        if let Some(value)=row.get("skippedVersions"){
            let mut seen=std::collections::HashSet::new();
            if !value.as_array().is_some_and(|rows|rows.len()<=1000&&rows.iter().all(|v|valid_tag(v)&&seen.insert(v.as_str().unwrap()))){return Err("Invalid portable skipped versions.".into());}
        }
        if row.get("ignoredUntil").is_some_and(|v|v.as_str().is_none_or(|s|!s.is_empty()&&crate::version_semantics::timestamp_ms(s).is_none())){return Err("Invalid portable ignore deadline.".into());}
        if row.get("privateCatalogOrigin").is_some_and(|value|value.as_bool()!=Some(true)){return Err("Invalid private catalog provenance.".into());}
        if let Some(provider)=row.get("privateProvider"){
            let provider=serde_json::from_value::<crate::private_provider::Provider>(provider.clone()).map_err(|_|"Invalid private provider.")?;
            crate::private_provider::Scope::from_access(&crate::private_provider::PrivateAccess{provider,repository_url:url.to_owned()})?;
        }
    }
    if let Some(plugins)=settings.get("plugins"){check_preferences(plugins,&ids)?;}
    let output=serde_json::to_string_pretty(&root).map_err(|_|"Could not encode portable backup.")?;
    validate_backup_size(&output)?;
    Ok(output)
}

static NEXT:AtomicU64=AtomicU64::new(0);

fn protected_directory(path:&Path)->Result<Option<PathBuf>,String>{
    match fs::canonicalize(path){
        Ok(path)=>Ok(Some(path)),
        Err(error) if error.kind()==std::io::ErrorKind::NotFound=>Ok(None),
        Err(error)=>Err(format!("Cannot inspect application storage: {error}")),
    }
}

fn export_destination(selected:&Path,protected:&[&Path])->Result<PathBuf,String>{
    let name=selected.file_name().ok_or("Select a JSON backup filename.")?;
    if selected.extension().and_then(|v|v.to_str()).is_none_or(|v|!v.eq_ignore_ascii_case("json")){
        return Err("Select a .json backup filename.".into());
    }
    #[cfg(windows)]
    if name.to_string_lossy().contains(':'){return Err("Alternate streams are not backup destinations.".into());}
    let parent=fs::canonicalize(selected.parent().ok_or("Missing backup directory.")?).map_err(|e|e.to_string())?;
    if !parent.is_dir(){return Err("Backup destination is not a directory.".into());}
    for path in protected{
        if protected_directory(path)?.is_some_and(|directory|parent.starts_with(directory)){
            return Err("Choose a backup destination outside Updainium's live configuration and cache directories.".into());
        }
    }
    Ok(parent.join(name))
}

fn destination_state(path:&Path)->Result<Option<fs::Metadata>,String>{
    let meta=match fs::symlink_metadata(path){
        Ok(meta)=>meta,
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(e)=>return Err(e.to_string()),
    };
    if !meta.is_file()||meta.file_type().is_symlink(){return Err("Backup destination must be an ordinary file.".into());}
    #[cfg(unix)] {
        use std::os::unix::fs::MetadataExt;
        if meta.nlink()!=1{return Err("Linked backup destinations are not supported.".into());}
    }
    #[cfg(windows)] {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()&0x400!=0{return Err("Linked backup destinations are not supported.".into());}
    }
    Ok(Some(meta))
}

fn same_destination(before:Option<&fs::Metadata>,after:Option<&fs::Metadata>)->bool{
    match (before,after){
        (None,None)=>true,
        (Some(a),Some(b))=>{
            if a.len()!=b.len()||a.modified().ok().zip(b.modified().ok()).is_none_or(|(a,b)|a!=b){return false;}
            #[cfg(unix)] {
                use std::os::unix::fs::MetadataExt;
                if a.dev()!=b.dev()||a.ino()!=b.ino()||a.ctime()!=b.ctime()||a.ctime_nsec()!=b.ctime_nsec(){return false;}
            }
            #[cfg(windows)] {
                use std::os::windows::fs::MetadataExt;
                if a.creation_time()!=b.creation_time()||a.last_write_time()!=b.last_write_time()||a.file_attributes()!=b.file_attributes(){return false;}
            }
            true
        },
        _=>false,
    }
}

/// Keep the old export intact until a complete new file has been flushed.
/// The selected destination is rechecked, not locked against arbitrary editors.
fn write_export(selected:&Path,content:&str,protected:&[&Path])->Result<(),String>{
    validate_backup_size(content)?;
    let path=export_destination(selected,protected)?;
    let before=destination_state(&path)?;
    let parent=path.parent().ok_or("Missing backup directory.")?;
    let temporary=parent.join(format!(".updainium-backup-{}-{}-{}.tmp",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&temporary).map_err(|e|e.to_string())?;
    let mut published=false;
    let result=(||->Result<(),String>{
        file.write_all(content.as_bytes()).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;
        drop(file);
        if export_destination(selected,protected)?!=path||!same_destination(before.as_ref(),destination_state(&path)?.as_ref()){
            return Err("Backup destination changed during export; choose it again.".into());
        }
        if before.is_none(){crate::external_store::publish_new_file(&temporary,&path)}
        else{crate::external_store::replace_file(&temporary,&path)}
            .map_err(|e|format!("Backup publication failed: {e}"))?;
        published=true;
        #[cfg(unix)]
        fs::File::open(parent).and_then(|directory|directory.sync_all()).map_err(|e|format!("Backup was saved but directory durability could not be confirmed: {e}"))?;
        Ok(())
    })();
    if result.is_err()&&!published{let _=fs::remove_file(&temporary);}
    result
}

fn read_import(path:&Path)->Result<String,String>{
    let mut file=crate::open_regular_file(path)?;
    let before=file.metadata().map_err(|e|e.to_string())?;
    if before.len()>MAX_BACKUP_BYTES as u64{return Err("Backup exceeds the 5 MB limit.".into());}
    let mut content=String::new();
    (&mut file).take((MAX_BACKUP_BYTES+1) as u64).read_to_string(&mut content).map_err(|e|e.to_string())?;
    validate_backup_size(&content)?;
    let after=file.metadata().map_err(|e|e.to_string())?;
    if content.len() as u64!=before.len()||!same_destination(Some(&before),Some(&after)){
        return Err("Backup changed while being read; select it again.".into());
    }
    Ok(content)
}

#[tauri::command]
pub async fn export_settings_file(app: tauri::AppHandle, content: String) -> Result<bool, String> {
    let content=outbound_backup(&content)?;
    tauri::async_runtime::spawn_blocking(move || {
        let _admission=crate::admit_gui_mutation(&app)?;
        let selected = app
            .dialog()
            .file()
            .add_filter("JSON backup", &["json"])
            .set_file_name("updainium-settings.json")
            .blocking_save_file();
        let Some(selected) = selected else {
            return Ok(false);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        write_export(&path,&content,&[&config,&cache])?;
        Ok(true)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn export_catalog_file(app:tauri::AppHandle,content:String)->Result<bool,String>{
    if content.len()>512*1024{return Err("Catalog exceeds 512 KiB.".into());}
    let parsed:serde_json::Value=serde_json::from_str(&content).map_err(|_|"Invalid catalog JSON".to_owned())?;
    if parsed.get("format").and_then(|v|v.as_str())!=Some("updainium-catalog")||parsed.get("version").and_then(|v|v.as_u64())!=Some(1){return Err("Unsupported catalog format".into());}
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=crate::admit_gui_mutation(&app)?;
        let selected=app.dialog().file().add_filter("JSON catalog",&["json"]).set_file_name("updainium-catalog.json").blocking_save_file();
        let Some(selected)=selected else{return Ok(false);};
        let path=selected.into_path().map_err(|e|e.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        write_export(&path,&content,&[&config,&cache])?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
pub async fn import_settings_file(app: tauri::AppHandle) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let selected = app
            .dialog()
            .file()
            .add_filter("JSON backup", &["json"])
            .blocking_pick_file();
        let Some(selected) = selected else {
            return Ok(None);
        };
        let path = selected.into_path().map_err(|error| error.to_string())?;
        Ok(Some(read_import(&path)?))
    })
    .await
    .map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests{
    use super::*;
    struct Fixture(PathBuf);
    impl Drop for Fixture{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn fixture()->Fixture{
        let root=std::env::temp_dir().join(format!("updainium-backup-test-{}-{}-{}",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();Fixture(root)
    }
    #[test]fn outbound_backup_rejects_nonportable_fields_at_every_level(){
        use serde_json::json;
        let base=json!({"format":"updainium-backup","version":2,"exportedAt":"2026-12-12","settings":{"backgroundEnabled":false,"startOnLogin":false},"sources":[{"id":"app","repo":"owner/app","url":"https://github.com/owner/app"}]});
        assert!(outbound_backup(&base.to_string()).is_ok());
        let mut bad=base.clone();bad["sources"][0]["launchEnvironment"]=json!("SECRET=x");assert!(outbound_backup(&bad.to_string()).is_err());
        let mut bad=base.clone();bad["settings"]["plugins"]=json!({"gistSync":{"token":"secret"}});assert!(outbound_backup(&bad.to_string()).is_err());
        let mut bad=base.clone();bad["settings"]["plugins"]=json!({"updateChecks":{"apps":{"app":{"interval":"daily","token":"secret"}}}});assert!(outbound_backup(&bad.to_string()).is_err());
        let mut bad=base.clone();bad["settings"]["plugins"]=json!({"sharedCatalogs":[{"location":{"kind":"github","repo":"private/app"},"intervalHours":24,"paused":true}]});assert!(outbound_backup(&bad.to_string()).is_err());
        let mut bad=base.clone();bad["settings"]["appearance"]=json!({"themes":{},"init":"script"});assert!(outbound_backup(&bad.to_string()).is_err());
        let mut bad=base.clone();bad["sources"][0]["url"]=json!("https://user:secret@github.com/owner/app");assert!(outbound_backup(&bad.to_string()).is_err());
        let mut native=base.clone();native["sources"][0]=json!({"id":"app","repo":"flatpak/org.example.App","url":"pkg://flatpak/org.example.App?source=flathub&scope=user&variant=x86_64%2Fstable","packageIdentity":{"manager":"flatpak","id":"org.example.App","source":"flathub","scope":"user","variant":"x86_64/stable"}});
        assert!(outbound_backup(&native.to_string()).is_ok());
        native["sources"][0]["url"]=json!("pkg://flatpak/org.example.App?source=private&scope=user&variant=x86_64%2Fstable");
        assert!(outbound_backup(&native.to_string()).is_err());
        let mut bad=base.clone();bad["sources"][0]["privateProvider"]=json!("github");bad["sources"][0]["url"]=json!("https://example.com/owner/app");
        assert!(outbound_backup(&bad.to_string()).is_err());
        for url in ["https://github.com/owner/a\tb".to_owned()," https://github.com/owner/app".to_owned(),"https://github.com/owner/app\u{0085}".to_owned(),format!("https://github.com/owner/{}","a".repeat(4096)),format!("https://github.com/owner/{}","é".repeat(2048))]{
            let mut bad=base.clone();bad["sources"][0]["url"]=json!(url);assert!(outbound_backup(&bad.to_string()).is_err());
        }
        for url in ["https://github.com/owner/app?","https://github.com/owner/app#","https://github.com/owner\\app","https:github.com/owner/app","https:///github.com/owner/app","https://@github.com/owner/app","https://github.com/owner/app name"]{
            let mut bad=base.clone();bad["sources"][0]["url"]=json!(url);assert!(outbound_backup(&bad.to_string()).is_err(),"{url}");
        }
        let mut dup=base.clone();dup["sources"].as_array_mut().unwrap().push(json!({"id":"other","repo":"Owner/App","url":"https://github.com/Owner/App/"}));
        assert!(outbound_backup(&dup.to_string()).is_err());
        let mut dup=base.clone();dup["sources"]=json!([
            {"id":"a","repo":"winget/Vendor.App","url":"pkg://winget/Vendor.App?source=winget&scope=user","packageIdentity":{"manager":"winget","id":"Vendor.App","source":"winget","scope":"user"}},
            {"id":"b","repo":"winget/vendor.app","url":"pkg://winget/vendor.app?source=winget&scope=user","packageIdentity":{"manager":"winget","id":"vendor.app","source":"winget","scope":"user"}}
        ]);
        assert!(outbound_backup(&dup.to_string()).is_err());
        dup["sources"][1]["packageIdentity"]["scope"]=json!("machine");dup["sources"][1]["url"]=json!("pkg://winget/vendor.app?source=winget&scope=machine");
        assert!(outbound_backup(&dup.to_string()).is_ok());
        for (key,value) in [("assetArchitecture",json!("unknown")),("assetPatternMode",json!("broken")),("updateChannel",json!("invalid")),("versionExtractionSource",json!("other")),("pinnedVersion",json!("")),("skippedVersions",json!(["v1","v1"])),("ignoredUntil",json!("not a date"))]{
            let mut bad=base.clone();bad["sources"][0][key]=value;assert!(outbound_backup(&bad.to_string()).is_err(),"{key}");
        }
        for (key,value) in [("installationOrigin",json!("invented")),("updateAuthority",json!("constructor")),("assetPattern",json!("a".repeat(257))),("releaseTagPattern",json!("é".repeat(129))),("versionExtractionPattern",json!("a\nb")),("updateChannel",json!("custom"))]{
            let mut bad=base.clone();bad["sources"][0][key]=value;assert!(outbound_backup(&bad.to_string()).is_err(),"{key}");
        }
        let mut valid=base.clone();valid["sources"][0]["installationOrigin"]=json!("manual");valid["sources"][0]["updateAuthority"]=json!("vendor");
        valid["settings"]["plugins"]=json!({"favorites":["app"],"libraryOrganization":{"categories":["Tools"],"assignments":{"app":["Tools"]},"tags":{"app":["local"]}},"updateChecks":{"apps":{"app":{"interval":"daily"}}}});
        assert!(outbound_backup(&valid.to_string()).is_ok());
        valid["settings"]["plugins"]["libraryOrganization"]["tags"]["app"]=json!(["Инструменты","😀".repeat(32)]);
        assert!(outbound_backup(&valid.to_string()).is_ok());
        valid["settings"]["plugins"]["releaseNotes"]=json!({"language":"zh-CN"});
        assert!(outbound_backup(&valid.to_string()).is_ok());
        for prefs in [
            json!({"releaseNotes":{"language":"ru","enabled":true}}),json!({"releaseNotes":{"language":"unknown"}}),json!({"releaseNotes":{"language":"ru","token":"synthetic"}}),json!({"releaseNotes":{}}),
            json!({"favorites":["app","app"]}),json!({"pinned":["missing"]}),
            json!({"libraryOrganization":{"categories":[],"assignments":{"missing":[]},"tags":{}}}),
            json!({"libraryOrganization":{"categories":["Tools","tools"],"assignments":{},"tags":{}}}),
            json!({"libraryOrganization":{"categories":["Tools"],"assignments":{"app":["Other"]},"tags":{}}}),
            json!({"libraryOrganization":{"categories":[],"assignments":{},"tags":{"app":["bad\nlabel"]}}}),
            json!({"libraryOrganization":{"categories":[],"assignments":{},"tags":{"app":[" padded "]}}}),
            json!({"libraryOrganization":{"categories":[],"assignments":{},"tags":{"app":["😀".repeat(33)]}}}),
            json!({"libraryOrganization":{"categories":(0..101).map(|i|format!("category{i}")).collect::<Vec<_>>(),"assignments":{},"tags":{}}}),
            json!({"libraryOrganization":{"categories":[],"assignments":{},"tags":{"app":(0..31).map(|i|format!("tag{i}")).collect::<Vec<_>>()}}}),
            json!({"updateChecks":{"apps":{"missing":{"interval":"daily"}}}})
        ]{let mut bad=base.clone();bad["settings"]["plugins"]=prefs;assert!(outbound_backup(&bad.to_string()).is_err());}
        let duplicate=base.to_string().replace("\"repo\":\"owner/app\"","\"repo\":\"SHOULD-NOT-LEAK\",\"repo\":\"owner/app\"");
        let projected=outbound_backup(&duplicate).unwrap();assert!(!projected.contains("SHOULD-NOT-LEAK"));
    }
    #[test]fn new_backup_publication_never_replaces_a_late_destination(){
        let root=fixture();
        let temp=root.0.join("staged.json");let dest=root.0.join("chosen.json");
        fs::write(&temp,b"new backup").unwrap();fs::write(&dest,b"appeared during export").unwrap();
        assert!(crate::external_store::publish_new_file(&temp,&dest).is_err());
        assert_eq!(fs::read(&temp).unwrap(),b"new backup");assert_eq!(fs::read(&dest).unwrap(),b"appeared during export");
        fs::remove_file(&dest).unwrap();
        crate::external_store::publish_new_file(&temp,&dest).unwrap();
        assert!(!temp.exists());assert_eq!(fs::read(&dest).unwrap(),b"new backup");
    }
    #[test]fn atomic_backup_preserves_previous_export_and_protects_live_storage(){
        let root=fixture();
        let config=root.0.join("config");let cache=root.0.join("cache");
        fs::create_dir(&config).unwrap();fs::create_dir(&cache).unwrap();
        let live=config.join("settings.json");fs::write(&live,b"live").unwrap();
        let file=root.0.join("export.json");
        write_export(&file,"first",&[&config,&cache]).unwrap();
        assert_eq!(read_import(&file).unwrap(),"first");
        assert!(write_export(&file,&"x".repeat(MAX_BACKUP_BYTES+1),&[&config,&cache]).is_err());
        assert_eq!(read_import(&file).unwrap(),"first");
        write_export(&file,"second",&[&config,&cache]).unwrap();
        assert_eq!(read_import(&file).unwrap(),"second");
        assert!(write_export(&live,"other",&[&config,&cache]).is_err());
        assert!(write_export(&cache.join("backup.json"),"other",&[&config,&cache]).is_err());
        assert_eq!(fs::read(&live).unwrap(),b"live");
        assert!(write_export(&root.0.join("not-json.txt"),"other",&[]).is_err());
        assert!(read_import(&config).is_err());
        assert!(fs::read_dir(&root.0).unwrap().all(|entry|!entry.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
    }
    #[cfg(unix)]
    #[test]fn linked_files_and_protected_parent_aliases_are_refused(){
        let root=fixture();
        let config=root.0.join("config");fs::create_dir(&config).unwrap();
        let live=config.join("settings.json");fs::write(&live,b"live").unwrap();
        let alias=root.0.join("alias.json");std::os::unix::fs::symlink(&live,&alias).unwrap();
        assert!(read_import(&alias).is_err());
        assert!(write_export(&alias,"other",&[]).is_err());
        let hard=root.0.join("hard.json");fs::hard_link(&live,&hard).unwrap();
        assert!(write_export(&hard,"other",&[]).is_err());
        assert_eq!(fs::read(&live).unwrap(),b"live");
        let parent=root.0.join("parent");std::os::unix::fs::symlink(&config,&parent).unwrap();
        assert!(write_export(&parent.join("settings.json"),"other",&[&config]).is_err());
        assert_eq!(fs::read(&live).unwrap(),b"live");
    }
}
