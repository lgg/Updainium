use serde::{Deserialize,Serialize};
use std::{collections::{BTreeMap,BTreeSet},fs,io::{Read,Write},path::{Path,PathBuf},sync::atomic::{AtomicU64,Ordering}};
use tauri::Manager;
const CSS_LIMIT:usize=128*1024;
const TOTAL_LIMIT:usize=1024*1024;
const MAX_THEMES:usize=32;
const MAX_THEME_ENTRIES:usize=1024;
static NEXT:AtomicU64=AtomicU64::new(0);

#[derive(Debug,Default,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub struct Appearance {
    #[serde(skip_serializing_if="Option::is_none")]
    theme:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    custom_css:Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    keymap:Option<BTreeMap<String,String>>,
    themes:BTreeMap<String,String>,
    #[serde(skip_serializing_if="Option::is_none")]
    locale:Option<String>,
}
fn locale_valid(locale:&str)->bool{
    let mut parts=locale.split(['-','_']);
    let Some(language)=parts.next()else{return false;};
    (2..=3).contains(&language.len())&&language.bytes().all(|b|b.is_ascii_lowercase())&&{
        let rest:Vec<_>=parts.collect();rest.len()<=2&&rest.iter().all(|part|(2..=8).contains(&part.len())&&part.bytes().all(|b|b.is_ascii_alphanumeric()))
    }
}
pub(crate) fn name_valid(name:&str)->bool{
    name.len()>=5&&name.len()<=124&&name.as_bytes()[0].is_ascii_alphanumeric()&&name.to_ascii_lowercase().ends_with(".css")&&!name.contains("..")&&!name.to_ascii_lowercase().ends_with(" .css")&&name.bytes().all(|b|b.is_ascii_alphanumeric()||b"._ -".contains(&b))&&
    !matches!(name.split(['.',' ']).next().unwrap_or("").to_ascii_uppercase().as_str(),"CON"|"PRN"|"AUX"|"NUL"|"COM0"|"LPT0"|"COM1"|"COM2"|"COM3"|"COM4"|"COM5"|"COM6"|"COM7"|"COM8"|"COM9"|"LPT1"|"LPT2"|"LPT3"|"LPT4"|"LPT5"|"LPT6"|"LPT7"|"LPT8"|"LPT9")
}
pub(crate) fn css_valid(css:&str)->bool{
    if css.len()>CSS_LIMIT||css.chars().any(|c|c=='\\'||(c.is_control()&&!matches!(c,'\n'|'\r'|'\t'))){return false;}
    // The raw CSS (including comments) is retained in portable backups.
    static CREDENTIAL_MARKERS:std::sync::OnceLock<regex::Regex>=std::sync::OnceLock::new();
    if CREDENTIAL_MARKERS.get_or_init(||regex::Regex::new(r"(?i)(?:gh[pousr]_|github_pat_|Bearer\s|(?:^|[^A-Za-z0-9_-])(?:token|secret|password)\s*[:=])").expect("constant CSS credential marker pattern")).is_match(css){return false;}
    let mut compact=String::new();let mut rest=css;
    while let Some((before,after))=rest.split_once("/*"){
        compact.extend(before.chars().filter(|c|!c.is_whitespace()).flat_map(char::to_lowercase));
        let Some((_,tail))=after.split_once("*/")else{return false;};rest=tail;
    }
    compact.extend(rest.chars().filter(|c|!c.is_whitespace()).flat_map(char::to_lowercase));
    !["@","url(","image(","image-set(","cross-fade(","element(","src(","paint(","expression(","behavior:","-moz-binding","http:","https:","file:","data:","//"].iter().any(|needle|compact.contains(*needle))
}
fn key_valid(command:&str,binding:&str)->bool{
    if command.is_empty()||command.len()>128||!command.as_bytes()[0].is_ascii_alphanumeric()||!command.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||matches!(command,"__proto__"|"constructor"|"prototype"){return false;}
    if binding.is_empty(){return true;}
    if binding.encode_utf16().count()>128||binding.chars().any(|c|c.is_control()){return false;}
    let parts:Vec<_>=binding.split('+').map(str::trim).collect();
    if parts.is_empty()||parts.len()>5||parts.iter().any(|part|part.is_empty()){return false;}
    let last=parts[parts.len()-1].to_lowercase();
    let function_key=last.strip_prefix('f').and_then(|v|v.parse::<u8>().ok()).is_some_and(|v|(1..=24).contains(&v)&&last==format!("f{v}"));
    let named=matches!(last.as_str(),"space"|"plus"|"enter"|"tab"|"escape"|"backspace"|"delete"|"insert"|"home"|"end"|"pageup"|"pagedown"|"arrowup"|"arrowdown"|"arrowleft"|"arrowright"|"pause"|"printscreen"|"contextmenu"|"capslock"|"numlock"|"scrolllock"|"clear"|"help"|"select"|"execute"|"cancel"|"find"|"undo"|"redo"|"copy"|"cut"|"paste"|"audiovolumemute"|"audiovolumedown"|"audiovolumeup"|"mediaplaypause"|"mediaplay"|"mediapause"|"mediastop"|"mediatracknext"|"mediatrackprevious"|"browserback"|"browserforward"|"browserrefresh"|"browserstop"|"browsersearch"|"browserfavorites"|"browserhome");
    let single=last.chars().count()==1&&last.chars().all(|c|!c.is_whitespace()&&!c.is_control()&&c!='+'&&!matches!(c,'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'));
    if !named&&!function_key&&!single{return false;}
    let mut modifiers=BTreeSet::new();
    parts[..parts.len()-1].iter().all(|part|{
        let lower=part.to_ascii_lowercase();
        let normalized=if matches!(lower.as_str(),"cmd"|"command"){"meta"}else{lower.as_str()};
        matches!(normalized,"mod"|"meta"|"ctrl"|"alt"|"shift")&&modifiers.insert(normalized.to_owned())
    })
}
impl Appearance{
    pub(crate) fn validate(&self)->Result<(),String>{
        if self.locale.as_deref().is_some_and(|locale|!locale_valid(locale)){return Err("Invalid portable locale.".into());}
        if self.themes.len()>MAX_THEMES{return Err("Too many portable themes.".into());}
        let mut names=BTreeSet::new();let mut total=0;
        for (name,css) in &self.themes{
            if !name_valid(name)||!names.insert(name.to_ascii_lowercase())||!css_valid(css){return Err("Unsafe or invalid portable theme.".into());}
            if let Some(descriptor)=crate::theme_package::stored_descriptor(css)?{if crate::theme_package::filename(&descriptor)!=*name{return Err("Managed theme filename does not match its descriptor.".into());}}
            total+=css.len();
        }
        if total>TOTAL_LIMIT{return Err("Portable themes exceed the size limit.".into());}
        if self.theme.as_ref().is_some_and(|name|!name.is_empty()&&!self.themes.contains_key(name)){return Err("Active portable theme is missing.".into());}
        if self.custom_css.as_ref().is_some_and(|css|!css_valid(css)){return Err("Unsafe or invalid custom CSS.".into());}
        if self.keymap.as_ref().is_some_and(|keys|keys.len()>256||keys.iter().any(|(key,value)|!key_valid(key,value))){return Err("Invalid portable key bindings.".into());}
        Ok(())
    }
}
pub(crate) fn checked_dir(dir:&Path)->Result<(),String>{
    let meta=fs::symlink_metadata(dir).map_err(|e|e.to_string())?;
    if !meta.is_dir()||meta.file_type().is_symlink(){return Err("Appearance directory is not a regular directory.".into());}
    #[cfg(windows)]{
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes()&0x400!=0{return Err("Linked appearance directories are not supported.".into());}
    }
    Ok(())
}
fn read(path:&Path,limit:usize)->Result<Option<Vec<u8>>,String>{
    let meta=match fs::symlink_metadata(path){Ok(meta)=>meta,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Err(e)=>return Err(e.to_string())};
    if !meta.is_file()||meta.file_type().is_symlink()||meta.len()>limit as u64{return Err("Appearance file is unsafe or exceeds its size limit.".into());}
    let file=crate::open_regular_file(path)?;
    let length=file.metadata().map_err(|e|e.to_string())?.len();
    if length>limit as u64||length!=meta.len(){return Err("Appearance file changed or exceeds its size limit.".into());}
    let mut bytes=Vec::new();file.take(limit as u64+1).read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if bytes.len() as u64!=length{return Err("Appearance file changed while being read.".into());}
    Ok(Some(bytes))
}
pub(crate) fn read_text(path:&Path,limit:usize)->Result<Option<String>,String>{
    read(path,limit)?.map(|bytes|String::from_utf8(bytes).map_err(|_|"Appearance file is not UTF-8.".to_owned())).transpose()
}
fn snapshot(dir:&Path)->Result<Appearance,String>{
    checked_dir(dir)?;
    let mut out=Appearance{theme:Some(read_text(&dir.join("theme"),1024)?.unwrap_or_default().trim().to_owned()),custom_css:Some(read_text(&dir.join("styles.css"),CSS_LIMIT)?.unwrap_or_default()),keymap:Some(match read_text(&dir.join("keymap.json"),CSS_LIMIT)?{Some(text)=>serde_json::from_str(&text).map_err(|_|"Invalid local keymap.")?,None=>BTreeMap::new()}),..Default::default()};
    let themes=dir.join("themes");
    match fs::symlink_metadata(&themes){
        Ok(_)=>{checked_dir(&themes)?;let mut total=0;for (index,entry) in fs::read_dir(&themes).map_err(|e|e.to_string())?.enumerate(){
            if index>=MAX_THEME_ENTRIES{return Err("Appearance directory exceeds its entry limit.".into());}
            let entry=entry.map_err(|e|e.to_string())?;
            let Some(name)=entry.file_name().to_str().map(str::to_owned)else{continue;};
            if !name.to_ascii_lowercase().ends_with(".css"){continue;}
            if !name_valid(&name)||out.themes.len()>=MAX_THEMES{return Err("Invalid local theme name or too many themes.".into());}
            let css=read_text(&entry.path(),CSS_LIMIT)?.ok_or("Theme disappeared during backup.")?;total+=css.len();
            if total>TOTAL_LIMIT{return Err("Portable themes exceed the size limit.".into());}
            out.themes.insert(name,css);
        }},
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
        Err(e)=>return Err(e.to_string()),
    }
    out.validate()?;Ok(out)
}
#[tauri::command]
pub async fn read_appearance_files(app:tauri::AppHandle)->Result<Appearance,String>{
    let dir=app.path().app_config_dir().map_err(|e|e.to_string())?;
    tauri::async_runtime::spawn_blocking(move||{let _guard=crate::SETTINGS_TRANSACTION.lock().map_err(|_|"Appearance transaction unavailable.")?;if load_restore(&dir)?.is_some(){return Err("Appearance restore needs recovery before export.".into());}snapshot(&dir)}).await.map_err(|e|e.to_string())?
}
pub(crate) fn atomic(path:&Path,data:&[u8])->Result<(),String>{
    let dir=path.parent().ok_or("Invalid appearance destination.")?;checked_dir(dir)?;
    let tmp=dir.join(format!(".appearance-{}-{}.tmp",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let mut options=fs::OpenOptions::new();options.create_new(true).write(true);
    #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    let mut file=options.open(&tmp).map_err(|e|e.to_string())?;
    let result=file.write_all(data).and_then(|_|file.sync_all());
    drop(file);
    let result=result.and_then(|_|crate::external_store::replace_file(&tmp,path));
    if result.is_err(){let _=fs::remove_file(tmp);}
    result.map_err(|e|e.to_string())?;
    sync_dir(dir)
}
fn sync_dir(dir:&Path)->Result<(),String>{
    #[cfg(unix)] fs::File::open(dir).and_then(|f|f.sync_all()).map_err(|e|format!("Cannot confirm appearance directory durability: {e}"))?;
    #[cfg(not(unix))] let _=dir;
    Ok(())
}
const JOURNAL:&str="appearance-restore-pending.json";
const JOURNAL_LIMIT:usize=16*1024*1024;
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreFile{relative:String,old:Option<Vec<u8>>,new:Vec<u8>}
#[derive(Serialize,Deserialize)]
#[serde(deny_unknown_fields)]
struct RestoreJournal{schema:u8,old_revision:String,new_revision:String,files:Vec<RestoreFile>}
fn restore_path(dir:&Path,relative:&str)->Result<PathBuf,String>{
    checked_dir(dir)?;
    if matches!(relative,"styles.css"|"keymap.json"|"theme"){return Ok(dir.join(relative));}
    let name=relative.strip_prefix("themes/").filter(|v|name_valid(v)).ok_or("Invalid appearance journal file.")?;
    checked_dir(&dir.join("themes"))?;
    Ok(dir.join("themes").join(name))
}
fn valid_revision(value:&str)->bool{value.len()==64&&value.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())}
fn load_restore(dir:&Path)->Result<Option<(RestoreJournal,Vec<u8>)>,String>{
    let Some(raw)=read(&dir.join(JOURNAL),JOURNAL_LIMIT)?else{return Ok(None);};
    let journal:RestoreJournal=serde_json::from_slice(&raw).map_err(|_|"Appearance recovery journal is invalid; preserve it for review.")?;
    let mut names=BTreeSet::new();
    if journal.schema!=1||!(journal.old_revision=="missing"||valid_revision(&journal.old_revision))||!valid_revision(&journal.new_revision)||journal.files.len()>MAX_THEMES+3||
        journal.files.iter().any(|row|!names.insert(row.relative.to_ascii_lowercase())||row.new.len()>CSS_LIMIT||row.old.as_ref().is_some_and(|v|v.len()>CSS_LIMIT)||restore_path(dir,&row.relative).is_err()){
        return Err("Appearance recovery journal is invalid; preserve it for review.".into());
    }
    Ok(Some((journal,raw)))
}
fn retire_restore(dir:&Path,raw:&[u8])->Result<(),String>{
    if read(&dir.join(JOURNAL),JOURNAL_LIMIT)?.as_deref()!=Some(raw){return Err("Appearance recovery journal changed; review before continuing.".into());}
    fs::remove_file(dir.join(JOURNAL)).map_err(|e|e.to_string())?;
    sync_dir(dir)
}
/// Must be called under the device catalog writer lease before any new writer
/// operation. Unknown catalog revisions or third-party appearance edits leave
/// the journal intact, rather than guessing which files belong to the restore.
pub(crate) fn recover_pending(dir:&Path)->Result<(),String>{
    let Some((journal,raw))=load_restore(dir)?else{return Ok(());};
    let revision=crate::external_store::settings_revision(dir)?;
    let forward=revision==journal.new_revision&&journal.new_revision!=journal.old_revision;
    if !forward&&revision!=journal.old_revision{return Err("Catalog changed during interrupted appearance restore; manual review required.".into());}
    for row in &journal.files{
        let path=restore_path(dir,&row.relative)?;
        let current=read(&path,CSS_LIMIT)?;
        if current!=row.old&&current.as_ref()!=Some(&row.new){return Err("Appearance file changed outside the interrupted restore; manual review required.".into());}
    }
    for row in &journal.files{
        let path=restore_path(dir,&row.relative)?;
        let current=read(&path,CSS_LIMIT)?;
        let desired=if forward{Some(&row.new)}else{row.old.as_ref()};
        if current.as_ref()==desired{continue;}
        if current!=row.old&&current.as_ref()!=Some(&row.new){return Err("Appearance changed during recovery; manual review required.".into());}
        match desired{
            Some(bytes)=>atomic(&path,bytes)?,
            None=>{fs::remove_file(&path).map_err(|e|e.to_string())?;sync_dir(path.parent().ok_or("Invalid appearance path.")?)?;}
        }
    }
    crate::external_store::require_revision(dir,&revision)?;
    retire_restore(dir,&raw)
}
pub(crate) fn with_appearance_checked<T>(dir:&Path,appearance:Option<Appearance>,expected:&str,content:&str,commit:impl FnOnce()->Result<T,String>)->Result<T,String>{
    recover_pending(dir)?;
    crate::external_store::require_revision(dir,expected)?;
    with_appearance_inner(dir,appearance,Some((expected,crate::external_store::content_revision(content))),commit)
}
#[cfg(test)]
fn with_appearance<T>(dir:&Path,appearance:Option<Appearance>,commit:impl FnOnce()->Result<T,String>)->Result<T,String>{
    with_appearance_inner(dir,appearance,None,commit)
}
fn with_appearance_inner<T>(dir:&Path,appearance:Option<Appearance>,revision:Option<(&str,String)>,commit:impl FnOnce()->Result<T,String>)->Result<T,String>{
    let Some(appearance)=appearance else{return commit();};
    appearance.validate()?;
    fs::create_dir_all(dir).map_err(|e|e.to_string())?;checked_dir(dir)?;
    let theme_dir=dir.join("themes");
    if !appearance.themes.is_empty(){
        match fs::symlink_metadata(&theme_dir){
            Ok(_)=>checked_dir(&theme_dir)?,
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>fs::create_dir(&theme_dir).map_err(|e|e.to_string())?,
            Err(e)=>return Err(e.to_string()),
        }
    }
    if !appearance.themes.is_empty(){
        let mut existing=BTreeMap::new();
        for (index,entry) in fs::read_dir(&theme_dir).map_err(|e|e.to_string())?.enumerate(){
            if index>=MAX_THEME_ENTRIES{return Err("Appearance directory exceeds its entry limit.".into());}
            let entry=entry.map_err(|e|e.to_string())?;
            let name=entry.file_name();
            if let Some(name)=name.to_str(){
                if name.to_ascii_lowercase().ends_with(".css")&&existing.insert(name.to_ascii_lowercase(),name.to_owned()).is_some(){
                    return Err("Local theme names collide; resolve them before restoring.".into());
                }
            }
        }
        for name in appearance.themes.keys(){
            if let Some(local)=existing.get(&name.to_ascii_lowercase()){
                if local!=name{return Err("Imported theme name conflicts with an existing local theme.".into());}
            }else{
                match fs::symlink_metadata(theme_dir.join(name)){
                    Ok(_)=>return Err("Imported theme name resolves to an existing filesystem alias.".into()),
                    Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},
                    Err(e)=>return Err(e.to_string()),
                }
            }
        }
    }
    let mut files:Vec<(PathBuf,Vec<u8>)>=appearance.themes.into_iter().map(|(name,css)|(theme_dir.join(name),css.into_bytes())).collect();
    if let Some(css)=appearance.custom_css{files.push((dir.join("styles.css"),css.into_bytes()));}
    if let Some(keys)=appearance.keymap{files.push((dir.join("keymap.json"),serde_json::to_vec_pretty(&keys).map_err(|e|e.to_string())?));}
    if let Some(name)=appearance.theme{files.push((dir.join("theme"),name.into_bytes()));}
    let mut previous=Vec::new();let mut total=0usize;
    for (path,_) in &files{
        let original=read(path,CSS_LIMIT)?;
        total+=original.as_ref().map_or(0,Vec::len);
        if total>2*TOTAL_LIMIT{return Err("Local appearance rollback data exceeds its size limit.".into());}
        previous.push(original);
    }
    if let Some((expected,new_revision))=revision{
        let mut records=Vec::new();
        for ((path,new),old) in files.iter().zip(&previous){
            let name=path.file_name().and_then(|v|v.to_str()).ok_or("Invalid appearance restore filename.")?;
            let relative=if path.parent()==Some(theme_dir.as_path()){format!("themes/{name}")}else{name.to_owned()};
            if restore_path(dir,&relative)?!=*path{return Err("Invalid appearance restore destination.".into());}
            records.push(RestoreFile{relative,old:old.clone(),new:new.clone()});
        }
        let journal=RestoreJournal{schema:1,old_revision:expected.into(),new_revision,files:records};
        let raw=serde_json::to_vec(&journal).map_err(|e|e.to_string())?;
        if raw.len()>JOURNAL_LIMIT{return Err("Appearance restore journal exceeds its limit.".into());}
        if load_restore(dir)?.is_some(){return Err("Previous appearance restore needs recovery.".into());}
        // All participating files and revisions are durable before the first replacement.
        sync_dir(dir)?;
        atomic(&dir.join(JOURNAL),&raw)?;
        let result=(||{
            for ((path,data),old) in files.iter().zip(&previous){
                if read(path,CSS_LIMIT)?.as_ref()!=old.as_ref(){return Err("Local appearance changed during restore; review again.".into());}
                atomic(path,data)?;
            }
            commit()
        })();
        return match result{
            Ok(value)=>{
                crate::external_store::require_revision(dir,&journal.new_revision)?;
                for row in &journal.files{
                    if read(&restore_path(dir,&row.relative)?,CSS_LIMIT)?.as_ref()!=Some(&row.new){return Err("Appearance changed before restore completion; manual review required.".into());}
                }
                retire_restore(dir,&raw)?;Ok(value)
            },
            Err(error)=>match recover_pending(dir){Ok(())=>Err(error),Err(recovery)=>Err(format!("{error} Appearance rollback failed or requires recovery: {recovery}"))},
        };
    }
    let mut changed=0usize;
    let result=(||{
        for ((path,data),old) in files.iter().zip(&previous){
            if read(path,CSS_LIMIT)?.as_ref()!=old.as_ref(){return Err("Local appearance changed during restore; review again.".into());}
            atomic(path,data)?;changed+=1;
        }
        commit()
    })();
    if let Err(error)=result{
        let mut failures=0;
        for ((path,installed),old) in files.iter().zip(previous).take(changed).rev(){
            // Never undo an unrelated edit made after this transaction wrote the file.
            if !read(path,CSS_LIMIT).is_ok_and(|current|current.as_ref()==Some(installed)){
                failures+=1;continue;
            }
            let restored=match old{Some(data)=>atomic(path,&data),None=>fs::remove_file(path).map_err(|e|e.to_string())};
            if restored.is_err(){failures+=1;}
        }
        return Err(if failures==0{error}else{format!("{error} Appearance rollback failed for {failures} files; review local configuration.")});
    }
    result
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn portable_locale_and_reserved_device_names_are_validated(){
        for value in ["en","pt-BR","zh_Hans_CN"]{assert!(locale_valid(value));}
        for value in ["EN","en-x","en-123456789","en-US-extra-more","../en","en\n"]{assert!(!locale_valid(value));}
        for name in ["COM0.css","LPT0.css","CON .css"]{assert!(!name_valid(name));}
    }
    #[test]fn rejects_external_css_and_path_traversal(){
        for value in ["@import 'https://x';","body{background:u/**/rl(x)}","a{background:u\\72l(x)}","a{background:image-set('https://x' 1x)}"]{assert!(!css_valid(value));}
        assert!(css_valid("/* local */ :root{--accent:#abc;}"));
        for value in ["a{background:cross-fade('relative.png',red,50%)}","a{background:-webkit-cross-fade('relative.png',red,50%)}","a{background:element(#local)}","/* ghp_synthetic */ :root{--accent:red}","/* github_pat_synthetic */","/* Bearer synthetic */","/* password = synthetic */","/* token: synthetic */"]{assert!(!css_valid(value),"{value}");}
        assert!(css_valid(":root{--color-token:#abc;}"));
        for value in ["../a.css","CON.css","CON .css","COM1 .css","LPT9 extra.css","x/other.css","a..b.css","test .css","test .CSS"]{assert!(!name_valid(value));}
    }
    #[test]fn restore_rejects_case_collisions_and_preserves_a_concurrent_local_edit(){
        let dir=std::env::temp_dir().join(format!("updainium-appearance-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();fs::create_dir(dir.join("themes")).unwrap();
        fs::write(dir.join("themes/Local.css"),"body{color:blue}").unwrap();
        let data=Appearance{themes:BTreeMap::from([("local.css".into(),"body{color:red}".into())]),..Default::default()};
        assert!(with_appearance(&dir,Some(data),||Ok(())).is_err());
        assert_eq!(fs::read_to_string(dir.join("themes/Local.css")).unwrap(),"body{color:blue}");
        assert_eq!(fs::read_dir(dir.join("themes")).unwrap().count(),1);
        let style=dir.join("styles.css");fs::write(&style,"old").unwrap();
        let data=Appearance{custom_css:Some("body{color:red}".into()),..Default::default()};
        let result=with_appearance(&dir,Some(data),||{fs::write(&style,"new local edit").unwrap();Err::<(),_>("catalog write failed".into())});
        assert!(result.unwrap_err().contains("Appearance rollback failed"));
        assert_eq!(fs::read_to_string(&style).unwrap(),"new local edit");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn interrupted_restore_recovers_by_exact_catalog_revision(){
        let dir=std::env::temp_dir().join(format!("updainium-appearance-journal-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();
        let initial=r#"{"version":1,"sources":[]}"#;
        let next=r#"{"version":1,"sources":[],"plugins":{"changed":true}}"#;
        fs::write(dir.join("settings.json"),initial).unwrap();
        let old_revision=crate::external_store::content_revision(initial);
        let new_revision=crate::external_store::content_revision(next);
        let journal=RestoreJournal{schema:1,old_revision,new_revision,files:vec![RestoreFile{relative:"styles.css".into(),old:Some(b"old".to_vec()),new:b"new".to_vec()}]};
        let raw=serde_json::to_vec(&journal).unwrap();
        atomic(&dir.join(JOURNAL),&raw).unwrap();
        fs::write(dir.join("styles.css"),"new").unwrap();
        recover_pending(&dir).unwrap();
        assert_eq!(fs::read(dir.join("styles.css")).unwrap(),b"old");
        atomic(&dir.join(JOURNAL),&raw).unwrap();
        fs::write(dir.join("settings.json"),next).unwrap();
        recover_pending(&dir).unwrap();
        assert_eq!(fs::read(dir.join("styles.css")).unwrap(),b"new");
        atomic(&dir.join(JOURNAL),&raw).unwrap();
        fs::write(dir.join("styles.css"),"external edit").unwrap();
        assert!(recover_pending(&dir).is_err());
        assert_eq!(fs::read(dir.join("styles.css")).unwrap(),b"external edit");
        assert!(dir.join(JOURNAL).exists());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn failed_catalog_commit_restores_original_appearance(){
        let dir=std::env::temp_dir().join(format!("updainium-appearance-test-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        fs::create_dir(&dir).unwrap();fs::write(dir.join("styles.css"),"old").unwrap();
        let data=Appearance{custom_css:Some("body{color:red}".into()),theme:Some("".into()),..Default::default()};
        assert!(with_appearance(&dir,Some(data),||Err::<(),_>("catalog write failed".into())).is_err());
        assert_eq!(fs::read_to_string(dir.join("styles.css")).unwrap(),"old");
        assert!(!dir.join("theme").exists());fs::remove_dir_all(dir).unwrap();
    }
}
