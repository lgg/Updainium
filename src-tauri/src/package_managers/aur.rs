use super::*;
// Foreign packages in pacman's database are not proof of AUR provenance.
pub const ADAPTER:Adapter=Adapter{id:"aur",name:"AUR helper",os:"linux",executables:&["paru","yay"],inventory:None,search:Some(search),observe:None,update_check:None,mutation:None};
fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return Err("AUR search requires a literal package-name fragment.".into());}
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
        if !atom(id)||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return Err("Invalid AUR package ID.".into());}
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
