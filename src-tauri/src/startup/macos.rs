use super::*;
use std::collections::BTreeMap;
use serde_json::Value;
fn parse_disabled(raw:&str)->Result<BTreeMap<String,bool>,String>{
    let mut result=BTreeMap::new();let mut inside=false;let mut closed=false;
    for line in raw.lines().map(str::trim).filter(|s|!s.is_empty()){
        if !inside&&!closed&&line=="disabled services = {"{inside=true;continue;}
        if inside&&line=="}"{inside=false;closed=true;continue;}
        if !inside{return Err("Unrecognized launchd disabled-state response.".into());}
        let (label,value)=line.split_once(" => ").ok_or("Malformed launchd override.")?;
        let label=label.strip_prefix('"').and_then(|v|v.strip_suffix('"')).ok_or("Malformed launchd label.")?;
        if !clean(label)||label.contains(['"','\\']){return Err("Unrecognized launchd label.".into());}
        let disabled=match value{"disabled"|"true"=>true,"enabled"|"false"=>false,_=>return Err("Unknown launchd override value.".into())};
        if result.insert(label.into(),disabled).is_some()||result.len()>MAX_ROWS{return Err("Duplicate or oversized launchd override inventory.".into());}
    }
    if !closed{return Err("Incomplete launchd override inventory.".into());}Ok(result)
}
fn overrides(ctx:&Context<'_>,adapter:&str)->Option<BTreeMap<String,bool>>{
    #[cfg(target_os="macos")]{
        let domain=if adapter=="macos-launchagents"{format!("gui/{}",unsafe{libc::geteuid()})}else{"system".into()};
        ctx.command(Path::new("/bin/launchctl"),&["print-disabled",&domain]).ok().and_then(|raw|parse_disabled(&raw).ok())
    }
    #[cfg(not(target_os="macos"))]{let _=(ctx,adapter);None}
}
fn scan(ctx:&Context<'_>,adapter:&str,roots:Vec<(PathBuf,&str)>)->Result<(Vec<Entry>,bool),String>{
    let effective=overrides(ctx,adapter);
    // Without the domain override inventory, configured state is unknown;
    // do not certify a complete observation or permit mutations.
    let mut rows=Vec::new();let mut complete=effective.is_some();let mut visited=0;
    for (root,scope) in roots{
        ctx.check()?;
        match std::fs::symlink_metadata(&root){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>{complete=false;continue;},Ok(_)=>{}}
        if !safe_directory(&root){complete=false;continue;}
        let dir=match std::fs::read_dir(&root){Ok(d)=>d,Err(_)=>{complete=false;continue;}};
        for file in dir{
            if ctx.check().is_err(){return Ok((rows,false));}
            visited+=1;if visited>MAX_ROWS{return Ok((rows,false));}
            let Ok(file)=file else{complete=false;continue;};let path=file.path();
            if path.extension().and_then(|v|v.to_str())!=Some("plist"){continue;}
            if !std::fs::symlink_metadata(&path).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.len()<=128*1024){complete=false;continue;}
            let Some(name)=path.to_str()else{complete=false;continue;};
            let Ok(raw)=ctx.command(Path::new("/usr/bin/plutil"),&["-convert","json","-o","-",name])else{complete=false;continue;};
            let Ok(value)=serde_json::from_str::<serde_json::Value>(&raw)else{complete=false;continue;};
            let Some(label)=value.get("Label").and_then(|v|v.as_str()).filter(|v|clean(v))else{complete=false;continue;};
            let trigger=if value.get("RunAtLoad").and_then(|v|v.as_bool())==Some(true){"load"}else{"native"};
            let configured=effective.as_ref().and_then(|map|map.get(label)).map(|disabled|if *disabled{"disabled"}else{"enabled"}).unwrap_or("unknown");
            let limitation=if configured=="unknown"{"No explicit launchd domain override confirmed; default load conditions and runtime remain unknown."}else{"Explicit launchd domain override only; actual runtime and background approval remain unknown. Use native settings for changes."};
            let mut row=readonly(adapter,&format!("{scope}/{label}"),label,scope,"service",trigger,configured,"unknown",limitation);
            if adapter=="macos-launchagents"&&scope=="user"&&configured!="unknown"&&simple_agent(&value).is_some(){
                row.can_review=true;
                row.limitation=Some("Review the exact user-owned definition and native domain before changing its explicit override.".into());
            }
            if adapter=="macos-launchagents"&&scope=="user"&&label.starts_with("com.updainium.managed.")&&trigger=="load"{
                row.kind="application".into();row.trigger="login".into();row.can_review=false;
            }
            rows.push(row);
        }
    }Ok((rows,complete))
}
pub fn agents(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{let mut roots=Vec::new();if let Some(h)=home(){roots.push((h.join("Library/LaunchAgents"),"user"));}roots.push((PathBuf::from("/Library/LaunchAgents"),"system"));roots.push((PathBuf::from("/System/Library/LaunchAgents"),"os"));scan(ctx,"macos-launchagents",roots)}
pub fn daemons(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{scan(ctx,"macos-launchdaemons",vec![(PathBuf::from("/Library/LaunchDaemons"),"system"),(PathBuf::from("/System/Library/LaunchDaemons"),"os")])}

fn eligible_label(label:&str)->bool{
    !label.is_empty()&&label.len()<=200&&!label.to_ascii_lowercase().starts_with("com.apple.")&&
    label.as_bytes()[0].is_ascii_alphanumeric()&&label.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'|b'_'))
}
fn simple_agent(value:&Value)->Option<&str>{
    let obj=value.as_object()?;
    let label=obj.get("Label")?.as_str()?;
    if !eligible_label(label)||obj.get("RunAtLoad")?.as_bool()!=Some(true)||
        !obj.keys().all(|key|matches!(key.as_str(),"Label"|"RunAtLoad"|"Program"|"ProgramArguments"|"Disabled")){return None;}
    if obj.get("Disabled").is_some_and(|v|!v.is_boolean()){return None;}
    let argv=match obj.get("ProgramArguments"){Some(v)=>Some(v.as_array()?),None=>None};
    let program=match (obj.get("Program"),argv){
        (Some(p),None)=>p.as_str()?,
        (None,Some(a)) if a.len()==1=>a[0].as_str()?,
        (Some(p),Some(a)) if a.len()==1&&a[0].as_str()==p.as_str()=>p.as_str()?,
        _=>return None,
    };
    // Launchd definitions contain POSIX paths even when their policy tests
    // are executed on Windows. The native review separately verifies actual
    // canonical filesystem ownership on macOS.
    (clean(program)&&program.strip_prefix('/').is_some_and(|tail|
        !tail.is_empty()&&tail.split('/').all(|part|!part.is_empty()&&part!="."&&part!="..")
    )).then_some(program)
}
#[cfg(target_os="macos")]
fn owned_agent_file(path:&Path,executable:bool)->bool{
    use std::os::unix::fs::MetadataExt;
    let Some(parent)=path.parent()else{return false;};
    let Some(home)=home()else{return false;};
    let uid=unsafe{libc::geteuid()};
    path.starts_with(&home)&&path!=home&&path.components().all(|c|matches!(c,std::path::Component::RootDir|std::path::Component::Normal(_)))&&
        std::fs::canonicalize(path).is_ok_and(|p|p==path)&&safe_directory(parent)&&
        fs_metadata_owned(&home,uid)&&
        parent.ancestors().take_while(|p|p.starts_with(&home)).all(|p|fs_metadata_owned(p,uid))&&
        std::fs::symlink_metadata(path).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.uid()==uid&&m.nlink()==1&&m.mode()&0o022==0&&(!executable||m.mode()&0o100!=0))
}
#[cfg(target_os="macos")]
fn fs_metadata_owned(path:&Path,uid:u32)->bool{
    use std::os::unix::fs::MetadataExt;
    std::fs::symlink_metadata(path).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()&&m.uid()==uid&&m.mode()&0o022==0)
}
#[cfg(target_os="macos")]
fn agent_evidence(ctx:&Context<'_>,id:&str)->Result<(Entry,String),String>{
    use sha2::{Sha256,Digest};
    use std::io::Read;
    let label=id.strip_prefix("user/").filter(|s|eligible_label(s)).ok_or("Only eligible current-user launch agents can be reviewed.")?;
    let (rows,complete)=agents(ctx)?;
    if !complete{return Err("Launch agent inventory is incomplete.".into());}
    let mut matching=rows.into_iter().filter(|row|row.name==label);
    let mut row=matching.next().filter(|row|row.id==id&&row.can_review).ok_or("No eligible explicit current-user launch agent override.")?;
    if matching.next().is_some(){return Err("The label has multiple definitions in the GUI domain.".into());}
    let root=home().ok_or("Home unavailable.")?.join("Library/LaunchAgents");
    let path=root.join(format!("{label}.plist"));
    if !owned_agent_file(&path,false){return Err("Exact user-owned launch agent definition is unavailable.".into());}
    let read=||->Result<Vec<u8>,String>{let mut raw=vec![];crate::open_regular_file(&path)?.take(128*1024+1).read_to_end(&mut raw).map_err(|e|e.to_string())?;if raw.len()>128*1024{return Err("Launch agent definition exceeds limit.".into());}Ok(raw)};
    let bytes=read()?;
    let value:Value=serde_json::from_str(&ctx.command(Path::new("/usr/bin/plutil"),&["-convert","json","-o","-",path.to_str().ok_or("Invalid plist path.")?])?).map_err(|_|"Invalid launch agent metadata.")?;
    if value.get("Label").and_then(Value::as_str)!=Some(label){return Err("Launch agent identity changed.".into());}
    let program=simple_agent(&value).ok_or("Complex or protected launch agent is read-only.")?;
    if !owned_agent_file(Path::new(program),true){return Err("Executable is not a verified user-owned local file.".into());}
    let disabled=overrides(ctx,"macos-launchagents").and_then(|map|map.get(label).copied()).ok_or("Native launchd override is unknown.")?;
    let configured=if disabled{"disabled"}else{"enabled"};
    if row.configured!=configured||read()?!=bytes||!owned_agent_file(&path,false){return Err("Launch agent changed during review.".into());}
    let definition=format!("{:x}",Sha256::digest(&bytes));
    let mut hash=Sha256::new();hash.update(&bytes);hash.update([0]);hash.update(configured.as_bytes());
    row.revision=Some(format!("{:x}",hash.finalize()));row.can_review=false;row.can_toggle=true;row.target=Some(program.into());row.limitation=None;
    Ok((row,definition))
}
pub fn review_agent(ctx:&Context<'_>,id:&str)->Result<Entry,String>{
    #[cfg(target_os="macos")]{agent_evidence(ctx,id).map(|(row,_)|row)}
    #[cfg(not(target_os="macos"))]{let _=(ctx,id);Err("Launch agent review requires macOS.".into())}
}
pub fn toggle_agent(ctx:&Context<'_>,id:&str,revision:&str,enabled:bool)->Result<Entry,String>{
    #[cfg(target_os="macos")]{
        let (before,definition)=agent_evidence(ctx,id)?;
        if before.revision.as_deref()!=Some(revision){return Err("Launch agent changed; review again.".into());}
        let desired=if enabled{"enabled"}else{"disabled"};
        if before.configured==desired{return Ok(before);}
        let label=id.strip_prefix("user/").ok_or("Invalid user agent identity.")?;
        let target=format!("gui/{}/{label}",unsafe{libc::geteuid()});
        ctx.mutation_boundary()?;
        ctx.command(Path::new("/bin/launchctl"),&[if enabled{"enable"}else{"disable"},&target])?;
        let (after,observed_definition)=agent_evidence(ctx,id).map_err(|e|format!("Launch agent change requires reconciliation: {e}"))?;
        if after.configured!=desired||after.target!=before.target||definition!=observed_definition{return Err("Launch agent change requires reconciliation.".into());}
        Ok(after)
    }
    #[cfg(not(target_os="macos"))]{let _=(ctx,id,revision,enabled);Err("Launch agent mutation requires macOS.".into())}
}

#[cfg(test)]mod tests{use super::*;
#[test]fn parses_exact_domain_overrides_without_inventing_defaults(){
 let result=parse_disabled("disabled services = {\n \"com.example.one\" => disabled\n \"com.example.two\" => enabled\n \"com.example.three\" => true\n}\n").unwrap();
 assert_eq!(result.get("com.example.one"),Some(&true));assert_eq!(result.get("com.example.two"),Some(&false));assert_eq!(result.get("missing"),None);
 assert!(parse_disabled("disabled services = {\n \"x\" => unknown\n}").is_err());
 assert!(parse_disabled("disabled services = {\n \"x\" => true\n \"x\" => false\n}").is_err());
 assert!(parse_disabled("disabled services = {\n \"x\" => true").is_err());
}}

#[cfg(test)]mod agent_policy_tests{use super::*;
#[test]fn only_simple_non_system_user_agent_is_eligible(){
    let valid=serde_json::json!({"Label":"com.example.app","RunAtLoad":true,"ProgramArguments":["/Users/me/bin/app"]});
    assert_eq!(simple_agent(&valid),Some("/Users/me/bin/app"));
    for program in ["relative/app","C:\\Users\\me\\app","/","//Users/me/app","/Users/me/../app","/Users/./app","/Users/me/app/"]{
        let mut candidate=valid.clone();
        candidate["ProgramArguments"]=serde_json::json!([program]);
        assert!(simple_agent(&candidate).is_none(),"{program}");
    }
    for (key,value) in [("KeepAlive",serde_json::json!(true)),("WatchPaths",serde_json::json!(["/tmp"])),("ProgramArguments",serde_json::json!(["/bin/sh","-c","anything"])),("ProgramArguments",serde_json::json!("not an array")),("Label",serde_json::json!("com.apple.test")),("Label",serde_json::json!("../test")),("RunAtLoad",serde_json::json!(false))]{
        let mut candidate=valid.clone();candidate[key]=value;assert!(simple_agent(&candidate).is_none());
    }
}}

fn parse_background(raw:&str,uid:u32)->Result<(Vec<Entry>,bool),String>{
    fn flush(fields:&mut BTreeMap<String,String>,scope:Option<&str>,rows:&mut Vec<Entry>,complete:&mut bool){
        if fields.is_empty(){return}
        let data=std::mem::take(fields);
        let Some(scope)=scope else{return};
        let Some(kind)=data.get("Type").and_then(|v|v.split(" (").next())else{*complete=false;return};
        let (kind,trigger)=match kind{
            "developer"=>return,
            "login item"|"legacy login item"=>("application","login"),
            "app"=>("application","background-registration"),
            "agent"|"legacy agent"|"daemon"|"legacy daemon"=>("service","native-registration"),
            _=>{*complete=false;return}
        };
        let Some(id)=data.get("UUID").filter(|s|s.len()==36&&s.bytes().enumerate().all(|(i,b)|if matches!(i,8|13|18|23){b==b'-'}else{b.is_ascii_hexdigit()}))else{*complete=false;return};
        let Some(name)=data.get("Name").filter(|s|s.as_str()!="(null)"&&clean(s)).or_else(||data.get("Identifier").filter(|s|s.as_str()!="(null)"&&clean(s)))else{*complete=false;return};
        let disposition=data.get("Disposition").and_then(|v|v.strip_prefix('[')).and_then(|v|v.split_once(']')).map(|(v,_)|v.split(',').map(str::trim).collect::<Vec<_>>()).unwrap_or_default();
        let enabled=disposition.contains(&"enabled");let disabled=disposition.contains(&"disabled");
        let allowed=disposition.contains(&"allowed");let disallowed=disposition.contains(&"disallowed");
        let configured=if enabled&&!disabled&&allowed&&!disallowed{"enabled"}else if disabled&&!enabled{"disabled"}else{"unknown"};
        if rows.len()>=MAX_ROWS{*complete=false;return}
        let mut row=readonly("macos-background-items",&format!("{scope}/{id}"),name,scope,kind,trigger,configured,"unknown","Background registration diagnostic only; effective launch conditions and runtime are not verified. Use Login Items settings.");
        row.target=data.get("Identifier").filter(|s|s.as_str()!="(null)"&&clean(s)).cloned();
        rows.push(row);
    }
    let mut fields=BTreeMap::new();let mut rows=Vec::new();let mut scope=None;let mut item=false;let mut complete=true;let mut seen=false;
    for line in raw.lines().map(str::trim){
        if let Some(header)=line.strip_prefix("Records for UID "){
            flush(&mut fields,scope,&mut rows,&mut complete);item=false;
            let number=header.split_once(" : ").and_then(|(v,_)|v.parse::<i64>().ok());
            scope=match number{Some(n) if n==i64::from(uid)=>{seen=true;Some("user")},Some(0)=>{seen=true;Some("system")},Some(_)=>None,None=>{complete=false;None}};
            continue;
        }
        if scope.is_none(){continue}
        if line.strip_prefix('#').and_then(|v|v.strip_suffix(':')).is_some_and(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_digit())){
            flush(&mut fields,scope,&mut rows,&mut complete);item=true;continue;
        }
        if !item{continue}
        if let Some((key,value))=line.split_once(": "){
            if matches!(key,"UUID"|"Name"|"Identifier"|"Type"|"Disposition")&&fields.insert(key.to_owned(),value.to_owned()).is_some(){complete=false;}
        }
    }
    flush(&mut fields,scope,&mut rows,&mut complete);
    if !seen{return Err("No recognized current-user or system background-item diagnostic section.".into())}
    Ok((rows,complete))
}
pub fn background_items(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    #[cfg(target_os="macos")]{let raw=ctx.command(Path::new("/usr/bin/sfltool"),&["dumpbtm"])?;parse_background(&raw,unsafe{libc::geteuid()})}
    #[cfg(not(target_os="macos"))]{let _=ctx;Err("Background item diagnostics require macOS.".into())}
}
#[cfg(test)]mod background_tests{
 use super::*;
 #[test]fn only_current_and_system_scope_and_explicit_disposition(){
 let raw="Records for UID 501 : user\nItems:\n #1:\n UUID: 12345678-1234-1234-1234-123456789abc\n Name: Example\n Type: login item (0x1)\n Disposition: [enabled, disallowed, visible] (0x1)\n Identifier: com.example\n Embedded Item Identifiers:\n #1: other\nRecords for UID 502 : other\nItems:\n #1:\n UUID: 22345678-1234-1234-1234-123456789abc\n Name: Other\n Type: app (0x2)\nRecords for UID 0 : system\nItems:\n #1:\n UUID: 32345678-1234-1234-1234-123456789abc\n Name: System\n Type: daemon (0x4)\n Disposition: [disabled, allowed] (0x2)\n";
 let (rows,complete)=parse_background(raw,501).unwrap();assert!(complete);assert_eq!(rows.len(),2);assert_eq!(rows[0].configured,"unknown");assert_eq!(rows[1].configured,"disabled");assert!(rows.iter().all(|r|!r.can_toggle&&r.runtime=="unknown"));
 assert!(parse_background("unrecognized",501).is_err());
 }
}
