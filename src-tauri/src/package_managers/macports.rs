use super::*;
pub const ADAPTER:Adapter=Adapter{id:"macports",name:"MacPorts",os:"macos",executables:&["port"],inventory:Some(list),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:Some(mutation_args)};
fn valid_port(id:&str)->bool{
    atom(id)&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b))&&
        !matches!(id.to_ascii_lowercase().as_str(),"all"|"current"|"active"|"inactive"|"installed"|"uninstalled"|"outdated"|"obsolete"|"requested"|"unrequested"|"leaves"|"rleaves"|"and"|"or"|"not")
}
fn exact_identity(p:&PackageIdentity)->bool{p.manager=="macports"&&p.source=="local"&&p.scope=="system"&&valid_port(&p.id)}
pub(super) fn version_base(version:&str)->Option<&str>{
    if version.len()>128||!version.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)||
        !version.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return None;}
    let base=version.split('+').next()?;
    let (_,revision)=base.rsplit_once('_')?;
    if revision.is_empty()||!revision.bytes().all(|b|b.is_ascii_digit()){return None;}
    Some(base)
}
#[derive(Debug)]
struct PortRecord{name:String,version:String,active:bool}
fn installed_rows(output:&str)->Result<Vec<PortRecord>,String>{
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        if matches!(line.trim(),"The following ports are currently installed:"|"No ports are installed."|"None of the specified ports are installed."){continue;}
        let fields:Vec<_>=line.split_whitespace().collect();
        if !(fields.len()==2||fields.len()==3&&fields[2]=="(active)"){return Err("Unexpected MacPorts installed inventory.".into());}
        let version=fields[1].strip_prefix('@').filter(|v|version_base(v).is_some()).ok_or("Invalid MacPorts installed version.")?;
        if !valid_port(fields[0]){continue;}
        result.push(PortRecord{name:fields[0].to_owned(),version:version.to_owned(),active:fields.len()==3});
        if result.len()>20_000{return Err("MacPorts inventory exceeds its limit.".into());}
    }
    Ok(result)
}
fn list(exe:&Path)->Result<Vec<InstalledPackage>,String>{
    let rows=installed_rows(&query(exe,&["-q","installed"])? )?;
    rows.into_iter().filter(|r|r.active).map(|r|package("macports","local","system",&r.name,&r.version).ok_or("Invalid MacPorts installed package.".into())).collect()
}
fn exact_installed_rows(exe:&Path,p:&PackageIdentity)->Result<Vec<PortRecord>,String>{
    if !exact_identity(p){return Err("Invalid exact MacPorts identity.".into());}
    let rows=installed_rows(&query(exe,&["-q","installed",&p.id])?)?;
    if rows.iter().any(|r|r.name!=p.id){return Err("MacPorts returned a different port identity.".into());}
    Ok(rows)
}
fn observe_rows(rows:&[PortRecord])->Result<Option<String>,String>{
    let mut active=rows.iter().filter(|r|r.active);
    let version=active.next().map(|r|r.version.clone());
    if active.next().is_some()||version.is_none()&&!rows.is_empty(){return Err("MacPorts has ambiguous or inactive-only installations.".into());}
    Ok(version)
}
fn observed(exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{observe_rows(&exact_installed_rows(exe,p)?)}
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !valid_port(term){return Err("MacPorts search requires a literal port name.".into());}
    let output=query(exe,&["search","--name","--line","--glob",&format!("*{term}*")])?;
    parse_search(&output,term)
}
fn parse_search(output:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        if line.starts_with("No match for ")&&line.ends_with(" found"){continue;}
        let fields:Vec<_>=line.splitn(4,'\t').collect();
        if fields.len()!=4{return Err("Unexpected MacPorts line search output.".into());}
        let id=fields[0].trim();
        if valid_port(id)&&id.to_ascii_lowercase().contains(term){
            let row=package("macports","local","system",id,fields[1].trim()).ok_or("Invalid MacPorts search record.")?;
            result.push(row);
        }
        if result.len()>500{return Err("Too many MacPorts search results.".into());}
    }
    Ok(result)
}
pub(super) fn exact_candidate(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    if !exact_identity(p){return Err("Invalid exact MacPorts identity.".into());}
    let output=query(exe,&["search","--name","--line","--exact",&p.id])?;
    let rows=parse_search(&output,&p.id.to_ascii_lowercase())?;
    if rows.len()!=1||rows[0].identity!=*p{return Err("Exact MacPorts candidate is unavailable.".into());}
    let version=rows[0].version.as_str();
    let revision=query(exe,&["-q","info","--index","--revision",&p.id])?;
    let revision=revision.trim();
    if revision.is_empty()||!revision.bytes().all(|b|b.is_ascii_digit()){return Err("MacPorts candidate revision is unavailable.".into());}
    let full=format!("{version}_{revision}");
    if version_base(&full)!=Some(full.as_str()){return Err("Invalid MacPorts candidate version.".into());}
    Ok(full)
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    let installed=observed(exe,p)?.ok_or("MacPorts installation is not active.")?;
    let output=query(exe,&["-q","outdated",&p.id])?;
    update_rows(&output,p,installed)
}
fn update_rows(output:&str,p:&PackageIdentity,installed:String)->Result<UpdateCheck,String>{
    let mut candidate=None;
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        if matches!(line.trim(),"None of the specified ports are outdated."|"No ports are installed."|"No installed ports are outdated."){continue;}
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.len()<4||fields[0]!=p.id||fields[2]!="<"||version_base(&installed)!=Some(fields[1].trim_start_matches('@')){return Err("MacPorts reported ambiguous or unsupported version state.".into());}
        let v=fields[3].trim_start_matches('@');
        if version_base(v)!=Some(v)||candidate.replace(v.to_owned()).is_some(){return Err("Ambiguous MacPorts update candidate.".into());}
    }
    Ok(UpdateCheck{state:if candidate.is_some(){"available"}else{"unknown"},installed_version:Some(installed),candidate_version:candidate})
}
pub(super) fn removal_allowed(exe:&Path,p:&PackageIdentity)->Result<(),String>{
    let rows=exact_installed_rows(exe,p)?;
    if rows.len()!=1||!rows[0].active{return Err("Remove or review inactive MacPorts versions in the native manager first.".into());}
    Ok(())
}
fn mutation_args(p:&PackageIdentity,action:&str)->Result<Vec<String>,String>{
    if !exact_identity(p)||p.id.eq_ignore_ascii_case("MacPorts"){return Err("Invalid or system-reserved MacPorts identity.".into());}
    let action=match action{"install"=>"install","update"=>"upgrade","uninstall"=>"uninstall",_=>return Err("Unsupported MacPorts action.".into())};
    Ok(args(&["-N",action,&p.id]))
}
#[cfg(test)]mod tests{
    use super::*;
    fn identity(id:&str)->PackageIdentity{PackageIdentity{manager:"macports".into(),source:"local".into(),scope:"system".into(),id:id.into()}}
    #[test]fn pseudo_ports_never_become_mutation_targets(){
        for id in ["all","ALL","installed","outdated","current","leaves","and","not","name:foo","--force"]{assert!(mutation_args(&identity(id),"uninstall").is_err());}
        assert_eq!(mutation_args(&identity("foo"),"update").unwrap(),args(&["-N","upgrade","foo"]));
    }
    #[test]fn inventory_and_variant_identity(){
        let rows=installed_rows("foo @1.0_0+ssl (active)\nfoo @0.9_0\n").unwrap();
        assert_eq!(observe_rows(&rows).unwrap(),Some("1.0_0+ssl".into()));
        assert!(observe_rows(&rows[1..]).is_err());
        assert_eq!(observe_rows(&[]).unwrap(),None);
        assert!(installed_rows("invalid diagnostic").is_err());
        assert_eq!(version_base("1.0_0+ssl"),Some("1.0_0"));
        assert_eq!(version_base("1.0"),None);
    }
    #[test]fn update_and_search(){
        let p=identity("foo");
        let u=update_rows("foo 1.0_0 < 2.0_1\n",&p,"1.0_0+ssl".into()).unwrap();
        assert_eq!(u.candidate_version,Some("2.0_1".into()));
        assert!(update_rows("bar 1.0_0 < 2.0_1\n",&p,"1.0_0".into()).is_err());
        assert_eq!(parse_search("foo\t2.0\ttest\tDescription\n","foo").unwrap().len(),1);
    }
}
