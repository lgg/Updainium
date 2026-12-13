use super::*;
use sha2::{Sha256,Digest};
use std::{fs,io::{Read,Write},collections::BTreeMap};
const LIMIT:u64=128*1024;
fn user_root()->Option<PathBuf>{
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p|p.is_absolute()).or_else(||home().map(|p|p.join(".config"))).map(|p|p.join("autostart"))
}
fn roots()->Vec<(PathBuf,bool)>{
    let mut out=Vec::new();if let Some(root)=user_root(){out.push((root,true));}
    let dirs=std::env::var_os("XDG_CONFIG_DIRS").filter(|v|!v.is_empty()).unwrap_or_else(||"/etc/xdg".into());
    for root in std::env::split_paths(&dirs).filter(|p|p.is_absolute()).take(16){out.push((root.join("autostart"),false));}out
}
fn filename(id:&str)->bool{clean(id)&&id.ends_with(".desktop")&&!id.contains(['/', '\\'])&&id!=".desktop"&&!id.starts_with('.')}
fn read(path:&Path)->Result<String,String>{
    if !path.parent().is_some_and(safe_directory){return Err("Unsafe startup directory.".into());}
    let m=fs::symlink_metadata(path).map_err(|_|"Startup entry unavailable.")?;
    if !m.is_file()||m.file_type().is_symlink()||m.len()>LIMIT{return Err("Unsafe or oversized startup file.".into());}
    let mut data=String::new();crate::open_regular_file(path)?.take(LIMIT+1).read_to_string(&mut data).map_err(|_|"Invalid startup file.")?;
    if data.len() as u64>LIMIT{return Err("Startup file exceeds size limit.".into());}Ok(data)
}
fn fields(text:&str)->Result<BTreeMap<String,String>,String>{
    let mut in_entry=false;let mut groups=0;let mut fields=BTreeMap::new();
    for line in text.lines(){
        let line=line.trim();if line.starts_with('['){in_entry=line=="[Desktop Entry]";if in_entry{groups+=1;}}
        else if in_entry&&!line.starts_with('#'){if let Some((key,value))=line.split_once('='){
            if fields.insert(key.trim().to_owned(),value.to_owned()).is_some(){return Err("Duplicate desktop entry field.".into());}
        }}
    }
    if groups!=1{return Err("Unsupported desktop entry.".into());}
    if fields.get("Hidden").is_some_and(|v|v!="true"&&v!="false"){return Err("Invalid Hidden property.".into());}
    // XDG permits a minimal user Hidden=true file to suppress the lower-priority
    // entry; it does not contain a command or establish ownership.
    if fields.get("Type").map(String::as_str)!=Some("Application")&&
        !(fields.get("Type").is_none()&&fields.get("Hidden").map(String::as_str)==Some("true")&&!fields.contains_key("Exec")){
        return Err("Unsupported desktop entry.".into());
    }
    Ok(fields)
}
fn digest(text:&str)->String{format!("{:x}",Sha256::digest(text.as_bytes()))}
pub(super) fn user_owned(path:&Path)->bool{
    #[cfg(target_os="linux")]{
        use std::os::unix::fs::MetadataExt;
        let Ok(uid)=fs::metadata("/proc/self").map(|m|m.uid())else{return false;};
        let Some(parent)=path.parent()else{return false;};
        return fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.uid()==uid&&m.nlink()==1&&m.mode()&0o022==0)&&fs::symlink_metadata(parent).is_ok_and(|m|m.is_dir()&&m.uid()==uid&&m.mode()&0o022==0);
    }
    #[cfg(not(target_os="linux"))]{let _=path;false}
}
const OVERRIDE_KEY:&str="X-Updainium-System-Override";
fn system_override(text:&str)->Result<String,String>{
    let f=fields(text)?;
    if f.contains_key(OVERRIDE_KEY)||f.get("Hidden").is_some_and(|v|v=="true"){return Err("System entry cannot be overridden safely.".into());}
    let mut result=rewrite(text,false)?;
    // Insert the marker in the actual desktop group, not another action group.
    let index=result.match_indices("[Desktop Entry]").find_map(|(i,group)|{let end=i+group.len();if (i==0||result[..i].ends_with('\n'))&&(result[end..].starts_with("\r\n")||result[end..].starts_with('\n')){Some(end)}else{None}}).ok_or("Missing exact desktop group.")?;
    let newline=if result.contains("\r\n"){"\r\n"}else{"\n"};
    if !result[index..].starts_with(newline){return Err("Unsupported desktop group formatting.".into());}
    result.insert_str(index+newline.len(),&format!("{OVERRIDE_KEY}={}{newline}",digest(text)));
    Ok(result)
}
fn unconditional(f:&BTreeMap<String,String>)->bool{
    !["OnlyShowIn","NotShowIn","TryExec","X-GNOME-Autostart-enabled","AutostartCondition","X-GNOME-Autostart-Phase"].iter().any(|key|f.contains_key(*key))
}
fn system_original(id:&str)->Result<Option<String>,String>{
    for (root,user) in roots(){
        if user{continue;}
        let path=root.join(id);
        match fs::symlink_metadata(&path){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(e)=>return Err(e.to_string()),Ok(_)=>return read(&path).map(Some),
        }
    }
    Ok(None)
}
fn override_matches(id:&str,text:&str)->Result<bool,String>{
    let Some(original)=system_original(id)?else{return Ok(false);};
    Ok(system_override(&original).is_ok_and(|generated|generated==text))
}
#[cfg(target_os="linux")]
pub(super) fn writable_user_root(create:bool)->Result<PathBuf,String>{
    use std::os::unix::fs::MetadataExt;
    let home=home().ok_or("Home unavailable.")?;
    let root=user_root().ok_or("User startup folder unavailable.")?;
    let uid=fs::metadata("/proc/self").map_err(|e|e.to_string())?.uid();
    if !safe_directory(&home)||fs::metadata(&home).map_err(|e|e.to_string())?.uid()!=uid{return Err("Unsafe home directory.".into());}
    let relative=root.strip_prefix(&home).map_err(|_|"User startup directory must be below home.")?;
    let mut current=home.clone();let dev=fs::metadata(&home).map_err(|e|e.to_string())?.dev();
    for component in relative.components(){
        if !matches!(component,std::path::Component::Normal(_)){return Err("Invalid startup directory.".into());}
        current.push(component.as_os_str());
        match fs::symlink_metadata(&current){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
                if !create{continue;}
                fs::create_dir(&current).map_err(|e|e.to_string())?;
            },Err(e)=>return Err(e.to_string()),Ok(_)=>{}
        }
        let m=fs::symlink_metadata(&current).map_err(|e|e.to_string())?;
        if !m.is_dir()||m.file_type().is_symlink()||m.uid()!=uid||m.dev()!=dev||m.mode()&0o022!=0{return Err("Unsafe startup directory permissions.".into());}
    }
    Ok(root)
}
#[cfg(not(target_os="linux"))]
pub(super) fn writable_user_root(_:bool)->Result<PathBuf,String>{Err("XDG overrides require Linux.".into())}
fn row(id:&str,text:&str,user:bool)->Result<Entry,String>{
    let f=fields(text)?;
    let hidden=f.get("Hidden").is_some_and(|v|v=="true");
    let conditional=!unconditional(&f);
    let name=f.get("Name").filter(|v|clean(v)).map(String::as_str).unwrap_or(id);
    let mut e=readonly("xdg",id,name,if user{"user"}else{"system"},"application","login",if hidden{"disabled"}else if conditional{"conditional"}else{"enabled"},"unknown",if user{"Session conditions or invalid executable prevent safe toggling."}else{"System entry; no system file is modified."});
    e.target=f.get("Exec").filter(|v|clean(v)&&Path::new(v).is_absolute()&&!v.chars().any(char::is_whitespace)&&!v.contains(['%','"','\\'])).cloned();
    // Existing user files only. Do not convert a system override into a different executable.
    e.can_toggle=user&&!conditional&&f.get("Exec").is_some_and(|v|!v.is_empty());
    if f.contains_key(OVERRIDE_KEY){e.can_toggle=user&&hidden&&override_matches(id,text).unwrap_or(false);e.limitation=Some("The system entry changed or override was edited; use native settings.".into());}
    else if !user&&!conditional&&!hidden&&f.get("Exec").is_some_and(|v|!v.is_empty())&&writable_user_root(false).is_ok(){e.can_toggle=true;e.limitation=Some("Disable creates a reversible user override; the system file is untouched.".into());}
    if hidden&&!f.contains_key("Exec"){
        e.can_toggle=false;e.revision=None;e.limitation=Some("This minimal Hidden override suppresses a lower-priority entry; remove it only using native settings.".into());
    }
    if f.contains_key("X-Updainium-Managed-Startup"){
        e.can_toggle=false;e.revision=None;e.limitation=Some("Manage this dedicated startup entry in the tracked application's details; direct edits revoke its verified consent.".into());
    }
    if e.can_toggle{e.revision=Some(digest(text));if user{e.limitation=None;}}
    Ok(e)
}
pub fn scan(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    let mut result=Vec::new();let mut seen=std::collections::HashSet::new();let mut complete=true;let mut visited=0;
    for (root,user) in roots(){
        ctx.check()?;
        match fs::symlink_metadata(&root){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>{complete=false;continue;},Ok(_)=>{}}
        if !safe_directory(&root){complete=false;continue;}
        let dir=match fs::read_dir(root){Ok(d)=>d,Err(_)=>{complete=false;continue;}};
        for item in dir{
            ctx.check()?;visited+=1;if visited>MAX_ROWS{return Ok((result,false));}
            let Ok(item)=item else{complete=false;continue;};let Some(id)=item.file_name().to_str().map(str::to_owned)else{complete=false;continue;};
            if !filename(&id)||!seen.insert(id.clone()){continue;}
            match read(&item.path()).and_then(|s|row(&id,&s,user)){Ok(mut row)=>{if user&&row.can_toggle&&!user_owned(&item.path()){row.can_toggle=false;row.revision=None;row.limitation=Some("The user-owned regular file and permissions are not confirmed.".into());}result.push(row)},Err(_)=>complete=false}
        }
    }
    Ok((result,complete))
}
fn rewrite(text:&str,enabled:bool)->Result<String,String>{
    fields(text)?;
    let eol=if text.contains("\r\n"){"\r\n"}else{"\n"};
    let mut result=Vec::new();let mut in_entry=false;let mut wrote=false;
    for line in text.lines(){
        if line.trim().starts_with('['){
            if in_entry&&!wrote{result.push(format!("Hidden={}",!enabled));wrote=true;}
            in_entry=line.trim()=="[Desktop Entry]";
        }
        if in_entry&&line.trim().split_once('=').is_some_and(|(key,_)|key.trim()=="Hidden"){
            result.push(format!("Hidden={}",!enabled));wrote=true;
        }else{result.push(line.to_owned());}
    }
    if in_entry&&!wrote{result.push(format!("Hidden={}",!enabled));}
    Ok(result.join(eol)+eol)
}
pub fn toggle(ctx:&Context<'_>,id:&str,revision:&str,enabled:bool)->Result<Entry,String>{
    if !cfg!(target_os="linux")||!filename(id){return Err("Unsupported startup entry.".into());}
    let root=writable_user_root(false)?;
    let path=root.join(id);
    if matches!(fs::symlink_metadata(&path),Err(e) if e.kind()==std::io::ErrorKind::NotFound){
        let original=system_original(id)?.ok_or("System startup entry disappeared.")?;
        let before=row(id,&original,false)?;
        if !before.can_toggle||before.revision.as_deref()!=Some(revision){return Err("System startup entry changed; review again.".into());}
        if enabled{return Ok(before);}
        let generated=system_override(&original)?;
        let root=writable_user_root(true)?;
        let temp=root.join(format!(".updainium-startup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos()));
        let result=(||->Result<Entry,String>{
            let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
            #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
            let mut file=options.open(&temp).map_err(|e|e.to_string())?;
            file.write_all(generated.as_bytes()).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;drop(file);
            ctx.check()?;
            if system_original(id)?.as_deref()!=Some(original.as_str()){return Err("System startup entry changed.".into());}
            // Exclusive link: never replace an entry created concurrently.
            ctx.mutation_boundary()?;
            fs::hard_link(&temp,&path).map_err(|e|e.to_string())?;
            fs::remove_file(&temp).map_err(|e|e.to_string())?;
            fs::File::open(&root).and_then(|dir|dir.sync_all()).map_err(|_|"Startup directory change requires reconciliation; sync failed.")?;
            let actual=read(&path)?;
            if actual!=generated||!user_owned(&path){return Err("Override creation requires reconciliation.".into());}
            row(id,&actual,true)
        })();let _=fs::remove_file(&temp);return result;
    }
    let old=read(&path)?;
    if fields(&old)?.contains_key(OVERRIDE_KEY){
        if digest(&old)!=revision||!user_owned(&path)||!override_matches(id,&old)?{return Err("Override or system entry changed; review again.".into());}
        if !enabled{return row(id,&old,true);}
        ctx.check()?;
        if read(&path)?!=old||!user_owned(&path)||!override_matches(id,&old)?{return Err("Override changed before restoration.".into());}
        ctx.mutation_boundary()?;
        fs::remove_file(&path).map_err(|e|e.to_string())?;
        fs::File::open(&root).and_then(|dir|dir.sync_all()).map_err(|_|"Startup directory change requires reconciliation; sync failed.")?;
        let original=system_original(id)?.ok_or("System entry disappeared after restoration; refresh.")?;
        let observed=row(id,&original,false)?;
        if observed.configured!="enabled"{return Err("System entry restoration requires reconciliation.".into());}
        return Ok(observed);
    }
    let before=row(id,&old,true)?;
    if digest(&old)!=revision||!user_owned(&path)||!before.can_toggle{return Err("Startup entry changed; refresh and review again.".into());}
    if before.configured==if enabled{"enabled"}else{"disabled"}{return Ok(before);}
    let updated=rewrite(&old,enabled)?;
    ctx.check()?;
    let temp=root.join(format!(".updainium-startup-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos()));
    let result=(||->Result<Entry,String>{
        let metadata=fs::symlink_metadata(&path).map_err(|_|"Entry no longer exists.")?;
        let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
        #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
        let mut file=options.open(&temp).map_err(|_|"Could not stage startup entry.")?;
        file.write_all(updated.as_bytes()).map_err(|_|"Could not write startup entry.")?;
        file.set_permissions(metadata.permissions()).map_err(|_|"Could not preserve startup permissions.")?;
        file.sync_all().map_err(|_|"Could not sync startup entry.")?;drop(file);
        ctx.check()?;if !user_owned(&path)||digest(&read(&path)?)!=revision{return Err("Startup entry changed during preparation.".into());}
        ctx.mutation_boundary()?;
        fs::rename(&temp,&path).map_err(|_|"Could not replace startup entry.")?;
        fs::File::open(&root).and_then(|dir|dir.sync_all()).map_err(|_|"Startup directory change requires reconciliation; sync failed.")?;
        let observed=read(&path)?;let e=row(id,&observed,true)?;
        if observed!=updated||e.configured!=if enabled{"enabled"}else{"disabled"}{return Err("Startup write requires reconciliation.".into());}
        Ok(e)
    })();if result.is_err(){let _=fs::remove_file(temp);}result
}
#[cfg(test)]mod tests{use super::*;
#[test]fn preserves_commands_and_groups(){let s="[Desktop Entry]\nType=Application\nName=App\nExec=/usr/bin/app --flag\n[Other]\nHidden=true\n";let d=rewrite(s,false).unwrap();assert!(d.contains("Exec=/usr/bin/app --flag\nHidden=true\n[Other]"));assert_eq!(row("app.desktop",&d,true).unwrap().configured,"disabled");assert_eq!(row("app.desktop",&rewrite(&d,true).unwrap(),true).unwrap().configured,"enabled");}
#[test]fn conditional_and_system_entries_are_read_only(){let s="[Desktop Entry]\nType=Application\nExec=/bin/app\nOnlyShowIn=GNOME;\n";assert!(!row("a.desktop",s,true).unwrap().can_toggle);assert!(!row("a.desktop",s,false).unwrap().can_toggle);assert!(!filename("../a.desktop"));}
#[test]fn invalid_duplicate_fields_rejected(){assert!(fields("[Desktop Entry]\nType=Application\nHidden=true\nHidden=false\n").is_err());}
}

#[cfg(test)]mod override_tests{use super::*;#[test]fn system_override_preserves_exec_and_other_groups(){let s="[Desktop Entry]\nType=Application\nName=Example\nExec=/usr/bin/example --flag\n[Desktop Action Extra]\nExec=/bin/true\n";let o=system_override(s).unwrap();assert_eq!(fields(&o).unwrap().get(OVERRIDE_KEY),Some(&digest(s)));assert_eq!(fields(&o).unwrap().get("Hidden").map(String::as_str),Some("true"));assert!(o.contains("Exec=/usr/bin/example --flag"));assert!(o.contains("[Desktop Action Extra]\nExec=/bin/true"));assert!(system_override(&o).is_err());}}

#[cfg(test)]mod minimal_override_tests{use super::*;#[test]fn hidden_only_user_override_is_valid_but_read_only(){let text="[Desktop Entry]\nHidden=true\n";let row=row("test.desktop",text,true).unwrap();assert_eq!(row.configured,"disabled");assert!(!row.can_toggle);assert!(fields("[Desktop Entry]\nHidden=false\n").is_err());}}
