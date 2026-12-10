//! Completed itch installations only, based on the public butler receipt schema.
use super::{Candidate,Scan,checked_relative_file,local_directory,valid_text};
use serde::Deserialize;
use std::{io::Read,path::Path};
const MAX_RECEIPT_BYTES:u64=512*1024;
const MAX_DECOMPRESSED:u64=2*1024*1024;
#[derive(Deserialize)]
struct Receipt{game:Game,upload:Upload,build:Option<Build>,files:Vec<String>}
#[derive(Deserialize)]
struct Game{id:u64,title:String}
#[derive(Deserialize)]
struct Upload{id:u64,#[serde(rename="type")] kind:String}
#[derive(Deserialize)]
#[serde(rename_all="camelCase")]
struct Build{id:u64,upload_id:u64,game_id:u64}
fn receipt(root:&Path,scan:&mut Scan<'_>)->Result<Receipt,String>{
    local_directory(root)?;
    let directory=root.join(".itch");
    local_directory(&directory)?;
    let path=directory.join("receipt.json.gz");
    #[cfg(target_os="linux")]
    crate::portable::appimage::validate_inventory_mount(&path)?;
    let file=crate::open_regular_file(&path)?;
    let size=file.metadata().map_err(|_|"Receipt unavailable.")?.len();
    if size==0||size>MAX_RECEIPT_BYTES||size>scan.remaining{return Err("Receipt size limit exceeded.".into());}
    scan.remaining-=size;
    let decoder=flate2::read::GzDecoder::new(file.take(size));
    let max=MAX_DECOMPRESSED.min(scan.remaining);
    let mut raw=Vec::new();
    decoder.take(max+1).read_to_end(&mut raw).map_err(|_|"Invalid compressed receipt.")?;
    if raw.len() as u64>max{return Err("Receipt decompression budget exceeded.".into());}
    scan.remaining-=raw.len() as u64;
    serde_json::from_slice(&raw).map_err(|_|"Invalid itch receipt.".into())
}
pub(super) fn candidate(root:&Path,scan:&mut Scan<'_>)->Result<Candidate,String>{
    let data=receipt(root,scan)?;
    if data.game.id==0||data.upload.id==0||!valid_text(&data.game.title,256)||data.upload.kind!="default"||data.files.is_empty()||data.files.len()>super::MAX_ENTRIES{
        return Err("Not a supported standalone itch application receipt.".into());
    }
    let build=match data.build{
        Some(b) if b.id>0&&b.game_id==data.game.id&&b.upload_id==data.upload.id=>Some(b.id.to_string()),
        Some(_)=>return Err("Itch build identity disagrees with receipt.".into()),
        None=>None,
    };
    // A stale receipt alone does not establish that its contents remain installed.
    // Review only exact receipt paths, never enumerate or execute the payload.
    let mut unique=std::collections::BTreeSet::new();
    for file in data.files{
        if scan.interrupted(){return Err("Itch payload review interrupted.".into());}
        scan.visited+=1;
        if file.split(['/', '\\']).next().is_some_and(|p|p.eq_ignore_ascii_case(".itch"))||!unique.insert(file.clone()){
            return Err("Unexpected itch receipt payload path.".into());
        }
        checked_relative_file(root,&file)?;
    }
    Ok(Candidate{product_id:format!("{}:{}",data.game.id,data.upload.id),name:data.game.title,path:root.into(),build})
}
