//! Read only the installation product record and the literal main payload path.
use super::{Candidate,Scan,read_manifest,checked_relative_file,local_directory,valid_text};
use serde::Deserialize;
use std::{fs,path::Path};
#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Product{product_id:String,installed_version:String,state:String}
#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Fuel{main:Main}
#[derive(Deserialize)]
#[serde(rename_all="PascalCase")]
struct Main{command:String}
fn candidate(root:&Path,name:&str,scan:&mut Scan<'_>)->Result<Candidate,String>{
    if !valid_text(name,255)||name.contains(['\\','/',':'])||matches!(name,"."|".."){return Err("Invalid Amazon application folder.".into());}
    let path=root.join(name);local_directory(&path)?;
    let raw=read_manifest(&root.join("__InstallData__").join(name).join("product_data.json"),&mut scan.remaining)?;
    let product:Product=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Amazon product record.")?;
    if !product.state.eq_ignore_ascii_case("installed")||!valid_text(&product.installed_version,256)||!valid_text(&product.product_id,128)||
        !product.product_id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'_'|b'-'|b'.'|b':')){
        return Err("Unconfirmed Amazon installed product.".into());
    }
    let raw=read_manifest(&path.join("fuel.json"),&mut scan.remaining)?;
    let fuel:Fuel=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Amazon payload record.")?;
    checked_relative_file(&path,&fuel.main.command)?;
    Ok(Candidate{product_id:product.product_id,name:name.into(),path,build:Some(product.installed_version)})
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    let metadata=root.join("__InstallData__");local_directory(&metadata)?;
    let entries=fs::read_dir(&metadata).map_err(|_|"Amazon product inventory unavailable.")?;
    let mut rows=Vec::new();
    for entry in entries{
        if scan.interrupted(){break;}
        scan.visited+=1;
        let result=(||{
            let entry=entry.map_err(|_|"Amazon product entry unavailable.")?;
            let name=entry.file_name();let name=name.to_str().ok_or("Invalid Amazon product folder name.")?;
            local_directory(&entry.path())?;
            candidate(root,name,scan)
        })();rows.push(result);
    }
    Ok(rows)
}
