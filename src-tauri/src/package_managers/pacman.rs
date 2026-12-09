use super::*;
pub const ADAPTER:Adapter=Adapter{id:"pacman",name:"Pacman",os:"linux",executables:&["pacman"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{Ok(parse(&query(exe,&["-Q"])?))}
fn parse(text:&str)->Vec<InstalledPackage>{text.lines().filter_map(|line|{let (id,v)=line.trim().split_once(' ')?;package("pacman","local","system",id,v)}).collect()}
#[cfg(test)]mod tests{use super::*;#[test]fn installed(){assert_eq!(parse("foo 1.0-1\nbar 2.0-3").len(),2);}}

fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.manager!="pacman"||p.source!="local"||p.scope!="system"{return Err("Invalid Pacman identity.".into());}
    let rows=list(exe)?;
    let mut matches=rows.iter().filter(|r|r.identity==*p);
    let installed=matches.next().ok_or("Pacman installation is unknown.")?.version.clone();
    if matches.next().is_some(){return Err("Ambiguous Pacman installation.".into());}
    // Query existing sync databases only; never refresh or partially upgrade Arch.
    let (_,output)=runner::run_status(exe,&args(&["-Qu"]),Duration::from_secs(60),&[0,1])?;
    updates(&output,p,installed)
}
fn updates(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let mut candidate=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.len()!=4||fields[2]!="->"{return Err("Unexpected Pacman update output.".into());}
        if fields[0]!=p.id{continue;}
        if candidate.is_some()||fields[1]!=installed{return Err("Pacman installation changed or is ambiguous.".into());}
        candidate=Some(fields[3].to_owned());
    }
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
#[cfg(test)]mod update_tests{
    use super::*;
    #[test]fn native_upgrade_and_no_partial_upgrade(){
        let p=package("pacman","local","system","foo","1").unwrap().identity;
        assert_eq!(updates("foo 1 -> 2",&p,"1".into()).unwrap().state,"available");
        assert_eq!(updates("",&p,"1".into()).unwrap().state,"unknown");
        assert!(updates("foo 0 -> 2",&p,"1".into()).is_err());
    }
}

fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return Err("Pacman search requires a literal package-name fragment.".into());}
    let pattern=term.replace('.',r"\.").replace('+',r"\+");
    let (_,output)=runner::run_status(exe,&args(&["-Ss",&pattern]),Duration::from_secs(60),&[0,1])?;
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with(char::is_whitespace)){
        let mut fields=line.split_whitespace();
        let target=fields.next().ok_or("Invalid Pacman search row.")?;
        let (repo,id)=target.split_once('/').ok_or("Unexpected Pacman search output.")?;
        let version=fields.next().ok_or("Missing Pacman version.")?;
        if id.to_ascii_lowercase().contains(term){
            if let Some(row)=package("pacman",&format!("repo:{repo}"),"system",id,version){result.push(row);}
        }
    }
    Ok(result)
}

fn valid_local(p:&PackageIdentity)->bool{valid_identity(p)&&p.manager=="pacman"&&p.scope=="system"&&p.source=="local"&&p.id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+@".contains(&b))}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    if !valid_local(p){return Err("Exact Pacman local identity is required.".into());}
    observe_rows(&query(exe,&["-Q"])?,p)
}
fn observe_rows(output:&str,p:&PackageIdentity)->Result<Option<String>,String>{
    let mut version=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let (id,v)=line.split_once(' ').ok_or("Unexpected Pacman inventory output.")?;
        if package("pacman","local","system",id,v).is_none(){return Err("Invalid Pacman inventory row.".into());}
        if id==p.id&&version.replace(v.to_owned()).is_some(){return Err("Ambiguous Pacman inventory.".into());}
    }
    Ok(version)
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !valid_local(p)||action!="uninstall"{return Err("Only exact removal is supported; Arch installations and upgrades require a full system transaction.".into());}
    if matches!(p.id.as_str(),"pacman"|"glibc"|"filesystem"|"bash"|"systemd"|"linux"|"linux-lts"){return Err("System-critical package removal is not supported.".into());}
    Ok(args(&["-R","--noconfirm","--",&p.id]))
}
#[cfg(test)]mod mutation_tests{
    use super::*;
    #[test]fn refuses_partial_upgrade_and_dependency_cascade(){
        let p=package("pacman","local","system","foo","1").unwrap().identity;
        assert!(mutation_args(&p,"install").is_err());assert!(mutation_args(&p,"update").is_err());
        assert_eq!(mutation_args(&p,"uninstall").unwrap(),args(&["-R","--noconfirm","--","foo"]));
        assert_eq!(observe_rows("foo 1\nbar 2\n",&p).unwrap(),Some("1".into()));
        assert_eq!(observe_rows("bar 2\n",&p).unwrap(),None);
        assert!(observe_rows("unexpected",&p).is_err());
    }
}
