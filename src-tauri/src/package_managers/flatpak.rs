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

pub fn exact_ref(p:&PackageIdentity)->bool{
    valid_identity(p)&&p.manager=="flatpak"&&matches!(p.scope.as_str(),"user"|"system")&&
    p.id.starts_with("app/")&&p.id.split('/').count()==4&&p.id.split('/').all(|s|!s.is_empty()&&s.as_bytes()[0].is_ascii_alphanumeric())&&
    p.source.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))
}
pub fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for scope in ["user","system"]{
        let flag=format!("--{scope}");
        let raw=query(exe,&["remote-ls","--app",&flag,"--columns=ref:f,origin:f,version:f"])?;
        result.extend(parse(&raw,scope).into_iter().filter(|row|exact_ref(&row.identity)&&row.identity.id.to_ascii_lowercase().contains(term)));
    }
    result.sort_by(|a,b|(&a.identity.id,&a.identity.source,&a.identity.scope).cmp(&(&b.identity.id,&b.identity.source,&b.identity.scope)));
    if result.windows(2).any(|p|p[0].identity==p[1].identity&&p[0].version!=p[1].version){return Err("Search returned conflicting package versions.".into());}
    result.dedup_by(|a,b|a.identity==b.identity);
    if result.len()>500{return Err("Too many results; narrow the package ID search.".into());}
    Ok(result)
}
pub fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !exact_ref(p)||p.scope!="user"{return Err("Only exact per-user Flatpak operations are supported.".into());}
    let result=match action{
        "install"=>vec!["install","--user","--noninteractive",&p.source,&p.id],
        "update"=>vec!["update","--user","--noninteractive",&p.id],
        "uninstall"=>vec!["uninstall","--user","--noninteractive",&p.id],
        _=>return Err("Unsupported Flatpak action.".into())
    };
    Ok(args(&result))
}
#[cfg(test)]mod mutation_tests{use super::*;#[test]fn no_data_deletion_or_system_scope(){let p=package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity;assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["uninstall","--user","--noninteractive","app/org.foo.App/x86_64/stable"]));assert!(mutation_args(&PackageIdentity{scope:"system".into(),..p},"update").is_err());}}
