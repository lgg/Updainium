use super::*;
pub const ADAPTER:Adapter=Adapter{id:"macports",name:"MacPorts",os:"macos",executables:&["port"],inventory:Some(list),search:Some(search),observe:None,update_check:Some(check_update),mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["installed"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split_whitespace();let id=c.next()?;let v=c.next()?.strip_prefix('@')?;if c.next()!=Some("(active)"){return None;}package("macports","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn active_only(){assert_eq!(parse("The following ports are currently installed:\n foo @1.0_0 (active)\n foo @0.9_0").len(),1);}}

fn valid_port(id:&str)->bool{atom(id)&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b))}
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !valid_port(term){return Err("MacPorts search requires a literal port name.".into());}
    let output=query(exe,&["search","--name","--line","--glob",&format!("*{term}*")])?;
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let mut cols=line.split('\t');
        let id=cols.next().unwrap_or("").trim();
        let version=cols.next().ok_or("Unexpected MacPorts line search output.")?.trim();
        let version=version.strip_prefix('@').unwrap_or(version);
        if valid_port(id)&&id.to_ascii_lowercase().contains(term){
            if let Some(row)=package("macports","local","system",id,version){result.push(row);}
        }
    }
    Ok(result)
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="macports"||p.source!="local"||p.scope!="system"||!valid_port(&p.id){return Err("Invalid MacPorts identity.".into());}
    let rows=list(exe)?;
    let mut matching=rows.into_iter().filter(|r|r.identity==*p);
    let installed=matching.next().ok_or("MacPorts installed state is unknown.")?.version;
    if matching.next().is_some(){return Err("MacPorts installed state is ambiguous.".into());}
    let output=query(exe,&["outdated",&p.id])?;
    let mut candidate=None;
    for line in output.lines(){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.first()!=Some(&p.id.as_str()){continue;}
        if fields.len()<4||fields[2]!="<"||fields[1].trim_start_matches('@')!=installed{return Err("MacPorts reported ambiguous version state.".into());}
        if candidate.replace(fields[3].trim_start_matches('@').to_owned()).is_some(){return Err("Ambiguous MacPorts update.".into());}
    }
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
