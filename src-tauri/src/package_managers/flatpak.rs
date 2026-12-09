use super::*;
pub const ADAPTER:Adapter=Adapter{id:"flatpak",name:"Flatpak",os:"linux",executables:&["flatpak"],inventory:Some(list)};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for scope in ["user","system"]{
        let flag=format!("--{scope}");
        result.extend(parse(&query(exe,&["list","--app",&flag,"--columns=ref:f,origin:f,version:f"])? ,scope));
    }
    Ok(result)
}
fn parse(text:&str,scope:&str)->Vec<InstalledPackage>{
    text.lines().filter_map(|line|{
        let mut c=line.split('\t');let raw=c.next()?.trim();let source=c.next()?.trim();let v=c.next()?.trim();
        let id=if raw.starts_with("app/"){raw.to_owned()}else{format!("app/{raw}")};
        if id.split('/').count()!=4{return None;}
        package("flatpak",source,scope,&id,v)
    }).collect()
}
#[cfg(test)]mod tests{use super::*;#[test]fn ref_and_scope(){let a=parse("org.foo.App/x86_64/stable\tflathub\t1.0\n","user");assert_eq!(a[0].identity.id,"app/org.foo.App/x86_64/stable");assert_eq!(a[0].identity.scope,"user");}}
