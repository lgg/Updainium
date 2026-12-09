use super::*;
use std::collections::BTreeMap;
fn parse(files:&str,units:&str,scope:&str)->(Vec<Entry>,bool){
    let adapter=if scope=="user"{"systemd-user"}else{"systemd-system"};
    let mut runtime=BTreeMap::new();let mut partial=false;
    for line in units.lines().filter(|l|!l.trim().is_empty()){
        let parts:Vec<_>=line.split_whitespace().collect();
        if parts.len()<4{partial=true;continue;}
        runtime.insert(parts[0],parts[2]);
    }
    let mut entries=Vec::new();
    for line in files.lines().filter(|l|!l.trim().is_empty()){
        let mut parts=line.split_whitespace();let (Some(id),Some(configured))=(parts.next(),parts.next())else{partial=true;continue;};
        if !clean(id)||![".service",".timer",".socket",".path"].iter().any(|s|id.ends_with(s)){partial=true;continue;}
        let kind=if id.ends_with(".service"){"service"}else{"activation"};
        entries.push(readonly(adapter,id,id,scope,kind,if kind=="service"{"native"}else{"trigger"},configured,runtime.remove(id).unwrap_or("unknown"),"Native unit dependencies, protection and ownership require review; changes not supported."));
        if entries.len()>=MAX_ROWS{return(entries,false);}
    }
    for (id,state) in runtime{if clean(id){entries.push(readonly(adapter,id,id,scope,"service","native","unknown",state,"Runtime-only unit; configuration not confirmed."));}}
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
#[cfg(test)]mod tests{use super::*;#[test]fn configuration_is_separate_from_runtime(){let (r,c)=parse("a.service disabled enabled\nb.service static -\nc.timer enabled enabled\n","a.service loaded active running A\nb.service loaded inactive dead B\n","user");assert!(c);assert_eq!((&r[0].configured[..],&r[0].runtime[..]),("disabled","active"));assert_eq!(r[1].configured,"static");assert_eq!(r[2].kind,"activation");assert!(r.iter().all(|e|!e.can_toggle));}}
