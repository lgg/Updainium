use super::*;
use std::collections::{BTreeMap,BTreeSet};
fn parse(raw:&str)->(Vec<Entry>,bool){
    let mut services=BTreeMap::<String,BTreeSet<String>>::new();let mut complete=true;let mut ambiguous=BTreeSet::<String>::new();
    for line in raw.lines().filter(|l|!l.trim().is_empty()){
        let Some((id,levels))=line.split_once('|')else{complete=false;continue;};let id=id.trim();
        if !clean(id)||id.starts_with('-')||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){complete=false;continue;}
        if ambiguous.contains(id){complete=false;continue;}
        if services.contains_key(id){services.remove(id);ambiguous.insert(id.into());complete=false;continue;}
        let mut entry=BTreeSet::new();let mut valid=true;
        for level in levels.split_whitespace(){if clean(level)&&!level.starts_with('-')&&level.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)){entry.insert(level.into());}else{valid=false;}}
        if valid{services.insert(id.into(),entry);}else{ambiguous.insert(id.into());complete=false;}
        if services.len()+ambiguous.len()>MAX_ROWS{complete=false;break;}
    }
    let rows=services.into_iter().take(MAX_ROWS).map(|(id,levels)|readonly("openrc",&id,&id,"system","service","runlevel",if levels.is_empty(){"not-enabled"}else{"enabled"},"unknown",&format!("Runlevels: {}. Runtime and mutation ownership are not confirmed.",levels.into_iter().collect::<Vec<_>>().join(", ")))).collect();
    (rows,complete)
}
pub fn scan(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    let exe=["/sbin/rc-update","/usr/sbin/rc-update","/bin/rc-update"].iter().map(|p|Path::new(*p)).find(|p|p.is_file()).ok_or("OpenRC is not available.")?;
    let raw=ctx.command(exe,&["show","-v"])?;Ok(parse(&raw))
}
#[cfg(test)]mod tests{use super::*;#[test]fn preserves_runlevel_evidence(){let (rows,complete)=parse("net | default boot\nother |\n");assert!(complete);assert_eq!(rows[0].configured,"enabled");assert_eq!(rows[1].configured,"not-enabled");assert!(rows.iter().all(|r|!r.can_toggle));}}

#[cfg(test)]mod ambiguity_tests{use super::*;#[test]fn ambiguous_and_malformed_services_are_not_reported_as_enabled(){let (rows,complete)=parse("net | default\nnet |\nnet | boot\nbad | -bad\ngood | default\n");assert!(!complete);assert_eq!(rows.len(),1);assert_eq!(rows[0].name,"good");}}
