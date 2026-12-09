use super::*;
pub const ADAPTER:Adapter=Adapter{id:"macports",name:"MacPorts",os:"macos",executables:&["port"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["installed"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split_whitespace();let id=c.next()?;let v=c.next()?.strip_prefix('@')?;if c.next()!=Some("(active)"){return None;}package("macports","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn active_only(){assert_eq!(parse("The following ports are currently installed:\n foo @1.0_0 (active)\n foo @0.9_0").len(),1);}}
