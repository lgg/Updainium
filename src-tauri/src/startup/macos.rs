use super::*;
use std::collections::BTreeMap;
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
    let mut rows=Vec::new();let mut complete=true;let mut visited=0;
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
            rows.push(readonly(adapter,&format!("{scope}/{label}"),label,scope,"service",trigger,configured,"unknown",limitation));
        }
    }Ok((rows,complete))
}
pub fn agents(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{let mut roots=Vec::new();if let Some(h)=home(){roots.push((h.join("Library/LaunchAgents"),"user"));}roots.push((PathBuf::from("/Library/LaunchAgents"),"system"));roots.push((PathBuf::from("/System/Library/LaunchAgents"),"os"));scan(ctx,"macos-launchagents",roots)}
pub fn daemons(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{scan(ctx,"macos-launchdaemons",vec![(PathBuf::from("/Library/LaunchDaemons"),"system"),(PathBuf::from("/System/Library/LaunchDaemons"),"os")])}

#[cfg(test)]mod tests{use super::*;
#[test]fn parses_exact_domain_overrides_without_inventing_defaults(){
 let result=parse_disabled("disabled services = {\n \"com.example.one\" => disabled\n \"com.example.two\" => enabled\n \"com.example.three\" => true\n}\n").unwrap();
 assert_eq!(result.get("com.example.one"),Some(&true));assert_eq!(result.get("com.example.two"),Some(&false));assert_eq!(result.get("missing"),None);
 assert!(parse_disabled("disabled services = {\n \"x\" => unknown\n}").is_err());
 assert!(parse_disabled("disabled services = {\n \"x\" => true\n \"x\" => false\n}").is_err());
 assert!(parse_disabled("disabled services = {\n \"x\" => true").is_err());
}}
