use super::{Candidate,local_directory,valid_text};
use std::{collections::{BTreeMap,BTreeSet},path::{Component,Path,PathBuf}};

pub(super) fn manifest_name(name:&str)->Option<&str>{
    let id=name.strip_prefix("appmanifest_")?.strip_suffix(".acf")?;
    if id.len()<=10&&id.parse::<u32>().is_ok_and(|n|n>0)&&!id.starts_with('0'){Some(id)}else{None}
}
#[derive(Debug,PartialEq)]
enum Token{Text(String),Open,Close}
fn tokens(input:&str)->Result<Vec<Token>,String>{
    let mut chars=input.trim_start_matches('\u{feff}').chars().peekable();
    let mut out=Vec::new();
    while let Some(c)=chars.next(){
        match c{
            c if c.is_whitespace()=>{},
            '{'=>out.push(Token::Open),
            '}'=>out.push(Token::Close),
            '"'=>{
                let mut value=String::new();
                loop{
                    match chars.next(){
                        Some('"')=>break,
                        Some('\\')=>match chars.next(){Some('\\')=>value.push('\\'),Some('"')=>value.push('"'),Some(c)=>{value.push('\\');value.push(c);},None=>return Err("Unterminated escape.".into())},
                        Some(c) if !c.is_control()=>value.push(c),
                        _=>return Err("Unterminated or invalid string.".into()),
                    }
                    if value.len()>8192{return Err("Steam manifest field limit.".into());}
                }
                out.push(Token::Text(value));
            },
            '/'=>{
                if chars.next()!=Some('/'){return Err("Unexpected Steam manifest token.".into());}
                while chars.next().is_some_and(|v|v!='\n'){}
            },
            _=>return Err("Unexpected Steam manifest token.".into()),
        }
        if out.len()>16384{return Err("Steam manifest token limit.".into());}
    }
    Ok(out)
}
fn fields(raw:&str)->Result<BTreeMap<String,String>,String>{
    let t=tokens(raw)?;
    if !matches!(t.first(),Some(Token::Text(s)) if s=="AppState")||t.get(1)!=Some(&Token::Open){return Err("Invalid Steam manifest root.".into());}
    let mut fields=BTreeMap::new();let mut index=2;
    loop{
        match t.get(index){
            Some(Token::Close) if index+1==t.len()=>return Ok(fields),
            Some(Token::Text(key))=>{
                index+=1;
                match t.get(index){
                    Some(Token::Text(value))=>{
                        // Ignore account IDs and all other unrelated fields.
                        if ["appid","name","installdir","StateFlags","buildid"].contains(&key.as_str())&&fields.insert(key.clone(),value.clone()).is_some(){return Err("Duplicate Steam manifest field.".into());}
                        index+=1;
                    },
                    Some(Token::Open)=>{
                        let mut depth=1;index+=1;
                        while depth>0{
                            match t.get(index){Some(Token::Open)=>depth+=1,Some(Token::Close)=>depth-=1,Some(Token::Text(_))=>{},None=>return Err("Unclosed Steam manifest block.".into())}
                            if depth>16{return Err("Steam manifest nesting limit.".into());}
                            index+=1;
                        }
                    },
                    _=>return Err("Invalid Steam manifest value.".into())
                }
            },
            _=>return Err("Invalid Steam manifest structure.".into())
        }
    }
}
// Steam libraryfolders.vdf modern and legacy format, only numeric library
// keys and their literal path. Never import account, app-list or arbitrary keys.
fn folder_fields(t:&[Token],index:&mut usize,depth:usize)->Result<Option<String>,String>{
    if depth>16{return Err("Steam library nesting limit.".into());}
    let mut path=None;
    loop{
        match t.get(*index){
            Some(Token::Close)=>{*index+=1;return Ok(path);},
            Some(Token::Text(key))=>{
                *index+=1;
                match t.get(*index){
                    Some(Token::Text(value))=>{
                        if depth==1&&key=="path"&&path.replace(value.clone()).is_some(){return Err("Duplicate Steam library path.".into());}
                        *index+=1;
                    },
                    Some(Token::Open)=>{
                        if depth==1&&key=="path"{return Err("Invalid Steam library path.".into());}
                        *index+=1;folder_fields(t,index,depth+1)?;
                    },
                    _=>return Err("Invalid Steam library field.".into()),
                }
            },
            _=>return Err("Invalid Steam library block.".into()),
        }
    }
}
pub(super) fn library_roots(raw:&str)->Result<Vec<PathBuf>,String>{
    let t=tokens(raw)?;
    if !matches!(t.first(),Some(Token::Text(v)) if v.eq_ignore_ascii_case("libraryfolders"))||t.get(1)!=Some(&Token::Open){return Err("Invalid Steam library root.".into());}
    let mut index=2;let mut keys=BTreeSet::new();let mut paths=BTreeSet::new();
    loop{
        match t.get(index){
            Some(Token::Close) if index+1==t.len()=>return Ok(paths.into_iter().collect()),
            Some(Token::Text(key))=>{
                let numeric=!key.is_empty()&&key.len()<=10&&key.bytes().all(|b|b.is_ascii_digit());
                if numeric&&(!keys.insert(key.clone())||keys.len()>16){return Err("Duplicate or too many Steam libraries.".into());}
                index+=1;
                let path=match t.get(index){
                    Some(Token::Text(value))=>{index+=1;Some(value.clone())},
                    Some(Token::Open)=>{index+=1;folder_fields(&t,&mut index,1)?},
                    _=>return Err("Invalid Steam library entry.".into()),
                };
                if !numeric{continue;}
                let raw=path.ok_or("Missing Steam library path.")?;
                let folder=PathBuf::from(&raw);
                if !valid_text(&raw,4096)||!folder.is_absolute()||folder.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir)){return Err("Unsafe Steam library path.".into());}
                paths.insert(folder.join("steamapps"));
            },
            _=>return Err("Invalid Steam library structure.".into()),
        }
    }
}
pub(super) fn candidate(root:&Path,filename:&str,raw:&str)->Result<Candidate,String>{
    let id=manifest_name(filename).ok_or("Invalid Steam manifest name.")?;
    let fields=fields(raw)?;
    let get=|key:&str|fields.get(key).map(String::as_str).ok_or("Missing Steam manifest field.");
    if get("appid")?!=id||get("StateFlags")?.parse::<u32>().map_err(|_|"Invalid Steam state.")?!=4{return Err("Steam installation not in fully installed state.".into());}
    let name=get("name")?;let folder=get("installdir")?;
    if !valid_text(name,256)||!valid_text(folder,255)||folder.contains(|c| matches!(c,'/'|'\\'|':'))||!matches!(Path::new(folder).components().collect::<Vec<_>>().as_slice(),[Component::Normal(_)]){return Err("Invalid Steam installation folder or name.".into());}
    let path=root.join("common").join(folder);
    local_directory(&path)?;
    // Steam's build ID is not a semantic application version.
    let build=fields.get("buildid").filter(|s|s.len()<=20&&!s.is_empty()&&s.bytes().all(|b|b.is_ascii_digit())).cloned();
    Ok(Candidate{product_id:id.into(),name:name.into(),path,build})
}
#[cfg(test)]
mod tests{
    use super::*;
    #[cfg(target_os="linux")]
    #[test]fn parses_only_explicit_numeric_library_paths(){
        let raw=r#""libraryfolders" { "0" { "path" "/games/Steam" "apps" { "42" "1" } } "1" "/games/Other" "contentstatsid" "ignore" }"#;
        assert_eq!(library_roots(raw).unwrap(),vec![PathBuf::from("/games/Other/steamapps"),PathBuf::from("/games/Steam/steamapps")]);
        assert!(library_roots(&raw.replace("/games/Other","../remote")).is_err());
        assert!(library_roots(&raw.replace("\"1\" \"/games/Other\"","\"0\" \"/games/Other\"")).is_err());
        assert!(library_roots(&raw.replace("\"path\" \"/games/Steam\"","\"path\" \"/games/Steam\" \"path\" \"/other\"")).is_err());
    }
    #[test]fn parses_only_top_level_evidence(){
        let f=fields(r#""AppState" { "appid" "42" "name" "Game" "StateFlags" "4" "installdir" "Folder" "LastOwner" "123" "InstalledDepots" { "appid" "7" } }"#).unwrap();
        assert_eq!(f.get("appid").map(String::as_str),Some("42"));assert!(!f.contains_key("LastOwner"));
        assert!(fields(r#""AppState" { "appid" "42" "appid" "43" }"#).is_err());
        assert!(fields(r#""AppState" { "appid" "42""#).is_err());
        assert!(manifest_name("appmanifest_42.acf").is_some());assert!(manifest_name("appmanifest_../42.acf").is_none());
    }
}
