//! Read only the published Legendary installed-game metadata format.
use super::{Candidate,Scan,local_directory,valid_text,checked_relative_file};
use serde::{Deserialize,Deserializer,de::{MapAccess,Visitor}};
use std::{collections::BTreeMap,fmt,path::PathBuf};
#[derive(Deserialize)]
struct Game{
    app_name:String,install_path:String,title:String,version:String,executable:String,is_dlc:bool,
    #[serde(default)] is_preloaded:bool,
    #[serde(default)] needs_verification:bool,
}
struct Games(BTreeMap<String,Game>);
impl<'de> Deserialize<'de> for Games{
    fn deserialize<D:Deserializer<'de>>(d:D)->Result<Self,D::Error>{
        struct Map;
        impl<'de> Visitor<'de> for Map{
            type Value=Games;
            fn expecting(&self,f:&mut fmt::Formatter<'_>)->fmt::Result{f.write_str("a unique installed application map")}
            fn visit_map<A:MapAccess<'de>>(self,mut a:A)->Result<Games,A::Error>{
                let mut rows=BTreeMap::new();
                while let Some((id,row))=a.next_entry::<String,Game>()?{
                    if rows.len()>=super::MAX_ENTRIES||rows.insert(id,row).is_some(){return Err(serde::de::Error::custom("Duplicate identity or installed application limit."));}
                }
                Ok(Games(rows))
            }
        }
        d.deserialize_map(Map)
    }
}
pub(super) fn candidates(raw:&str,scan:&mut Scan<'_>)->Result<Vec<Result<Candidate,String>>,String>{
    let Games(games)=serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|_|"Invalid Legendary installed inventory.")?;
    let mut rows=Vec::new();
    for (id,game) in games{
        if scan.interrupted(){break;}
        scan.visited+=1;
        if game.is_dlc||game.is_preloaded{continue;}
        let result=(||{
        if id!=game.app_name||!valid_text(&id,128)||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'||b==b'_')||!valid_text(&game.title,256)||!valid_text(&game.install_path,4096)||game.needs_verification{return Err("Unconfirmed Legendary installation.".into());}
        let path=PathBuf::from(game.install_path);
        local_directory(&path)?;
        checked_relative_file(&path,&game.executable)?;
        Ok(Candidate{product_id:id,name:game.title,path,build:Some(game.version).filter(|v|valid_text(v,256))})
        })();rows.push(result);
    }
    Ok(rows)
}
