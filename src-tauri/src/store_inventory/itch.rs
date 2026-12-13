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
fn decode_bounded(mut reader:impl Read,remaining:&mut u64,mut interrupted:impl FnMut()->bool)->Result<Vec<u8>,String>{
    let mut raw=Vec::new();
    let mut buffer=[0u8;16384];
    loop{
        if interrupted(){return Err("Receipt decompression interrupted.".into());}
        let admitted=(*remaining).min(MAX_DECOMPRESSED+1-raw.len() as u64).min(buffer.len() as u64);
        if admitted==0{return Err("Receipt decompression byte limit exceeded.".into());}
        *remaining-=admitted;
        let n=reader.read(&mut buffer[..admitted as usize]).map_err(|_|"Invalid compressed receipt.")?;
        *remaining+=admitted-n as u64;
        if n==0{return Ok(raw);}
        raw.extend_from_slice(&buffer[..n]);
        if raw.len() as u64>MAX_DECOMPRESSED{return Err("Receipt decompression byte limit exceeded.".into());}
    }
}
fn receipt(root:&Path,scan:&mut Scan<'_>)->Result<Receipt,String>{
    local_directory(root)?;
    let directory=root.join(".itch");
    local_directory(&directory)?;
    let path=directory.join("receipt.json.gz");
    super::validate_file_mount(&path)?;
    let file=crate::open_regular_file(&path)?;
    let before=file.metadata().map_err(|_|"Receipt unavailable.")?;
    let size=before.len();
    if size==0||size>MAX_RECEIPT_BYTES||size>scan.remaining{return Err("Receipt size limit exceeded.".into());}
    scan.remaining-=size;
    let decoder=flate2::read::GzDecoder::new((&file).take(size));
    let cancel=scan.cancel;let deadline=scan.deadline;
    let raw=decode_bounded(decoder,&mut scan.remaining,||cancel.load(std::sync::atomic::Ordering::Acquire)||std::time::Instant::now()>=deadline)?;
    local_directory(&directory)?;super::validate_file_mount(&path)?;
    if !crate::regular_file_unchanged(&path,&file,&before){return Err("Receipt changed during reading.".into());}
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

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn decompression_budget_charges_failed_and_excess_streams(){
        struct Broken{first:bool}
        impl Read for Broken{fn read(&mut self,out:&mut [u8])->std::io::Result<usize>{if self.first{self.first=false;out[0]=1;Ok(1)}else{Err(std::io::Error::other("broken"))}}}
        let mut budget=100;
        assert!(decode_bounded(Broken{first:true},&mut budget,||false).is_err());
        assert_eq!(budget,0);
        let mut budget=MAX_DECOMPRESSED+2;
        assert!(decode_bounded(std::io::repeat(0),&mut budget,||false).is_err());
        assert_eq!(budget,1);
        let mut budget=MAX_DECOMPRESSED+1;
        assert_eq!(decode_bounded(std::io::repeat(0).take(MAX_DECOMPRESSED),&mut budget,||false).unwrap().len() as u64,MAX_DECOMPRESSED);
        assert_eq!(budget,1);
        let mut budget=100;
        assert!(decode_bounded(std::io::repeat(0),&mut budget,||true).is_err());
        assert_eq!(budget,100);
    }
}
