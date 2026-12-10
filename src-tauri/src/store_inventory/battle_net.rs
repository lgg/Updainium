//! Local WoW build metadata and exact executable evidence, not Battle.net account ownership.
use super::{Candidate,Scan,read_manifest,local_directory,checked_relative_file,valid_text};
use std::{collections::BTreeMap,path::Path};
fn active_builds(raw:&str)->Result<BTreeMap<String,Option<String>>,String>{
    let mut lines=raw.trim_start_matches('\u{feff}').lines();
    let header=lines.next().ok_or("Missing Blizzard build header.")?;
    let fields:Vec<_>=header.split('|').map(|s|s.split_once('!').map_or(s,|(name,_)|name)).collect();
    if fields.len()>64{return Err("Blizzard build column limit.".into());}
    let col=|name:&str|->Result<usize,String>{
        let mut indexes=fields.iter().enumerate().filter(|(_,field)|**field==name).map(|(i,_)|i);
        let index=indexes.next().ok_or("Missing Blizzard build column.")?;
        if indexes.next().is_some(){return Err("Duplicate Blizzard build column.".into());}
        Ok(index)
    };
    let (product,active,version)=(col("Product")?,col("Active")?,col("Version")?);
    let mut out=BTreeMap::new();
    for (index,line) in lines.enumerate(){
        if index>=256{return Err("Blizzard build row limit.".into());}
        if line.trim().is_empty(){continue;}
        let values:Vec<_>=line.split('|').collect();
        if values.len()!=fields.len(){return Err("Invalid Blizzard build row.".into());}
        if values[active]=="0"{continue;}
        if values[active]!="1"{return Err("Invalid Blizzard active flag.".into());}
        let (id,build)=(values[product],values[version]);
        if !valid_text(id,64)||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'_')||!valid_text(build,256){return Err("Invalid Blizzard build identity.".into());}
        use std::collections::btree_map::Entry;
        match out.entry(id.to_owned()){
            Entry::Vacant(slot)=>{slot.insert(Some(build.to_owned()));},
            Entry::Occupied(mut slot)=>{if slot.get().as_deref()!=Some(build){slot.insert(None);}},
        }
    }
    Ok(out)
}
pub(super) fn candidates(root:&Path,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    if scan.interrupted(){return Ok(vec![]);}
    let raw=read_manifest(&root.join(".build.info"),&mut scan.remaining)?;
    let builds=active_builds(&raw)?;
    let mut rows=Vec::new();
    for (id,build) in builds{
        if scan.interrupted(){break;}
        scan.visited+=1;
        let result=(||{
            let (folder,name)=match id.as_str(){
                "wow"=>("_retail_","World of Warcraft"),
                "wow_classic"=>("_classic_","World of Warcraft Classic"),
                "wow_classic_era"=>("_classic_era_","World of Warcraft Classic Era"),
                _=>return Err("Unsupported Blizzard product.".into()),
            };
            let build=build.ok_or("Conflicting Blizzard builds.")?;
            let path=root.join(folder);
            local_directory(&path)?;
            let windows=checked_relative_file(&path,"Wow.exe").is_ok()||checked_relative_file(&path,"WowClassic.exe").is_ok();
            let mac=checked_relative_file(&path,"World of Warcraft.app/Contents/MacOS/World of Warcraft").is_ok();
            if !windows&&!mac{return Err("Blizzard product payload not confirmed.".into());}
            Ok(Candidate{product_id:id,name:name.into(),path,build:Some(build)})
        })();
        rows.push(result);
    }
    Ok(rows)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn active_builds_reject_ambiguous_metadata(){
        let header="Product!STRING:0|Active!DEC:1|Version!STRING:0\n";
        let result=active_builds(&format!("{header}wow|1|1.2\nwow|1|1.2\nwow_classic|0|2\n")).unwrap();
        assert_eq!(result.len(),1);assert_eq!(result["wow"].as_deref(),Some("1.2"));
        let result=active_builds(&format!("{header}wow|1|1\nwow|1|2\nwow|1|1\n")).unwrap();
        assert_eq!(result["wow"],None);
        assert!(active_builds(&format!("{header}wow|2|1\n")).is_err());
        assert!(active_builds(&format!("{header}wow|1\n")).is_err());
        assert!(active_builds("Product|Active|Version|Version\nwow|1|1|2\n").is_err());
    }
}
