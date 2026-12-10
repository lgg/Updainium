//! Local Blizzard build metadata and exact executable evidence, not Battle.net account ownership.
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
// NGDP product codes, not Battle.net launch URI aliases.
fn product(id:&str)->Option<(&'static str,&'static str,&'static [&'static str])>{
    Some(match id{
        "wow"=>("_retail_","World of Warcraft",&["Wow.exe","World of Warcraft.app/Contents/MacOS/World of Warcraft"]),
        "wow_classic"=>("_classic_","World of Warcraft Classic",&["WowClassic.exe","World of Warcraft.app/Contents/MacOS/World of Warcraft"]),
        "wow_classic_era"=>("_classic_era_","World of Warcraft Classic Era",&["WowClassic.exe","World of Warcraft.app/Contents/MacOS/World of Warcraft"]),
        "fenris"=>("","Diablo IV",&["Diablo IV.exe"]),
        "osi"=>("","Diablo II: Resurrected",&["D2R.exe"]),
        "d3"=>("","Diablo III",&["Diablo III.exe","x64/Diablo III64.exe"]),
        "hsb"=>("","Hearthstone",&["Hearthstone.exe"]),
        "pro"=>("","Overwatch 2",&["_retail_/Overwatch.exe","Overwatch.exe"]),
        "s1"=>("","StarCraft: Remastered",&["x86/StarCraft.exe","x86_64/StarCraft.exe","StarCraft.exe"]),
        "s2"=>("","StarCraft II",&["Support64/SC2Switcher_x64.exe","Support/SC2Switcher.exe"]),
        "w1r"=>("","Warcraft I: Remastered",&["Warcraft.exe"]),
        "w2r"=>("","Warcraft II: Remastered",&["Warcraft II.exe"]),
        "viper"=>("","Call of Duty: Black Ops 4",&["BlackOps4.exe"]),
        "odin"=>("","Call of Duty: Modern Warfare",&["ModernWarfare.exe"]),
        "lazarus"=>("","Call of Duty: Modern Warfare 2 Campaign Remastered",&["MW2CR.exe"]),
        "zeus"=>("","Call of Duty: Black Ops Cold War",&["BlackOpsColdWar.exe"]),
        "fore"=>("","Call of Duty: Vanguard",&["Vanguard.exe"]),
        "codhq"=>("","Call of Duty HQ",&["cod.exe"]),
        "wlby"=>("","Crash Bandicoot 4: It's About Time",&["CrashBandicoot4.exe"]),
        _=>return None,
    })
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
            let (folder,name,payloads)=product(&id).ok_or("Unsupported Blizzard product.")?;
            let build=build.ok_or("Conflicting Blizzard builds.")?;
            let path=if folder.is_empty(){root.to_path_buf()}else{root.join(folder)};
            local_directory(&path)?;
            if !payloads.iter().any(|payload|checked_relative_file(&path,payload).is_ok()){return Err("Blizzard product payload not confirmed.".into());}
            Ok(Candidate{product_id:id,name:name.into(),path,build:Some(build)})
        })();
        rows.push(result);
    }
    Ok(rows)
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn known_products_use_distinct_exact_payloads(){
        assert_eq!(product("fenris").unwrap().2,&["Diablo IV.exe"]);
        assert_eq!(product("osi").unwrap().2,&["D2R.exe"]);
        assert_eq!(product("wow_classic_era").unwrap().0,"_classic_era_");
        assert!(product("agent").is_none());assert!(product("bna").is_none());assert!(product("unknown").is_none());
    }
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
