use super::*;
pub const ADAPTER:Adapter=Adapter{id:"dnf",name:"DNF / RPM",os:"linux",executables:&["dnf5","dnf"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:None};
fn list(_exe:&Path)->Result<Vec<InstalledPackage>,String>{let rpm=runner::find(&["rpm"]).ok_or("RPM database reader is not available.")?;Ok(parse(&query(&rpm,&["-qa","--qf","%{NAME}\t%{EPOCHNUM}:%{VERSION}-%{RELEASE}\t%{ARCH}\n"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split('\t');let id=c.next()?;let v=c.next()?;let arch=c.next()?;package("dnf","rpmdb","system",&format!("{id}.{arch}"),v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn architecture(){assert_eq!(parse("foo\t0:1.0-1\tx86_64")[0].identity.id,"foo.x86_64");}}
