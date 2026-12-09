use super::*;
pub const ADAPTER:Adapter=Adapter{id:"apt",name:"APT / dpkg",os:"linux",executables:&["dpkg-query"],inventory:Some(list),search:None,observe:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["-W","-f=${binary:Package}\t${Version}\t${db:Status-Abbrev}\n"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let mut c=line.split('\t');let id=c.next()?;let v=c.next()?;let status=c.next()?;if !status.starts_with("ii"){return None;}package("apt","dpkg","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn installed_only(){let a=parse("foo:amd64\t1:2.0\tii \nbar\t1\trc ");assert_eq!(a.len(),1);assert_eq!(a[0].identity.id,"foo:amd64");}}
