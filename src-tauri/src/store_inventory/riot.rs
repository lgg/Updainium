//! Narrow Riot product settings reader. No general YAML evaluation or client/account API.
use super::{Candidate,Scan,local_directory,read_manifest,checked_relative_file,valid_text};
use std::path::{Path,PathBuf};
const PRODUCTS:&[(&str,&str,&[&str])]=&[
    ("league_of_legends.live","League of Legends",&["LeagueClient.exe","Game/League of Legends.exe"]),
    ("league_of_legends.pbe","League of Legends PBE",&["LeagueClient.exe","Game/League of Legends.exe"]),
    ("valorant.live","VALORANT",&["VALORANT.exe","ShooterGame/Binaries/Win64/VALORANT-Win64-Shipping.exe"]),
];
fn install_path(raw:&str)->Result<PathBuf,String>{
    let mut found=None;
    for line in raw.trim_start_matches('\u{feff}').lines(){
        let line=line.trim_start();
        let Some((key,value))=line.split_once(':') else{continue;};
        if key.trim_end()!="product_install_full_path"{continue;}
        if found.is_some(){return Err("Ambiguous Riot installation path.".into());}
        // Riot writes a double-quoted scalar with either forward slashes or
        // JSON-compatible escaped backslashes. Reject unsupported YAML syntax.
        let value:String=serde_json::from_str(value.trim()).map_err(|_|"Unsupported Riot installation path format.")?;
        if !valid_text(&value,4096){return Err("Invalid Riot installation path.".into());}
        found=Some(PathBuf::from(value));
    }
    found.ok_or("Missing Riot installation path.".into())
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    let mut rows=Vec::new();
    for &(id,name,payloads) in PRODUCTS{
        if scan.interrupted(){break;}
        scan.visited+=1;
        let folder=root.join(id);
        if super::validate_file_mount(&folder).is_err(){rows.push(Err("Unsupported Riot product filesystem.".into()));continue;}
        match std::fs::symlink_metadata(&folder){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(_)=>{rows.push(Err("Riot product directory unavailable.".into()));continue;},
            Ok(_)=>{},
        }
        let result=(||{
            local_directory(&folder)?;
            let raw=read_manifest(&folder.join(format!("{id}.product_settings.yaml")),&mut scan.remaining)?;
            let path=install_path(&raw)?;
            local_directory(&path)?;
            for payload in payloads{checked_relative_file(&path,payload)?;}
            Ok(Candidate{product_id:id.into(),name:name.into(),path,build:None})
        })();
        rows.push(result);
    }
    Ok(rows)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn parses_only_unique_literal_path(){
        assert_eq!(install_path("install:\n  globals:\n    product_install_full_path: \"D:/Riot Games/VALORANT/live\"\n").unwrap(),PathBuf::from("D:/Riot Games/VALORANT/live"));
        assert!(install_path("product_install_full_path: &anchor /tmp").is_err());
        assert!(install_path("product_install_full_path: \"a\"\nproduct_install_full_path: \"b\"").is_err());
        assert!(install_path("product_install_full_path: \"a\\n\"").is_err());
        assert!(install_path("product_install_root: \"a\"").is_err());
    }
}
