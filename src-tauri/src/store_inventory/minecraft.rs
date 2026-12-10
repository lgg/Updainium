//! Vanilla Java Edition client-cache evidence only. No account or profile files.
use super::{Candidate,Scan,local_directory,read_manifest,checked_relative_file,valid_text};
use serde::Deserialize;
use std::{fs,path::Path};
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Version{
    id:String,
    #[serde(rename="type")] kind:String,
    main_class:String,
    downloads:Downloads,
    #[serde(default)] inherits_from:Option<String>,
}
#[derive(Deserialize)]
struct Downloads{client:Download}
#[derive(Deserialize)]
struct Download{size:u64,sha1:String,url:String}
fn version_id(id:&str)->bool{
    valid_text(id,128)&&id.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)&&id.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'_'|b'-'))
}
fn parse(raw:&str,id:&str)->Result<Version,String>{
    let version:Version=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Unsupported Minecraft client metadata.")?;
    if !version_id(id)||version.id!=id||!matches!(version.kind.as_str(),"release"|"snapshot")||version.main_class!="net.minecraft.client.main.Main"||version.inherits_from.is_some(){return Err("Not a supported vanilla Minecraft client version.".into());}
    let download=&version.downloads.client;
    if download.size==0||download.size>256*1024*1024||download.sha1.len()!=40||!download.sha1.bytes().all(|b|b.is_ascii_digit()||matches!(b,b'a'..=b'f')){return Err("Invalid Minecraft client artifact metadata.".into());}
    let url=url::Url::parse(&download.url).map_err(|_|"Invalid Minecraft client artifact URL.")?;
    let expected=format!("/v1/objects/{}/client.jar",download.sha1);
    if url.scheme()!="https"||!matches!(url.host_str(),Some("piston-data.mojang.com"|"launcher.mojang.com"))||url.path()!=expected||!url.username().is_empty()||url.password().is_some()||url.port().is_some()||url.query().is_some()||url.fragment().is_some(){return Err("Unsupported Minecraft distribution metadata.".into());}
    Ok(version)
}
fn candidate(root:&Path,id:&str,scan:&mut Scan<'_>)->Result<Candidate,String>{
    if !version_id(id){return Err("Invalid Minecraft version directory.".into());}
    let path=root.join(id);local_directory(&path)?;
    let raw=read_manifest(&path.join(format!("{id}.json")),&mut scan.remaining)?;
    let version=parse(&raw,id)?;
    let jar=format!("{id}.jar");
    checked_relative_file(&path,&jar)?;
    let file=crate::open_regular_file(&path.join(&jar))?;
    if file.metadata().map_err(|_|"Minecraft client artifact unavailable.")?.len()!=version.downloads.client.size{return Err("Minecraft client cache is incomplete.".into());}
    // A matching-size cache and Mojang metadata do not prove integrity, account
    // ownership, selected profile, installed Java runtime or launch readiness.
    Ok(Candidate{product_id:"minecraft-java".into(),name:format!("Minecraft Java Edition {id}"),path,build:Some(id.into())})
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    let mut rows=Vec::new();
    for entry in fs::read_dir(root).map_err(|_|"Minecraft version directory unavailable.")?{
        if scan.interrupted(){break;}
        scan.visited+=1;
        let result=(||{
            let entry=entry.map_err(|_|"Minecraft version entry unavailable.")?;
            let name=entry.file_name();let id=name.to_str().ok_or("Invalid Minecraft version identity.")?;
            candidate(root,id,scan)
        })();rows.push(result);
    }
    Ok(rows)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn accepts_only_literal_vanilla_client_artifact_metadata(){
        let sha="a".repeat(40);
        let data=serde_json::json!({"id":"1.21.7","type":"release","mainClass":"net.minecraft.client.main.Main","downloads":{"client":{"size":32,"sha1":sha,"url":format!("https://piston-data.mojang.com/v1/objects/{sha}/client.jar")}}});
        assert!(parse(&data.to_string(),"1.21.7").is_ok());
        assert!(parse(&data.to_string(),"other").is_err());
        let mut bad=data.clone();bad["inheritsFrom"]="1.21.6".into();assert!(parse(&bad.to_string(),"1.21.7").is_err());
        let mut bad=data.clone();bad["downloads"]["client"]["url"]="https://example.test/client.jar".into();assert!(parse(&bad.to_string(),"1.21.7").is_err());
        assert!(parse(&data.to_string(),"../1.21.7").is_err());
    }
}
