use super::{Candidate,local_directory,valid_text};
use std::{collections::BTreeMap,path::{Component,Path}};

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
    #[test]fn parses_only_top_level_evidence(){
        let f=fields(r#""AppState" { "appid" "42" "name" "Game" "StateFlags" "4" "installdir" "Folder" "LastOwner" "123" "InstalledDepots" { "appid" "7" } }"#).unwrap();
        assert_eq!(f.get("appid").map(String::as_str),Some("42"));assert!(!f.contains_key("LastOwner"));
        assert!(fields(r#""AppState" { "appid" "42" "appid" "43" }"#).is_err());
        assert!(fields(r#""AppState" { "appid" "42""#).is_err());
        assert!(manifest_name("appmanifest_42.acf").is_some());assert!(manifest_name("appmanifest_../42.acf").is_none());
    }
}
