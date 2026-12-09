use super::*;
// Foreign packages in pacman's database are not proof of AUR provenance.
pub const ADAPTER:Adapter=Adapter{id:"aur",name:"AUR helper",os:"linux",executables:&["paru","yay"],inventory:None,search:Some(search),observe:None,update_check:None,mutation:None};

fn search(exe:&Path,term:&str)->Result<Vec<InstalledPackage>,String>{
    if !atom(term)||!term.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-+".contains(&b)){return Err("AUR search requires a literal package-name fragment.".into());}
    let pattern=term.replace('.',r"\.").replace('+',r"\+");
    // Restrict search to AUR and do not install helpers or run builds.
    let (_,output)=runner::run_status(exe,&args(&["-Ssa",&pattern]),Duration::from_secs(60),&[0,1])?;
    let mut result=vec![];
    for line in output.lines().filter(|l|!l.trim().is_empty()&&!l.starts_with(char::is_whitespace)){
        let mut fields=line.split_whitespace();
        let target=fields.next().ok_or("Invalid AUR search row.")?;
        let Some(id)=target.strip_prefix("aur/") else{continue};
        let version=fields.next().ok_or("Missing AUR version.")?;
        if id.to_ascii_lowercase().contains(term){
            if let Some(row)=package("aur","aur","system",id,version){result.push(row);}
        }
    }
    Ok(result)
}
