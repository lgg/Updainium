use super::*;
pub const ADAPTER:Adapter=Adapter{id:"chocolatey",name:"Chocolatey",os:"windows",executables:&["choco.exe"],inventory:Some(list),search:None,observe:None,update_check:None,mutation:None};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{
    let version=query(exe,&["--version"])?;
    let major=version.trim().split('.').next().and_then(|v|v.parse::<u32>().ok()).ok_or("Unknown Chocolatey version.")?;
    let output=if major>=2{query(exe,&["list","--limit-output"])?}else{query(exe,&["list","--local-only","--limit-output"])?};
    Ok(parse(&output))
}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let (id,v)=line.trim().split_once('|')?;package("chocolatey","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn local_inventory(){assert_eq!(parse("foo|1.2\nbar|2.0\n2 packages installed").len(),2);}}
