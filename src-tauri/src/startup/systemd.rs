use super::*;
use std::collections::BTreeMap;
fn parse(files:&str,units:&str,scope:&str)->(Vec<Entry>,bool){
    let adapter=if scope=="user"{"systemd-user"}else{"systemd-system"};
    let mut runtime=BTreeMap::new();let mut partial=false;
    for line in units.lines().filter(|l|!l.trim().is_empty()){
        let parts:Vec<_>=line.split_whitespace().collect();
        if parts.len()<4{partial=true;continue;}
        if !clean(parts[0])||![".service",".timer",".socket",".path"].iter().any(|suffix|parts[0].ends_with(suffix)){partial=true;continue;}
        if runtime.insert(parts[0],parts[2]).is_some(){partial=true;}
        if runtime.len()>MAX_ROWS{return(vec![],false);}
    }
    let mut entries=Vec::new();
    for line in files.lines().filter(|l|!l.trim().is_empty()){
        let mut parts=line.split_whitespace();let (Some(id),Some(configured))=(parts.next(),parts.next())else{partial=true;continue;};
        if !clean(id)||![".service",".timer",".socket",".path"].iter().any(|s|id.ends_with(s)){partial=true;continue;}
        let kind=if id.ends_with(".service"){"service"}else{"activation"};
        let mut row=readonly(adapter,id,id,scope,kind,if kind=="service"{"native"}else{"trigger"},configured,runtime.remove(id).unwrap_or("unknown"),"Native unit dependencies, protection and ownership require review.");
        row.can_review=scope=="user"&&kind=="service"&&unit_name(id)&&matches!(configured,"enabled"|"disabled");
        entries.push(row);
        if entries.len()>=MAX_ROWS{return(entries,false);}
    }
    for (id,state) in runtime{if entries.len()>=MAX_ROWS{return(entries,false);}let kind=if id.ends_with(".service"){"service"}else{"activation"};entries.push(readonly(adapter,id,id,scope,kind,"native","unknown",state,"Runtime-only unit; configuration not confirmed."));}
    (entries,!partial)
}
fn scan(ctx:&Context<'_>,scope:&str)->Result<(Vec<Entry>,bool),String>{
    let exe=["/usr/bin/systemctl","/bin/systemctl"].iter().map(Path::new).find(|p|p.is_file()).ok_or("systemd is not available.")?;
    let mode=if scope=="user"{"--user"}else{"--system"};
    let files=ctx.command(exe,&[mode,"list-unit-files","--type=service,timer,socket,path","--no-legend","--no-pager","--full","--plain"])?;
    let units=ctx.command(exe,&[mode,"list-units","--all","--type=service,timer,socket,path","--no-legend","--no-pager","--full","--plain"])?;
    Ok(parse(&files,&units,scope))
}
pub fn user(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{scan(ctx,"user")}
pub fn system(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{scan(ctx,"system")}
fn unit_name(id:&str)->bool{
    id.len()<=128&&id.ends_with(".service")&&!id.starts_with('-')&&!id.starts_with('.')&&!id.contains('@')&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
fn install_target(text:&str)->Result<String,String>{
    let mut group="";let mut target=None;
    for raw in text.lines(){
        let line=raw.trim();if line.is_empty()||line.starts_with(['#',';']){continue;}
        if line.ends_with('\\'){return Err("Continued unit directives need manual review.".into());}
        if line.starts_with('[')&&line.ends_with(']'){group=line;continue;}
        if group=="[Install]"{
            let (key,value)=line.split_once('=').ok_or("Malformed install directive.")?;
            if key.trim()!="WantedBy"||target.is_some()||!matches!(value.trim(),"default.target"|"graphical-session.target"){return Err("Only a single ordinary user-session install target is supported.".into());}
            target=Some(value.trim().to_owned());
        }
    }
    target.ok_or("The unit does not have a supported install target.".into())
}
fn simple_runtime_unit(text:&str)->bool{
    let mut group="";let mut service_type=None;
    for raw in text.lines(){
        let line=raw.trim();if line.is_empty()||line.starts_with(['#',';']){continue;}
        if line.ends_with('\\'){return false;}
        if line.starts_with('[')&&line.ends_with(']'){group=line;continue;}
        let Some((key,value))=line.split_once('=')else{return false;};let key=key.trim();
        match group {
            "[Unit]" if !matches!(key,"Description"|"Documentation")=>return false,
            "[Service]" if key=="Type"=>{if service_type.is_some(){return false;}service_type=Some(value.trim());},
            "[Service]" if !matches!(key,"ExecStart"|"ExecStop"|"WorkingDirectory"|"Environment"|"EnvironmentFile"|"Restart"|"RestartSec"|"TimeoutStartSec"|"TimeoutStopSec"|"KillMode"|"StandardOutput"|"StandardError")=>return false,
            "[Unit]"|"[Service]"|"[Install]"=>{},_=>return false,
        }
    }
    matches!(service_type.unwrap_or("simple"),"simple"|"exec")
}
fn runtime_actions(state:&str)->Vec<String>{match state{"active"=>vec!["stop".into(),"restart".into()],"inactive"|"failed"=>vec!["start".into()],_=>vec![]}}
fn properties(raw:&str)->Result<BTreeMap<&str,&str>,String>{
    let mut map=BTreeMap::new();
    for line in raw.lines(){let (k,v)=line.split_once('=').ok_or("Invalid systemd property.")?;if map.insert(k,v).is_some(){return Err("Duplicate systemd property.".into());}}
    Ok(map)
}
#[cfg(target_os="linux")]
fn user_file(path:&Path)->bool{
    use std::os::unix::fs::MetadataExt;
    let Ok(uid)=std::fs::metadata("/proc/self").map(|m|m.uid())else{return false;};
    path.parent().is_some_and(safe_directory)&&std::fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.uid()==uid&&m.nlink()==1&&m.mode()&0o022==0&&m.len()<=128*1024)&&path.parent().is_some_and(|p|std::fs::symlink_metadata(p).is_ok_and(|m|m.uid()==uid&&m.mode()&0o022==0))
}
#[cfg(not(target_os="linux"))]
fn user_file(_: &Path)->bool{false}
fn systemctl()->Result<&'static Path,String>{["/usr/bin/systemctl","/bin/systemctl"].iter().map(|p|Path::new(*p)).find(|p|p.is_file()).ok_or("systemd is not available.".into())}
fn user_config()->Result<PathBuf,String>{
    std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).filter(|p|p.is_absolute()).or_else(||home().map(|p|p.join(".config"))).map(|p|p.join("systemd/user")).ok_or("User unit directory unavailable.".into())
}
fn exact_links(root:&Path,unit:&Path,id:&str,target:&str,enabled:bool,ctx:&Context<'_>)->Result<(),String>{
    let expected=root.join(format!("{target}.wants")).join(id);
    let mut count=0usize;let mut found=false;
    for entry in std::fs::read_dir(root).map_err(|e|e.to_string())?{
        ctx.check()?;count+=1;if count>MAX_ROWS{return Err("User unit link inventory exceeds limit.".into());}
        let entry=entry.map_err(|e|e.to_string())?;let p=entry.path();
        let m=std::fs::symlink_metadata(&p).map_err(|e|e.to_string())?;
        if m.file_type().is_symlink(){
            if std::fs::canonicalize(&p).ok().as_deref()==Some(unit){return Err("Unit has an alias or extra install link.".into());}
            continue;
        }
        let name=entry.file_name().to_string_lossy().into_owned();
        if !m.is_dir()||![".wants",".requires",".upholds"].iter().any(|suffix|name.ends_with(suffix)){continue;}
        if !safe_directory(&p){return Err("Unsafe install link directory.".into());}
        for link in std::fs::read_dir(&p).map_err(|e|e.to_string())?{
            ctx.check()?;count+=1;if count>MAX_ROWS{return Err("User unit link inventory exceeds limit.".into());}
            let link=link.map_err(|e|e.to_string())?;let path=link.path();
            let matches=link.file_name().to_str()==Some(id)||std::fs::canonicalize(&path).ok().as_deref()==Some(unit);
            if matches{
                if path!=expected||!std::fs::symlink_metadata(&path).is_ok_and(|m|m.file_type().is_symlink())||std::fs::canonicalize(&path).ok().as_deref()!=Some(unit){return Err("Unit has an unexpected activation link.".into());}
                found=true;
            }
        }
    }
    if found!=enabled{return Err("Native enablement and the exact install link disagree.".into());}Ok(())
}
fn loaded_definition_current(value:&str)->bool{value=="no"}
#[cfg(test)]
#[test]
fn runtime_requires_current_loaded_definition(){assert!(loaded_definition_current("no"));for value in ["yes","","unknown"]{assert!(!loaded_definition_current(value));}}
fn review_definition(ctx:&Context<'_>,id:&str)->Result<(Entry,String),String>{
    if !cfg!(target_os="linux")||!unit_name(id){return Err("Only ordinary non-template user services can be reviewed.".into());}
    let exe=systemctl()?;
    let raw=ctx.command(exe,&["--user","show","--no-pager","--property=Id,Names,LoadState,UnitFileState,FragmentPath,DropInPaths,ActiveState,TriggeredBy,RequiredBy,PartOf,BoundBy,ConsistsOf,NeedDaemonReload","--",id])?;
    let p=properties(&raw)?;
    let v=|key:&str|p.get(key).copied().unwrap_or("");
    let file_rows=ctx.command(exe,&["--user","list-unit-files","--no-legend","--no-pager","--full","--",id])?;
    let mut matching=file_rows.lines().filter_map(|line|{let mut fields=line.split_whitespace();let name=fields.next()?;let state=fields.next()?;if name==id{Some(state)}else{None}});
    let configured=matching.next().ok_or("Exact unit-file state is unavailable.")?;
    if matching.next().is_some(){return Err("Ambiguous unit-file state.".into());}
    for required in ["Id","Names","LoadState","UnitFileState","FragmentPath","DropInPaths","ActiveState","TriggeredBy","RequiredBy","PartOf","BoundBy","ConsistsOf","NeedDaemonReload"]{if !p.contains_key(required){return Err("Incomplete native service evidence.".into());}}
    if v("Id")!=id||v("Names")!=id||v("LoadState")!="loaded"||!matches!(configured,"enabled"|"disabled")||["DropInPaths","TriggeredBy","RequiredBy","PartOf","BoundBy","ConsistsOf"].iter().any(|key|!v(key).is_empty()){return Err("Service aliases, activation dependencies, drop-ins or protected states need native review.".into());}
    let root=user_config()?;let path=root.join(id);
    if Path::new(v("FragmentPath"))!=path||!user_file(&path)||std::fs::canonicalize(&path).ok().as_deref()!=Some(path.as_path()){return Err("Service is not an exact user-owned local unit definition.".into());}
    let mut text=String::new();
    use std::io::Read;use sha2::{Sha256,Digest};
    crate::open_regular_file(&path)?.take(128*1024+1).read_to_string(&mut text).map_err(|_|"Cannot read user unit.")?;
    if text.len()>128*1024{return Err("User unit exceeds size limit.".into());}
    let target=install_target(&text)?;
    exact_links(&root,&path,id,&target,configured=="enabled",ctx)?;
    let mut row=readonly("systemd-user",id,id,"user","service",&target,configured,v("ActiveState"),"");
    row.can_toggle=true;row.limitation=None;
    if loaded_definition_current(v("NeedDaemonReload"))&&simple_runtime_unit(&text){row.runtime_actions=runtime_actions(&row.runtime);}
    if !loaded_definition_current(v("NeedDaemonReload")){row.limitation=Some("The systemd manager needs a daemon reload. Reload through native systemd controls and review again before runtime actions.".into());}
    row.revision=Some(format!("{:x}",Sha256::digest(serde_json::to_vec(&(id,configured,v("FragmentPath"),&target,&text,v("NeedDaemonReload"))).map_err(|_|"Cannot encode unit evidence.")?)));
    let definition=format!("{:x}",Sha256::digest(serde_json::to_vec(&(id,v("FragmentPath"),&target,&text)).map_err(|_|"Cannot encode unit definition.")?));
    Ok((row,definition))
}
pub fn review(ctx:&Context<'_>,id:&str)->Result<Entry,String>{review_definition(ctx,id).map(|(row,_)|row)}
pub fn toggle(ctx:&Context<'_>,id:&str,revision:&str,enabled:bool)->Result<Entry,String>{
    let (before,definition)=review_definition(ctx,id)?;
    if before.revision.as_deref()!=Some(revision){return Err("User unit changed; review again.".into());}
    let expected=if enabled{"enabled"}else{"disabled"};
    if before.configured==expected{return Ok(before);}
    ctx.mutation_boundary()?;
    ctx.command(systemctl()?,&["--user",if enabled{"enable"}else{"disable"},"--no-reload","--",id]).map_err(|_|"Native enablement command did not complete; refresh before retrying.")?;
    let (after,after_definition)=review_definition(ctx,id).map_err(|_|"Native operation requires reconciliation; refresh before retrying.")?;
    if after.configured!=expected||after_definition!=definition{return Err("Native service configuration or unchanged unit definition was not confirmed; reconciliation required.".into());}
    Ok(after)
}
pub fn runtime_action(ctx:&Context<'_>,id:&str,revision:&str,expected_runtime:&str,action:&str)->Result<Entry,String>{
    let before=review(ctx,id)?;
    if before.revision.as_deref()!=Some(revision)||before.runtime!=expected_runtime||!before.runtime_actions.iter().any(|a|a==action){return Err("Service state or definition changed; review again.".into());}
    ctx.mutation_boundary()?;
    ctx.command(systemctl()?,&["--user","--no-ask-password",action,"--",id]).map_err(|_|"Runtime action did not complete; refresh before retrying.")?;
    let after=review(ctx,id).map_err(|_|"Runtime action requires reconciliation; refresh before retrying.")?;
    if after.revision!=before.revision||after.runtime!=if action=="stop"{"inactive"}else{"active"}{return Err("Expected runtime state or unchanged configuration could not be verified.".into());}
    Ok(after)
}
#[cfg(test)]mod runtime_tests{use super::*;#[test]fn runtime_control_requires_simple_unit_and_stable_state(){assert!(simple_runtime_unit("[Unit]\nDescription=Test\n[Service]\nType=exec\nExecStart=/bin/true\n[Install]\nWantedBy=default.target"));for x in ["[Unit]\nRequires=other.service","[Service]\nType=oneshot","[Service]\nExecStartPre=/bin/true","[Unit]\nOnFailure=other.service"]{assert!(!simple_runtime_unit(x));}assert!(runtime_actions("activating").is_empty());assert_eq!(runtime_actions("active"),vec!["stop","restart"]);}}
#[cfg(test)]mod tests{use super::*;#[test]fn configuration_is_separate_from_runtime(){let (r,c)=parse("a.service disabled enabled\nb.service static -\nc.timer enabled enabled\n","a.service loaded active running A\nb.service loaded inactive dead B\n","user");assert!(c);assert_eq!((&r[0].configured[..],&r[0].runtime[..]),("disabled","active"));assert_eq!(r[1].configured,"static");assert_eq!(r[2].kind,"activation");assert!(r.iter().all(|e|!e.can_toggle));}}

#[cfg(test)]mod review_tests{use super::*;#[test]fn only_single_user_session_target_is_eligible(){assert_eq!(install_target("[Unit]\nDescription=Test\n[Install]\nWantedBy=default.target\n").unwrap(),"default.target");for value in ["[Install]\nWantedBy=multi-user.target","[Install]\nWantedBy=default.target\nAlso=other.service","[Install]\nWantedBy=default.target graphical-session.target"]{assert!(install_target(value).is_err());}assert!(!unit_name("--help.service"));assert!(!unit_name("test@foo.service"));assert!(unit_name("my-app.service"));}}

#[cfg(test)]
#[test]
fn runtime_inventory_duplicate_identity_and_invalid_type_are_partial(){
 let (rows,complete)=parse("a.service enabled","a.service loaded active running\na.service loaded inactive dead\nother.target loaded active active","user");
 assert!(!complete);assert_eq!(rows.len(),1);
}
