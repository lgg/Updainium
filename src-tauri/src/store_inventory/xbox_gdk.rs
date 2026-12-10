//! Microsoft GDK package association only. A loose manifest and payload do
//! not establish store ownership, Xbox account membership or update authority.
use super::{Candidate,Scan,read_manifest,checked_relative_file,valid_text};
use quick_xml::{Reader,events::{BytesStart,Event}};
use sha2::{Digest,Sha256};
use std::{collections::{BTreeMap,BTreeSet},path::Path};
struct Product{id:String,version:Option<String>,executables:BTreeSet<String>}
fn attrs(element:&BytesStart<'_>)->Result<BTreeMap<Vec<u8>,String>,String>{
    let mut fields=BTreeMap::new();
    for attribute in element.attributes(){
        let a=attribute.map_err(|_|"Invalid GDK XML attribute.")?;
        if fields.len()>=64{return Err("GDK attribute limit.".into());}
        let value=std::str::from_utf8(a.value.as_ref()).map_err(|_|"Invalid GDK XML attribute.")?;
        // Never expand entities in identity and payload evidence.
        if value.len()>1024||value.contains('&')||fields.insert(a.key.as_ref().to_vec(),value.to_owned()).is_some(){return Err("Unsupported GDK XML attribute.".into());}
    }
    Ok(fields)
}
fn parse(raw:&str)->Result<Product,String>{
    let mut reader=Reader::from_str(raw.trim_start_matches('\u{feff}'));
    let mut stack:Vec<Vec<u8>>=Vec::new();
    let mut root_seen=false;let mut identity=None;let mut executables=BTreeSet::new();
    for _ in 0..32768{
        let event=reader.read_event().map_err(|_|"Invalid GDK XML.")?;
        match event{
            Event::Start(ref element)|Event::Empty(ref element)=>{
                let name=element.name().as_ref().to_vec();
                if stack.is_empty(){
                    if root_seen||name.as_slice()!=b"Game"||matches!(&event,Event::Empty(_)){return Err("Invalid GDK game root.".into());}
                    root_seen=true;
                }else if stack.len()==1&&matches!(name.as_slice(),b"AllowedProducts"|b"TargetDeviceFamilyForDLC"|b"PublisherContentBaseProduct"){
                    return Err("GDK dependent content is not a standalone application.".into());
                }else if stack.len()==1&&name.as_slice()==b"Identity"{
                    if identity.is_some(){return Err("Duplicate GDK identity.".into());}
                    let a=attrs(element)?;
                    let name=a.get(b"Name".as_slice()).filter(|v|valid_text(v,50)&&v.bytes().all(|b|b.is_ascii_alphanumeric()||matches!(b,b'.'|b'-'))).ok_or("Missing GDK package name.")?;
                    let publisher=a.get(b"Publisher".as_slice()).filter(|v|valid_text(v,256)&&v.starts_with("CN=")).ok_or("Missing GDK publisher identity.")?;
                    let version=a.get(b"Version".as_slice()).cloned().filter(|v|v.split('.').count()==4&&v.split('.').all(|part|!part.is_empty()&&part.bytes().all(|b|b.is_ascii_digit())&&part.parse::<u16>().is_ok()));
                    if a.contains_key(b"Version".as_slice())&&version.is_none(){return Err("Invalid GDK package version.".into());}
                    let id=format!("{}:{:x}",name,Sha256::digest(publisher.as_bytes()));
                    identity=Some((id,version));
                }else if stack.len()==2&&stack[1].as_slice()==b"ExecutableList"&&name.as_slice()==b"Executable"{
                    let a=attrs(element)?;
                    let dev=match a.get(b"IsDevOnly".as_slice()).map(String::as_str){Some("true")=>true,Some("false")|None=>false,_=>return Err("Unknown GDK executable mode.".into())};
                    if !dev&&a.get(b"TargetDeviceFamily".as_slice()).map(String::as_str)==Some("PC"){
                        let payload=a.get(b"Name".as_slice()).filter(|v|valid_text(v,1024)&&v.to_ascii_lowercase().ends_with(".exe")).ok_or("Invalid GDK executable.")?;
                        if executables.len()>=128{return Err("GDK payload limit.".into());}
                        executables.insert(payload.clone());
                    }
                }
                if matches!(&event,Event::Start(_)){
                    stack.push(name);
                    if stack.len()>32{return Err("GDK XML depth limit.".into());}
                }
            },
            Event::End(element)=>{
                if stack.pop().as_deref()!=Some(element.name().as_ref()){return Err("Mismatched GDK XML.".into());}
            },
            Event::DocType(_)=>return Err("GDK document types are unsupported.".into()),
            Event::Text(text) if stack.is_empty()&&!text.as_ref().iter().all(|b|b.is_ascii_whitespace())=>return Err("Unexpected text outside GDK manifest.".into()),
            Event::Eof=>{
                if !root_seen||!stack.is_empty()||executables.is_empty(){return Err("Incomplete GDK game evidence.".into());}
                let (id,version)=identity.ok_or("Missing GDK identity.")?;
                return Ok(Product{id,version,executables});
            },
            _=>{},
        }
    }
    Err("GDK XML event limit.".into())
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    if scan.interrupted(){return Ok(vec![]);}
    scan.visited+=1;
    let result=(||{
        let product=parse(&read_manifest(&root.join("MicrosoftGame.config"),&mut scan.remaining)?)?;
        for payload in &product.executables{
            if scan.interrupted(){return Err("GDK payload review interrupted.".into());}
            scan.visited+=1;checked_relative_file(root,payload)?;
        }
        let name=root.file_name().and_then(|v|v.to_str()).filter(|v|valid_text(v,256)).ok_or("Missing GDK installation folder name.")?;
        Ok(Candidate{product_id:product.id,name:name.into(),path:root.into(),build:product.version})
    })();
    Ok(vec![result])
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn pc_package_evidence_does_not_infer_store_ownership(){
        let xml=r#"<Game configVersion="1"><Identity Name="Fixture.Game" Publisher="CN=Fixture" Version="1.2.3.4"/><ExecutableList><Executable Name="game.exe" TargetDeviceFamily="PC" Id="Game"/></ExecutableList></Game>"#;
        let p=parse(xml).unwrap();assert!(p.id.starts_with("Fixture.Game:"));assert_eq!(p.version.as_deref(),Some("1.2.3.4"));assert!(p.executables.contains("game.exe"));
        assert!(parse(&xml.replace("PC","Scarlett")).is_err());
        assert!(parse(&xml.replace("Id=\"Game\"","IsDevOnly=\"true\"")).is_err());
        assert!(parse(&xml.replace("</Game>","<AllowedProducts/></Game>")).is_err());
        assert!(parse(&xml.replace("1.2.3.4","invalid")).is_err());
        assert!(parse(&format!("<!DOCTYPE Game>{xml}")).is_err());
    }
}
