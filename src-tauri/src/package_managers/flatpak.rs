use super::*;
pub const ADAPTER:Adapter=Adapter{id:"flatpak",name:"Flatpak",os:"linux",executables:&["flatpak"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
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
    if !exact_ref(p){return Err("Flatpak requires exact installation scope and origin.".into());}
    let scope=if p.scope=="user"{"--user"}else{"--system"};
    let result=match action{
        "install"=>vec!["install",scope,"--noninteractive",&p.source,&p.id],
        "update"=>vec!["update",scope,"--noninteractive",&p.id],
        "uninstall"=>vec!["uninstall",scope,"--noninteractive",&p.id],
        _=>return Err("Unsupported Flatpak action.".into())
    };
    Ok(args(&result))
}
#[cfg(test)]mod mutation_tests{use super::*;#[test]fn no_data_deletion_and_exact_scope(){let p=package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity;assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["uninstall","--user","--noninteractive","app/org.foo.App/x86_64/stable"]));let system=PackageIdentity{scope:"system".into(),..p.clone()};assert_eq!(mutation_args(&system,"update").unwrap(),args(&["update","--system","--noninteractive","app/org.foo.App/x86_64/stable"]));assert!(mutation_args(&PackageIdentity{scope:"unknown".into(),..p},"update").is_err());}}

pub fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !exact_ref(p){return Err("Invalid exact Flatpak identity.".into());}
    let flag=format!("--{}",p.scope);
    let output=query(exe,&["list","--app",&flag,"--columns=ref:f,origin:f,version:f"])?;
    parse_observed(&output,p)
}
fn parse_observed(output:&str,p:&PackageIdentity)->Result<Option<String>,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=3{return Err("Unexpected Flatpak inventory format.".into());}
        let raw=fields[0].trim();
        let id=if raw.starts_with("app/"){raw.to_owned()}else{format!("app/{raw}")};
        if id!=p.id{continue;}
        if fields[1].trim()!=p.source{return Err("The same application ref is installed from another remote. Source switching is blocked.".into());}
        let version=fields[2].trim();
        if version.is_empty()||matched.is_some(){return Err("Flatpak installation state is ambiguous.".into());}
        matched=Some(version.to_owned());
    }
    Ok(matched)
}
#[cfg(test)]mod observed_tests{use super::*;#[test]fn no_cross_remote_migration(){let p=package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity;assert_eq!(parse_observed("org.foo.App/x86_64/stable\tflathub\t1",&p).unwrap(),Some("1".into()));assert!(parse_observed("org.foo.App/x86_64/stable\tother\t1",&p).is_err());assert!(parse_observed("org.foo.App/x86_64/stable\tflathub\t",&p).is_err());assert_eq!(parse_observed("",&p).unwrap(),None);}}

pub(super) fn installed_commit(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    if !exact_ref(p){return Err("Invalid exact Flatpak identity.".into());}
    let flag=format!("--{}",p.scope);
    let output=query(exe,&["info",&flag,"--show-commit",&p.id])?;
    let commit=output.trim();
    if commit.len()!=64||!commit.bytes().all(|b|b.is_ascii_hexdigit()){return Err("Flatpak commit identity is unavailable.".into());}
    Ok(commit.to_owned())
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if !exact_ref(p){return Err("Invalid exact Flatpak identity.".into());}
    let installed=observed(exe,p)?.ok_or("Flatpak installation could not be established.")?;
    let flag=format!("--{}",p.scope);
    let output=query(exe,&["remote-ls","--updates","--app",&flag,"--columns=ref:f,origin:f,version:f"])?;
    update_from_rows(&output,p,installed)
}
fn update_from_rows(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let mut matched=None;
    let mut foreign=false;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=3{return Err("Unexpected Flatpak update output.".into());}
        let raw=fields[0].trim();
        let id=if raw.starts_with("app/"){raw.to_owned()}else{format!("app/{raw}")};
        if id!=p.id{continue;}
        if fields[1].trim()!=p.source{foreign=true;continue;}
        if matched.is_some(){return Err("Flatpak returned ambiguous update records.".into());}
        let version=fields[2].trim();
        matched=Some(if version.is_empty(){None}else{Some(version.to_owned())});
    }
    Ok(UpdateCheck{state:if matched.is_some(){"available"}else if foreign{"unknown"}else{"current"},installed_version:Some(installed),candidate_version:matched.flatten()})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn commit_updates_and_source_identity(){
        let p=package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity;
        let row="org.foo.App/x86_64/stable\tflathub\t1";
        assert_eq!(update_from_rows(row,&p,"1".into()).unwrap().state,"available");
        assert_eq!(update_from_rows("org.foo.App/x86_64/stable\tother\t2",&p,"1".into()).unwrap().state,"unknown");
        assert!(update_from_rows(&format!("{row}\n{row}"),&p,"1".into()).is_err());
    }
}

pub(super) fn reviewed_update_commit(exe:&Path,p:&PackageIdentity,expected:&str)->Result<String,String>{
    if !exact_ref(p){return Err("Invalid exact Flatpak identity.".into());}
    let flag=format!("--{}",p.scope);
    let output=query(exe,&["remote-ls","--updates","--app",&flag,"--columns=ref:f,origin:f,version:f,commit:f"])?;
    update_commit_from_rows(&output,p,expected)
}
fn update_commit_from_rows(output:&str,p:&PackageIdentity,expected:&str)->Result<String,String>{
    let mut matched=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split('\t').collect();
        if fields.len()!=4{return Err("Unexpected Flatpak revision listing.".into());}
        let raw=fields[0].trim();
        let id=if raw.starts_with("app/"){raw.to_owned()}else{format!("app/{raw}")};
        if id!=p.id{continue;}
        let commit=fields[3].trim();
        if fields[1].trim()!=p.source||fields[2].trim()!=expected||commit.len()!=64||!commit.bytes().all(|b|b.is_ascii_hexdigit())||matched.is_some(){
            return Err("Flatpak update version or commit is ambiguous.".into());
        }
        matched=Some(commit.to_owned());
    }
    matched.ok_or("Exact Flatpak update commit is unavailable.".into())
}
#[cfg(test)]mod revision_tests{
    use super::*;
    #[test]fn exact_remote_commit_matches_reviewed_version(){
        let p=package("flatpak","flathub","user","app/org.foo.App/x86_64/stable","1").unwrap().identity;
        let commit="a".repeat(64);
        let row=format!("org.foo.App/x86_64/stable\tflathub\t2\t{commit}");
        assert_eq!(update_commit_from_rows(&row,&p,"2").unwrap(),commit);
        assert!(update_commit_from_rows(&row,&p,"3").is_err());
        assert!(update_commit_from_rows(&format!("{row}\n{row}"),&p,"2").is_err());
        assert!(update_commit_from_rows(&row.replace("flathub","other"),&p,"2").is_err());
    }
}
