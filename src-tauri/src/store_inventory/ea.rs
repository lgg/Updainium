//! Explicit DiP distribution metadata, not EA/Origin account ownership.
use super::{Candidate,Scan,read_manifest,checked_relative_file,valid_text};
use quick_xml::{Reader,events::Event};
use std::{collections::BTreeSet,path::Path};

fn parse(raw:&str)->Result<(String,Vec<String>),String>{
    let mut reader=Reader::from_str(raw.trim_start_matches('\u{feff}'));
    let mut stack:Vec<Vec<u8>>=Vec::new();
    let mut ids=BTreeSet::new();
    let mut paths=BTreeSet::new();
    let mut field:Option<String>=None;
    let mut root_seen=false;
    let mut count=0usize;
    loop{
        count+=1;if count>32768{return Err("EA manifest event limit.".into());}
        match reader.read_event().map_err(|_|"Invalid EA XML.")?{
            Event::Start(e)=>{
                if field.is_some(){return Err("Nested EA identity or path.".into());}
                let name=e.name().as_ref().to_vec();
                if stack.is_empty(){
                    if root_seen||name.as_slice()!=b"DiPManifest"{return Err("Invalid EA manifest root.".into());}
                    root_seen=true;
                }
                stack.push(name);
                if stack.len()>32{return Err("EA manifest depth limit.".into());}
                if stack.len()==3&&stack[1].as_slice()==b"contentIDs"&&stack[2].as_slice()==b"contentID"||
                    stack.last().is_some_and(|p|p.as_slice()==b"filePath"){
                    field=Some(String::new());
                }
            },
            Event::Text(e)=>{
                if let Some(value)=&mut field{
                    let text=std::str::from_utf8(e.as_ref()).map_err(|_|"Invalid EA field.")?;
                    if value.len()+text.len()>1024{return Err("EA field limit.".into());}
                    value.push_str(text);
                }else if stack.is_empty()&&!e.as_ref().iter().all(|b|b.is_ascii_whitespace()){
                    return Err("Unexpected text outside EA manifest.".into());
                }
            },
            Event::End(e)=>{
                let name=stack.pop().ok_or("Unexpected EA manifest end.")?;
                if name.as_slice()!=e.name().as_ref(){return Err("Mismatched EA XML.".into());}
                if let Some(value)=field.take(){
                    let value=value.trim();
                    if name.as_slice()==b"contentID"{
                        if !valid_text(value,128)||!value.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b':'|b'_'|b'-'|b'.'))||ids.len()>=32{return Err("Invalid EA content identity.".into());}
                        ids.insert(value.to_owned());
                    }else if name.as_slice()==b"filePath"{
                        // Only literal install-relative payloads, never commands or external paths.
                        if let Some(relative)=value.strip_prefix("[INSTALLDIR]"){
                            let relative=relative.strip_prefix('\\').or_else(||relative.strip_prefix('/')).unwrap_or(relative);
                            if relative.to_ascii_lowercase().ends_with(".exe")&&valid_text(relative,1024){
                                if paths.len()>=128{return Err("EA payload limit.".into());}
                                paths.insert(relative.to_owned());
                            }
                        }
                    }
                }
            },
            Event::Empty(_) if field.is_some()||stack.is_empty()=>return Err("Unexpected EA empty element.".into()),
            Event::DocType(_)=>return Err("EA XML document types are unsupported.".into()),
            Event::GeneralRef(_) if field.is_some()=>return Err("EA identity and path entities are unsupported.".into()),
            Event::CData(_) if field.is_some()=>return Err("Unsupported EA identity or path encoding.".into()),
            Event::Eof=>break,
            _=>{},
        }
    }
    if !root_seen||!stack.is_empty()||ids.is_empty()||paths.is_empty(){return Err("Incomplete EA product evidence.".into());}
    // Multiple locale/edition content IDs form one stable exact identity set.
    Ok((ids.into_iter().collect::<Vec<_>>().join(","),paths.into_iter().collect()))
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    if scan.interrupted(){return Ok(vec![]);}
    scan.visited+=1;
    let result=(||{
        let raw=read_manifest(&root.join("__Installer/installerdata.xml"),&mut scan.remaining)?;
        let (product_id,paths)=parse(&raw)?;
        if product_id.len()>1024{return Err("EA content identity limit.".into());}
        let mut found=false;
        for path in paths{
            if scan.interrupted(){return Err("EA payload review interrupted.".into());}
            scan.visited+=1;
            if checked_relative_file(root,&path).is_ok(){found=true;break;}
        }
        if !found{return Err("EA application payload unavailable.".into());}
        let name=root.file_name().and_then(|v|v.to_str()).filter(|v|valid_text(v,256)).ok_or("Missing EA game name.")?;
        Ok(Candidate{product_id,name:name.into(),path:root.into(),build:None})
    })();
    Ok(vec![result])
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn exact_root_ids_and_literal_paths(){
        let raw=r"<DiPManifest><contentIDs><contentID>B</contentID><contentID>A</contentID></contentIDs><runtime><filePath>[INSTALLDIR]\Game.exe</filePath></runtime></DiPManifest>";
        assert_eq!(parse(raw).unwrap(),("A,B".into(),vec!["Game.exe".into()]));
        assert!(parse(&raw.replace("DiPManifest","Other")).is_err());
        assert!(parse(&raw.replace("B","&external;")).is_err());
        assert!(parse(&raw.replace("[INSTALLDIR]","C:")).is_err());
        assert!(parse(&format!("<!DOCTYPE DiPManifest>{raw}")).is_err());
    }
}
