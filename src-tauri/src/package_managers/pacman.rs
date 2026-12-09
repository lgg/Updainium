use super::*;
pub const ADAPTER:Adapter=Adapter{id:"pacman",name:"Pacman",os:"linux",executables:&["pacman"],inventory:Some(list),search:None,observe:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["-Q"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let (id,v)=line.trim().split_once(' ')?;package("pacman","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn installed(){assert_eq!(parse("foo 1.0-1\nbar 2.0-3").len(),2);}}
