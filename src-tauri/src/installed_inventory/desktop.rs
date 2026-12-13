//! Linux desktop launcher observations, not package ownership or installed versions.
use super::{Context,InstalledRow,MAX_ROWS,text};
use std::{collections::BTreeMap,fs,io::Read,path::{Path,PathBuf,Component}};
fn local_dir(path:&Path)->bool{
    path.is_absolute()&&!path.components().any(|c|matches!(c,Component::ParentDir|Component::CurDir))&&crate::store_inventory::validate_file_mount(path).is_ok()&&path.ancestors().collect::<Vec<_>>().into_iter().rev().all(|p|fs::symlink_metadata(p).is_ok_and(|m|m.is_dir()&&!m.file_type().is_symlink()))
}
fn desktop_name(raw:&str)->Option<String>{
    let mut group=false;let mut seen_group=false;let mut fields=BTreeMap::new();
    for line in raw.trim_start_matches('\u{feff}').lines(){
        let line=line.trim();
        if line.is_empty()||line.starts_with('#'){continue;}
        if line.starts_with('['){
            if line=="[Desktop Entry]"{if seen_group{return None;}seen_group=true;group=true;}
            else{group=false;}continue;
        }
        if !group{continue;}
        if let Some((key,value))=line.split_once('='){
            if ["Type","Name","Hidden","NoDisplay","Exec","DBusActivatable"].contains(&key)&&fields.insert(key,value).is_some(){return None;}
        }
    }
    if ["Hidden","NoDisplay","DBusActivatable"].iter().any(|key|fields.get(key).is_some_and(|v|!matches!(*v,"true"|"false"))){return None;}
    if fields.get("Type")!=Some(&"Application")||fields.get("Hidden")==Some(&"true")||fields.get("NoDisplay")==Some(&"true"){return None;}
    if !fields.get("Exec").is_some_and(|v|text(v))&&fields.get("DBusActivatable")!=Some(&"true"){return None;}
    fields.get("Name").filter(|v|text(v)&&!v.contains('\\')).map(|v|v.to_string())
}
fn read_desktop(path:&Path,remaining:&mut u64)->Result<String,String>{
    use std::os::unix::fs::MetadataExt;
    let mut file=crate::open_regular_file(path)?;
    let before=file.metadata().map_err(|e|e.to_string())?;let size=before.len();
    if size==0||size>128*1024||size.saturating_add(1)>*remaining{return Err("Desktop observation exceeds the read budget.".into());}
    // Charge even an unsuccessful or changed input for the admitted byte count.
    *remaining-=size+1;
    let mut raw=String::new();
    (&mut file).take(size+1).read_to_string(&mut raw).map_err(|e|e.to_string())?;
    let after=file.metadata().map_err(|e|e.to_string())?;
    let current=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
    let same=|a:&fs::Metadata,b:&fs::Metadata|a.dev()==b.dev()&&a.ino()==b.ino()&&a.len()==b.len()&&a.mode()==b.mode()&&a.mtime()==b.mtime()&&a.mtime_nsec()==b.mtime_nsec()&&a.ctime()==b.ctime()&&a.ctime_nsec()==b.ctime_nsec();
    if raw.len() as u64!=size||!current.is_file()||current.file_type().is_symlink()||!same(&before,&after)||!same(&before,&current){return Err("Desktop observation changed during reading.".into());}
    Ok(raw)
}
pub(super) fn scan(ctx:&Context<'_>)->Result<(Vec<InstalledRow>,bool),String>{
    let mut roots=vec![(PathBuf::from("/usr/share/applications"),"system"),(PathBuf::from("/usr/local/share/applications"),"system")];
    if let Some(home)=std::env::var_os("HOME"){roots.push((PathBuf::from(home).join(".local/share/applications"),"user"));}
    let mut rows=Vec::new();let mut visited=0usize;let mut remaining=16*1024*1024u64;let mut complete=true;
    for (root,scope) in roots{
        if crate::store_inventory::validate_file_mount(&root).is_err(){complete=false;continue;}
        match fs::symlink_metadata(&root){
            Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,
            Err(_)=>{complete=false;continue;},
            Ok(_)=>{},
        }
        if !local_dir(&root){complete=false;continue;}
        let entries=match fs::read_dir(&root){Ok(v)=>v,Err(_)=>{complete=false;continue;}};
        for entry in entries{
            if ctx.check().is_err()||visited>=MAX_ROWS||remaining==0{return Ok((rows,false));}
            visited+=1;
            let Ok(entry)=entry else{complete=false;continue;};let path=entry.path();
            if path.extension().and_then(|s|s.to_str())!=Some("desktop"){continue;}
            if !local_dir(&root){return Ok((rows,false));}
            if crate::store_inventory::validate_file_mount(&path).is_err(){complete=false;continue;}
            let raw=match read_desktop(&path,&mut remaining){Ok(raw)=>raw,Err(_)=>{complete=false;continue;}};
            if ctx.check().is_err(){return Ok((rows,false));}
            let Some(name)=desktop_name(&raw)else{continue;};
            let (Some(id),Some(path))=(path.file_name().and_then(|s|s.to_str()),path.to_str())else{complete=false;continue;};
            if !text(id)||!text(path){complete=false;continue;}
            rows.push(InstalledRow{id:id.into(),name,scope:scope.into(),source:"desktop-entry".into(),version:None,path:Some(path.into()),can_link:false,reason:Some("Desktop entry observation; no native ownership or version evidence.".into()),estimated_bytes:None,install_location:None,evidence:None});
        }
    }
    Ok((rows,complete))
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn desktop_read_charges_the_full_admitted_budget_and_refuses_links(){
        let root=std::env::temp_dir().join(format!("updainium-desktop-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&root).unwrap();
        struct Cleanup(PathBuf);impl Drop for Cleanup{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
        let _cleanup=Cleanup(root.clone());
        let path=root.join("app.desktop");fs::write(&path,b"test").unwrap();
        let mut remaining=4;assert!(read_desktop(&path,&mut remaining).is_err());assert_eq!(remaining,4);
        remaining=5;assert_eq!(read_desktop(&path,&mut remaining).unwrap(),"test");assert_eq!(remaining,0);
        let alias=root.join("alias.desktop");std::os::unix::fs::symlink(&path,&alias).unwrap();
        assert!(read_desktop(&alias,&mut 10).is_err());
    }
    #[test]fn desktop_parser_does_not_execute_or_use_other_groups(){
        assert_eq!(desktop_name("[Desktop Entry]\nType=Application\nName=Fixture\nExec=anything %U\n[Desktop Action A]\nName=Other"),Some("Fixture".into()));
        assert!(desktop_name("[Desktop Entry]\nType=Application\nName=Fixture\nExec=anything\nHidden=true").is_none());
        assert!(desktop_name("[Desktop Entry]\nType=Application\nName=Fixture\nName=Other\nExec=anything").is_none());
        assert!(desktop_name("[Desktop Entry]\nType=Link\nName=Fixture\nURL=https://example.test").is_none());
        assert!(desktop_name("[Desktop Entry]\nType=Application\nName=Fixture\nExec=anything\n[Desktop Action A]\nName=Other\n[Desktop Entry]\nHidden=true").is_none());
        assert!(desktop_name("[Desktop Entry]\nType=Application\nName=Fixture\nExec=anything\nHidden=invalid").is_none());
    }
}
