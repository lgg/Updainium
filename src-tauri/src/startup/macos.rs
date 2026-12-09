use super::*;
fn scan(ctx:&Context<'_>,adapter:&str,roots:Vec<(PathBuf,&str)>)->Result<(Vec<Entry>,bool),String>{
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
            rows.push(readonly(adapter,&format!("{scope}/{label}"),label,scope,"service",trigger,"unknown","unknown","Definition only; effective launchd override, runtime and approval are not confirmed."));
        }
    }Ok((rows,complete))
}
pub fn agents(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{let mut roots=Vec::new();if let Some(h)=home(){roots.push((h.join("Library/LaunchAgents"),"user"));}roots.push((PathBuf::from("/Library/LaunchAgents"),"system"));roots.push((PathBuf::from("/System/Library/LaunchAgents"),"os"));scan(ctx,"macos-launchagents",roots)}
pub fn daemons(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{scan(ctx,"macos-launchdaemons",vec![(PathBuf::from("/Library/LaunchDaemons"),"system"),(PathBuf::from("/System/Library/LaunchDaemons"),"os")])}
