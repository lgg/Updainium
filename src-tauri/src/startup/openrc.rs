use super::*;
use std::collections::{BTreeMap,BTreeSet};
fn parse(raw:&str)->(Vec<Entry>,bool){
    let mut services=BTreeMap::<String,BTreeSet<String>>::new();let mut complete=true;
    for line in raw.lines().filter(|l|!l.trim().is_empty()){
        let Some((id,levels))=line.split_once('|')else{complete=false;continue;};let id=id.trim();
        if !clean(id)||id.starts_with('-')||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){complete=false;continue;}
        let entry=services.entry(id.into()).or_default();for level in levels.split_whitespace(){if clean(level)&&level.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){entry.insert(level.into());}else{complete=false;}}
        if services.len()>MAX_ROWS{complete=false;break;}
    }
    let rows=services.into_iter().take(MAX_ROWS).map(|(id,levels)|readonly("openrc",&id,&id,"system","service","runlevel",if levels.is_empty(){"not-enabled"}else{"enabled"},"unknown",&format!("Runlevels: {}. Runtime and mutation ownership are not confirmed.",levels.into_iter().collect::<Vec<_>>().join(", ")))).collect();
    (rows,complete)
}
pub fn scan(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    let exe=["/sbin/rc-update","/usr/sbin/rc-update","/bin/rc-update"].iter().map(|p|Path::new(*p)).find(|p|p.is_file()).ok_or("OpenRC is not available.")?;
    let raw=ctx.command(exe,&["show","-v"])?;Ok(parse(&raw))
}
#[cfg(test)]mod tests{use super::*;#[test]fn preserves_runlevel_evidence(){let (rows,complete)=parse("net | default boot\nother |\n");assert!(complete);assert_eq!(rows[0].configured,"enabled");assert_eq!(rows[1].configured,"not-enabled");assert!(rows.iter().all(|r|!r.can_toggle));}}
