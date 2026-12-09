use super::*;
// Foreign packages in pacman's database are not proof of AUR provenance.
pub const ADAPTER:Adapter=Adapter{id:"aur",name:"AUR helper",os:"linux",executables:&["paru","yay"],inventory:Some(inventory),search:Some(search),observe:Some(observed),update_check:Some(check_update),mutation:None};
fn valid_name(id:&str)->bool{atom(id)&&id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+@".contains(&b))}
fn valid_record(p:&PackageIdentity)->bool{valid_identity(p)&&p.manager=="aur"&&p.scope=="system"&&matches!(p.source.as_str(),"aur"|"foreign")&&valid_name(&p.id)}
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !valid_name(term){return Err("AUR search requires a literal package-name fragment.".into());}
    let pattern=term.replace('.',r"\.").replace('+',r"\+");
    let (code,output)=runner::run_status(exe,&args(&["-Ssa",&pattern]),Duration::from_secs(60),&[0,1])?;
    if code!=0&&!output.trim().is_empty(){return Err("AUR helper returned an incomplete search result.".into());}
    parse_search(&output,term)
}
fn parse_search(output:&str,term:&str)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with(char::is_whitespace)){
        let mut fields=line.split_whitespace();
        let target=fields.next().ok_or("Invalid AUR search row.")?;
        let id=target.strip_prefix("aur/").ok_or("AUR helper returned an unsupported search result or diagnostic.")?;
        let version=fields.next().ok_or("Missing AUR version.")?;
        if !atom(id)||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+@".contains(&b)){return Err("Invalid AUR package ID.".into());}
        if id.to_ascii_lowercase().contains(term){
            result.push(package("aur","aur","system",id,version).ok_or("Invalid AUR result.")?);
        }
        if result.len()>500{return Err("Too many AUR results; narrow the query.".into());}
    }
    Ok(result)
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn only_exact_aur_catalog_rows_are_accepted(){
        let rows=parse_search("aur/example-git 1.0.r2-1 (+1 0.00)\n    Description\n","example").unwrap();
        assert_eq!(rows[0].identity.id,"example-git");
        assert!(parse_search("core/example 1\n","example").is_err());
        assert!(parse_search("aur/example\n","example").is_err());
        assert!(parse_search("unexpected diagnostic","example").is_err());
        assert!(parse_search("","example").unwrap().is_empty());
    }
}

fn parse_local(output:&str)->Result<Vec<InstalledPackage>,String>{
    let mut result=vec![];
    let mut seen=std::collections::HashSet::new();
    for line in output.lines().filter(|l|!l.trim().is_empty()){
        let fields:Vec<_>=line.split_whitespace().collect();
        if fields.len()!=2||!valid_name(fields[0])||!seen.insert(fields[0]){return Err("Invalid or ambiguous Pacman local inventory.".into());}
        result.push(package("aur","foreign","system",fields[0],fields[1]).ok_or("Invalid foreign package row.")?);
        if result.len()>20_000{return Err("Foreign package inventory exceeds its limit.".into());}
    }
    Ok(result)
}
fn local_rows(foreign:bool)->Result<Vec<InstalledPackage>,String>{
    let pacman=runner::find(&["pacman"]).ok_or("Pacman local inventory is unavailable.")?;
    let (code,output)=runner::run_status(&pacman,&args(&[if foreign{"-Qm"}else{"-Q"}]),Duration::from_secs(60),&[0,1])?;
    if code!=0&&!output.trim().is_empty(){return Err("Incomplete Pacman inventory.".into());}
    parse_local(&output)
}
fn inventory(_exe:&Path)->Result<Vec<InstalledPackage>,String>{local_rows(true)}
fn installed_foreign(p:&PackageIdentity)->Result<Option<String>,String>{
    if !valid_record(p){return Err("Invalid AUR or foreign package identity.".into());}
    let installed=local_rows(false)?.into_iter().find(|row|row.identity.id==p.id);
    let Some(installed)=installed else{return Ok(None);};
    let foreign=local_rows(true)?.into_iter().find(|row|row.identity.id==p.id);
    if foreign.as_ref().map(|row|row.version.as_str())!=Some(installed.version.as_str()){
        return Err("The installed package is not an unambiguous foreign package; source switching is blocked.".into());
    }
    Ok(Some(installed.version))
}
fn observed(_exe:&Path,p:&PackageIdentity)->Result<Option<String>,String>{
    let version=installed_foreign(p)?;
    if p.source=="aur"&&version.is_some(){
        return Err("An installed foreign package matches this catalog ID, but AUR provenance is unknown. Import the foreign inventory record separately.".into());
    }
    Ok(version)
}
fn exact_catalog(exe:&Path,p:&PackageIdentity)->Result<String,String>{
    if !valid_record(p){return Err("Invalid AUR review target.".into());}
    let mut matches=search(exe,&p.id.to_ascii_lowercase())?.into_iter().filter(|row|row.identity.id==p.id);
    let row=matches.next().ok_or("Exact AUR catalog entry not found.")?;
    if matches.next().is_some(){return Err("Ambiguous AUR catalog candidate.".into());}
    Ok(row.version)
}
fn check_update(exe:&Path,p:&PackageIdentity)->Result<UpdateCheck,String>{
    if p.source!="foreign"{return Err("Only imported foreign package records have an observable installed version.".into());}
    let installed=installed_foreign(p)?.ok_or("Foreign package is not installed.")?;
    let candidate=exact_catalog(exe,p)?;
    let compare=runner::find(&["vercmp"]).ok_or("Arch native version comparison is unavailable.")?;
    let value=query(&compare,&[&candidate,&installed])?;
    let value=value.trim().parse::<i32>().map_err(|_|"Invalid native version comparison.")?;
    // A newer catalog version is informational, not verified ownership or an automatic update.
    Ok(UpdateCheck{state:"unknown",installed_version:Some(installed),candidate_version:(value>0).then_some(candidate)})
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ReviewCommand{program:String,command:Vec<String>,candidate:String,installed_version:Option<String>}
pub(super) fn review(exe:&Path,p:&PackageIdentity)->Result<ReviewCommand,String>{
    let installed_version=installed_foreign(p)?;
    let candidate=exact_catalog(exe,p)?;
    let helper=exe.file_name().and_then(|name|name.to_str()).ok_or("Unsupported AUR helper path.")?;
    let command=review_args(helper,&p.id)?;
    Ok(ReviewCommand{program:helper.to_owned(),command,candidate,installed_version})
}
fn review_args(helper:&str,id:&str)->Result<Vec<String>,String>{
    if !valid_name(id){return Err("Invalid AUR package name.".into());}
    let mut command=match helper{
        "yay"=>args(&["-S","--aur","--diffmenu","--editmenu","--noanswerdiff","--noansweredit","--confirm"]),
        "paru"=>args(&["-S","--aur","--review","--nouseask","--confirm"]),
        _=>return Err("Unsupported AUR helper.".into())
    };
    command.extend(args(&["--",id]));
    Ok(command)
}
#[cfg(test)]mod foreign_tests{
    use super::*;
    #[test]fn foreign_inventory_never_claims_aur_provenance(){
        let rows=parse_local("example-git 1.0.r3-1\nother 2-1\n").unwrap();
        assert_eq!(rows[0].identity.source,"foreign");
        assert_eq!(rows[0].identity.manager,"aur");
        assert!(parse_local("foo 1\nfoo 2\n").is_err());
        assert!(parse_local("unexpected output format").is_err());
    }
    #[test]fn manual_review_is_exact_and_requires_native_review(){
        let yay=review_args("yay","example-git").unwrap();
        assert!(yay.contains(&"--diffmenu".into())&&yay.contains(&"--editmenu".into()));
        let paru=review_args("paru","example-git").unwrap();
        assert!(paru.contains(&"--review".into()));
        for args in [yay,paru]{assert!(!args.contains(&"--noconfirm".into()));assert_eq!(args.last().unwrap(),"example-git");}
        assert!(review_args("yay","--sysupgrade").is_err());
        assert!(review_args("other","foo").is_err());
    }
}
