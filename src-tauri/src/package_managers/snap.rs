use super::*;
pub const ADAPTER:Adapter=Adapter{id:"snap",name:"Snap",os:"linux",executables:&["snap"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["list"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split_whitespace();let id=c.next()?;let version=c.next()?;let _revision=c.next()?;let channel=c.next()?;let _publisher=c.next()?;if id=="Name"||channel=="-" {return None;}package("snap",&format!("store:{channel}"),"system",id,version)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn channel(){let p=parse("Name Version Rev Tracking Publisher Notes\nfoo 1.0 12 latest/stable foo -");assert_eq!(p[0].identity.source,"store:latest/stable");}}
