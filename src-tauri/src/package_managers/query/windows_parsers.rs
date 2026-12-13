use super::{package, Output, Package, Plan, MAX_ROWS};

// WinGet emits fixed-width tables, not a structured inventory API. Recognize
// known headers and reject rows with uncertain display widths rather than
// deriving an incorrect package identity from shifted columns.
fn winget_column_start(heading:&str,label:&str)->Option<usize>{
    let needle=format!(" {label}");
    heading.match_indices(needle.as_str()).find_map(|(offset,matched)|{
        let after=offset+matched.len();
        if after==heading.len()||heading.as_bytes().get(after)==Some(&b' '){
            Some(heading[..offset+1].chars().count())
        }else{None}
    })
}
pub(super) fn winget_has_source_column(text:&str)->bool{
    text.lines().any(|line|[("Name","Id","Version","Source"),("Имя","ИД","Версия","Источник")].iter().any(|(name,id,version,source)|line.starts_with(format!("{name} ").as_str())&&winget_column_start(line,id).is_some()&&winget_column_start(line,version).is_some()&&winget_column_start(line,source).is_some()))
}
fn winget_width_known(ch:char)->bool{
    (ch.is_ascii()&&!ch.is_ascii_control())||matches!(ch,'\u{0400}'..='\u{0482}'|'\u{048a}'..='\u{04ff}'|'…')
}
fn winget_truncated(value:&str)->bool{value.ends_with("...")||value.ends_with('…')}
fn winget_footer(value:&str)->Option<usize>{
    value.strip_suffix(" upgrades available.").or_else(||value.strip_suffix(" upgrade available.")).or_else(||value.strip_prefix("Доступны обновления: ").and_then(|v|v.strip_suffix('.'))).and_then(|v|v.parse::<usize>().ok())
}
pub(super) fn parse_winget(text:&str,plan:&Plan)->Result<(Vec<Package>,bool),String>{
    if text=="\0winget-no-applications"{return Ok((vec![],false));}
    let lines:Vec<_>=text.lines().collect();
    let (header,columns)=lines.iter().enumerate().find_map(|(i,line)|{
        for columns in [["Name","Id","Version","Available","Match","Source"],["Имя","ИД","Версия","Доступно","Совпадение","Источник"]]{
            if line.starts_with(format!("{} ",columns[0]).as_str())&&winget_column_start(line,columns[1]).is_some()&&winget_column_start(line,columns[2]).is_some(){return Some((i,columns));}
        }
        None
    }).ok_or("WinGet output is not a recognized English or Russian table.")?;
    let heading=lines[header];
    let id_start=winget_column_start(heading,columns[1]).ok_or("Missing WinGet ID column.")?;
    let version_start=winget_column_start(heading,columns[2]).ok_or("Missing WinGet version column.")?;
    let available=winget_column_start(heading,columns[3]);
    let matched=winget_column_start(heading,columns[4]);
    let source=winget_column_start(heading,columns[5]);
    let end=[available,matched,source].into_iter().flatten().min();
    if id_start>=version_start||end.is_some_and(|v|v<=version_start)||
        (matches!(plan.output,Output::WingetUpdates)&&available.is_none())||
        available.zip(source).is_some_and(|(a,b)|a>=b){
        return Err("WinGet table columns are incomplete or out of order.".into());
    }
    if !lines.get(header+1).is_some_and(|line|line.trim().len()>10&&line.trim().bytes().all(|b|b==b'-')){return Err("WinGet table separator is missing.".into());}
    let mut rows=Vec::new();let mut footer=None;
    // Unrecognized pre-table diagnostics can mean that one repository failed.
    let mut partial=lines[..header].iter().any(|line|{
        let text=line.trim();
        !text.is_empty()&&!text.chars().all(|c|matches!(c,'-'|'\\'|'|'|'/'|' '|'█'|'▒'|'░'))
    });
    for line in lines.iter().skip(header+2){
        let trimmed=line.trim();
        if trimmed.is_empty(){continue;}
        if let Some(count)=winget_footer(trimmed){
            if footer.replace(count).is_some(){partial=true;}
            continue;
        }
        if footer.is_some(){partial=true;}
        if !line.chars().all(winget_width_known){partial=true;continue;}
        let chars:Vec<_>=line.chars().collect();
        let column=|start:usize,end:Option<usize>|->Option<String>{
            let stop=end.unwrap_or(chars.len()).min(chars.len());
            chars.get(start..stop).map(|slice|slice.iter().collect::<String>().trim().to_owned())
        };
        let Some(id)=column(id_start,Some(version_start))else{partial=true;continue;};
        if id.is_empty()||id.contains(' ')||winget_truncated(&id){partial=true;continue;}
        if let Some(start)=source{
            if column(start,None).as_deref()!=plan.source{partial=true;continue;}
        }
        let version=if matches!(plan.output,Output::WingetUpdates){
            available.and_then(|start|column(start,source))
        }else{column(version_start,end)};
        let version=version.filter(|v|!v.is_empty()&&!matches!(v.as_str(),"Unknown"|"Неизвестно"|"Неизвестная"|"Неизвестный")&&!winget_truncated(v)&&v.is_ascii());
        if version.is_none()&&plan.scope.is_some(){partial=true;}
        if let Some(row)=package(&id,version.as_deref(),plan.source,plan.scope){rows.push(row);}else{partial=true;}
        if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);partial=true;break;}
    }
    if let Some(count)=footer{
        if !matches!(plan.output,Output::WingetUpdates)||count!=rows.len(){partial=true;}
    }
    if rows.is_empty()&&!(matches!(plan.output,Output::WingetUpdates)&&footer==Some(0)){partial=true;}
    Ok((rows,partial))
}

pub(super) fn parse_scoop(text:&str)->Result<(Vec<Package>,bool),String>{
    let value:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Scoop did not return valid export JSON.")?;
    let apps=value.get("apps").and_then(|v|v.as_array()).ok_or("Scoop export has no app array.")?;
    let mut rows=Vec::new();let mut partial=false;
    for app in apps{
        let Some(id)=app.get("Name").and_then(|v|v.as_str())else{partial=true;continue};
        let Some(bucket)=app.get("Source").and_then(|v|v.as_str()).filter(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)))else{partial=true;continue};
        let info=match app.get("Info"){
            None|Some(serde_json::Value::Null)=>"",
            Some(value)=>match value.as_str(){Some(text)=>text,None=>{partial=true;continue;}},
        };
        let scope=if info.contains("Global install"){"machine"}else{"user"};
        if let Some(row)=package(id,app.get("Version").and_then(|v|v.as_str()),Some(bucket),Some(scope)){if row.version.is_none(){partial=true;}rows.push(row);}else{partial=true;}
        if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);partial=true;break;}
    }
    Ok((rows,partial))
}

pub(super) fn scoop_structured(text:&str,baseline:Option<&[Package]>)->Result<(Vec<Package>,bool),String>{
    let value:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Scoop did not return structured JSON.")?;
    let entries=value.as_array().ok_or("Scoop result is not an array.")?;
    let mut rows=Vec::new();let mut partial=false;
    for entry in entries{
        let Some(id)=entry.get("Name").and_then(|v|v.as_str())else{partial=true;continue;};
        let row=if let Some(installed)=baseline{
            let info=match entry.get("Info"){
                None|Some(serde_json::Value::Null)=>"",
                Some(value)=>match value.as_str(){Some(text)=>text,None=>{partial=true;continue;}},
            };
            if info.contains("Held package"){continue;}
            let Some(current)=entry.get("Installed Version").and_then(|v|v.as_str())else{partial=true;continue;};
            let Some(target)=entry.get("Latest Version").and_then(|v|v.as_str()).filter(|v|!v.trim().is_empty())else{partial=true;continue;};
            let mut candidates=installed.iter().filter(|row|row.id==id&&row.version.as_deref()==Some(current));
            match (candidates.next(),candidates.next()){
                (Some(row),None)=>package(id,Some(target),row.source.as_deref(),row.scope.as_deref()),
                _=>{partial=true;None}
            }
        }else{
            let bucket=entry.get("Source").and_then(|v|v.as_str()).filter(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)));
            package(id,entry.get("Version").and_then(|v|v.as_str()),bucket,None)
        };
        if let Some(row)=row{
            if baseline.is_some()&&row.version.is_none(){partial=true;continue;}
            rows.push(row);
        }else{partial=true;}
        if rows.len()>MAX_ROWS{partial=true;rows.truncate(MAX_ROWS);break;}
    }
    Ok((rows,partial))
}

