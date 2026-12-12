use super::{package, valid_resolve_id, Package, MAX_ROWS};

pub(super) fn parse_apt_resolve(text:&str,id:&str)->Result<Vec<Package>,String>{
    let mut rows=std::collections::BTreeMap::<String,Package>::new();
    let normalized=text.replace("\r\n","\n");
    for paragraph in normalized.split("\n\n").filter(|p|!p.trim().is_empty()){
        let field=|key:&str|{let mut fields=paragraph.lines().filter_map(|line|line.strip_prefix(key)).map(str::trim);let first=fields.next();if fields.next().is_some(){None}else{first}};
        let (Some(name),Some(arch),Some(version))=(field("Package:"),field("Architecture:"),field("Version:"))else{return Err("Incomplete APT package metadata.".into());};
        if name!=id||arch.is_empty()||!arch.as_bytes()[0].is_ascii_alphanumeric()||!arch.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'){return Err("APT did not confirm the requested package identity.".into());}
        let full=format!("{name}:{arch}");
        let row=package(&full,Some(version),Some("apt"),Some("system")).filter(|p|p.version.is_some()).ok_or("Invalid APT package metadata.")?;
        if rows.get(&full).is_some_and(|old|old!=&row){return Err("APT returned conflicting versions for one architecture.".into());}
        rows.insert(full,row);
        if rows.len()>64{return Err("Too many package architectures.".into());}
    }
    if rows.is_empty(){return Err("APT could not resolve the package.".into());}
    Ok(rows.into_values().collect())
}
pub(super) fn parse_brew_resolve(text:&str,id:&str,source:&str)->Result<Vec<Package>,String>{
    let json:serde_json::Value=serde_json::from_str(text).map_err(|_|"Homebrew did not return valid package metadata.")?;
    let field=if source=="formula"{"formulae"}else{"casks"};
    let items=json.get(field).and_then(|v|v.as_array()).ok_or("Incomplete Homebrew metadata.")?;
    if items.len()!=1{return Err("Homebrew did not resolve exactly one package.".into());}
    let entry=&items[0];
    let name=entry.get(if source=="formula"{"name"}else{"token"}).and_then(|v|v.as_str()).ok_or("Missing Homebrew package name.")?;
    let tap=entry.get("tap").and_then(|v|v.as_str()).ok_or("Missing Homebrew tap.")?;
    let full=format!("{tap}/{name}");
    if name.contains('/')||tap.split('/').count()!=2||!valid_resolve_id("homebrew",&full)||(id!=name&&id!=full){return Err("Homebrew did not confirm the requested package identity.".into());}
    let version=if source=="formula"{entry.get("versions").and_then(|v|v.get("stable")).and_then(|v|v.as_str())}else{entry.get("version").and_then(|v|v.as_str())};
    Ok(vec![package(&full,version,Some(source),Some("prefix")).ok_or("Invalid Homebrew package metadata.")?])
}
pub(super) fn flatpak_package(reference:&str,version:&str,remote:&str,scope:Option<&str>)->Option<Package>{
    let mut parts=reference.trim().split('/');
    let first=parts.next()?;
    let id=if first=="app"{parts.next()?}else{first};
    let arch=parts.next()?;
    let branch=parts.next()?;
    if parts.next().is_some()||!matches!(scope,Some("user"|"system"))||remote.is_empty()||
        !id.contains('.')||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||
        [arch,branch].iter().any(|part|part.is_empty()||!part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||part.starts_with('-')||*part=="."||*part==".."){return None;}
    let mut row=package(id,Some(version),Some(remote),scope)?;
    row.variant=Some(format!("{arch}/{branch}"));
    Some(row)
}
pub(super) fn parse_brew(text:&str,updates:bool)->Result<(Vec<Package>,bool),String>{
    let json:serde_json::Value=serde_json::from_str(text).map_err(|_|"Homebrew did not return valid inventory JSON.")?;
    let mut rows=Vec::new();let mut partial=false;
    for (field,kind) in [("formulae","formula"),("casks","cask")]{
        let packages=json.get(field).and_then(|v|v.as_array()).ok_or("Homebrew inventory is incomplete.")?;
        for entry in packages{
            if updates {
                match entry.get("outdated").and_then(|v|v.as_bool()){Some(false)=>continue,Some(true)=>{},None=>{partial=true;continue;}}
                match entry.get("pinned"){
                    Some(v) if v.as_bool()==Some(true)=>continue,
                    Some(v) if !v.is_boolean()=>{partial=true;continue;},
                    _=>{},
                }
            }
            let name=entry.get(if kind=="formula"{"name"}else{"token"}).and_then(|v|v.as_str());
            let tap=entry.get("tap").and_then(|v|v.as_str());
            let Some((name,tap))=name.zip(tap)else{partial=true;continue;};
            if tap.split('/').count()!=2||name.contains('/'){partial=true;continue;}
            let owned_version;
            let version=if updates && kind=="formula"{
                let Some(stable)=entry.get("versions").and_then(|v|v.get("stable")).and_then(|v|v.as_str())else{partial=true;continue;};
                let revision=match entry.get("revision").and_then(|v|v.as_u64()){
                    Some(v)=>v,None=>{partial=true;continue;},
                };
                owned_version=if revision>0{format!("{stable}_{revision}")}else{stable.to_owned()};
                Some(owned_version.as_str())
            }else if updates{
                entry.get("version").and_then(|v|v.as_str())
            }else if kind=="formula"{
                entry.get("installed").and_then(|v|v.as_array()).filter(|v|v.len()==1).and_then(|v|v[0].get("version")).and_then(|v|v.as_str())
            }else{
                entry.get("installed").and_then(|v|v.as_str().or_else(||v.as_array().filter(|a|a.len()==1).and_then(|a|a[0].as_str())))
            };
            // A well-formed multi-keg installation is evidence of this
            // identity being present, not proof of its active version.
            // Keep it distinct from missing/malformed inventory rows.
            let ambiguous=!updates&&kind=="formula"&&entry.get("installed").and_then(|v|v.as_array()).is_some_and(|items|
                items.len()>1&&items.iter().all(|item|item.get("version").and_then(|v|v.as_str()).is_some_and(|v|!v.is_empty()&&v.len()<=256&&v.trim()==v&&!v.chars().any(char::is_control))));
            if let Some(row)=package(&format!("{tap}/{name}"),version,Some(kind),Some("prefix")){
                if row.version.is_none()&&!ambiguous{partial=true;}
                rows.push(row);
            }else{partial=true;}
            if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);return Ok((rows,true));}
        }
    }
    Ok((rows,partial))
}


#[cfg(test)]
#[test]
fn brew_multi_keg_is_local_ambiguity_not_missing_inventory(){
    let raw=r#"{"formulae":[{"name":"curl","tap":"homebrew/core","installed":[{"version":"8.1"},{"version":"8.2"}]},{"name":"git","tap":"homebrew/core","installed":[{"version":"2.45"}]}],"casks":[]}"#;
    let (rows,partial)=parse_brew(raw,false).unwrap();
    assert!(!partial);assert_eq!(rows.len(),2);
    assert_eq!(rows[0].version,None);assert_eq!(rows[1].version.as_deref(),Some("2.45"));
    let malformed=raw.replace(r#"{"version":"8.2"}"#,"{}");
    assert!(parse_brew(&malformed,false).unwrap().1);
}
