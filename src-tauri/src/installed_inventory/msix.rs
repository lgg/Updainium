//! Current-user MSIX/AppX association, not Microsoft Store account ownership.
use super::{Context,InstalledRow,MAX_ROWS,text};
use std::path::PathBuf;
pub(super) fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
    let exe=system.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
    let script=r#"
$ErrorActionPreference='Stop';[Console]::OutputEncoding=New-Object System.Text.UTF8Encoding($false)
$rows=New-Object 'System.Collections.Generic.List[object]';$partial=$false
foreach($p in Get-AppxPackage -PackageTypeFilter Main){
 if($rows.Count -ge 4096){$partial=$true;break}
 if($p.IsFramework -or $p.IsResourcePackage){continue}
 $rows.Add(@{id=[string]$p.PackageFamilyName;name=[string]$p.Name;version=[string]$p.Version;location=[string]$p.InstallLocation})
}
ConvertTo-Json -InputObject @{rows=@($rows.ToArray());partial=$partial} -Depth 4 -Compress
"#;
    let raw=ctx.command(&exe,&["-NoLogo","-NoProfile","-NonInteractive","-Command",script])?;
    parse(&raw)
}
fn parse(raw:&str)->Result<(Vec<InstalledRow>,bool),String>{
    let data:serde_json::Value=serde_json::from_str(raw).map_err(|_|"Invalid MSIX inventory.")?;
    let rows=data["rows"].as_array().ok_or("Invalid MSIX inventory.")?;
    let mut complete=data["partial"].as_bool()==Some(false)&&rows.len()<=MAX_ROWS;let mut output=Vec::new();let mut seen=std::collections::HashSet::new();let mut ambiguous=std::collections::HashSet::new();
    for row in rows.iter().take(MAX_ROWS){
        let field=|key:&str|row.get(key).and_then(serde_json::Value::as_str).filter(|s|text(s));
        let (Some(id),Some(name))=(field("id"),field("name"))else{complete=false;continue;};
        let key=id.to_ascii_lowercase();
        if !seen.insert(key.clone()){ambiguous.insert(key);complete=false;continue;}
        let version=field("version").filter(|v|v.len()<=256).map(str::to_owned);
        let location=field("location").filter(|v|std::path::Path::new(v).is_absolute()).map(str::to_owned);
        output.push(InstalledRow{id:id.into(),name:name.into(),scope:"user".into(),source:"msix".into(),version,path:None,can_link:false,reason:Some("MSIX association only; Store ownership not established.".into()),estimated_bytes:None,install_location:location,evidence:Some("msix-association".into())});
    }
    output.retain(|row|!ambiguous.contains(&row.id.to_ascii_lowercase()));
    Ok((output,complete))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn ambiguous_family_versions_are_not_reported_as_unique(){
        let (rows,complete)=parse(r#"{"rows":[{"id":"Fixture_abc","name":"Fixture","version":"1"},{"id":"fixture_ABC","name":"Fixture","version":"2"},{"id":"Other_abc","name":"Other","version":"1"}],"partial":false}"#).unwrap();
        assert!(!complete);assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"Other_abc");
    }
    #[test]fn msix_never_becomes_a_direct_link_or_store_ownership(){
        let (rows,complete)=parse(r#"{"rows":[{"id":"Fixture_abc","name":"Fixture","version":"1.0.0.0","location":"C:\\Program Files\\WindowsApps\\Fixture","account":"secret"}],"partial":false}"#).unwrap();
        assert!(complete);assert_eq!(rows.len(),1);assert!(!rows[0].can_link);assert!(rows[0].path.is_none());assert_eq!(rows[0].source,"msix");
    }
}
