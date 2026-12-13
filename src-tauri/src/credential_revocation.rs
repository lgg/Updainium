//! Account-local revocation tombstones. A failed vault deletion must never
//! make a disconnected credential eligible for implicit restore after restart.
use std::{fs,io::Write,path::{Path,PathBuf}};
use sha2::{Digest,Sha256};

fn directory(root:&Path,create:bool)->Result<Option<PathBuf>,String>{
    let dir=root.join("credential-revocations");
    if create{
        fs::create_dir_all(root).map_err(|_|"Cannot create credential revocation directory.")?;
        crate::cache_permissions::validate_directory(root)?;
        let mut builder=fs::DirBuilder::new();
        #[cfg(unix)]{use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
        match builder.create(&dir){Ok(())=>(),Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists=>(),Err(_)=>return Err("Cannot create credential revocation directory.".into())}
    }
    match fs::symlink_metadata(&dir){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),
        Err(_)=>return Err("Cannot inspect credential revocation directory.".into()),
        Ok(_)=>()
    }
    crate::cache_permissions::validate_directory(root)?;
    crate::cache_permissions::validate_directory(&dir)?;
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        for path in [root,dir.as_path()]{
            let meta=fs::symlink_metadata(path).map_err(|_|"Cannot inspect credential revocation ownership.")?;
            if meta.uid()!=unsafe{libc::geteuid()}||meta.mode()&0o022!=0{return Err("Credential revocation directory is not safely user-owned.".into());}
        }
        let meta=fs::symlink_metadata(&dir).map_err(|_|"Cannot inspect credential revocation ownership.")?;
        if meta.mode()&0o077!=0{return Err("Credential revocation directory is not private.".into());}
    }
    Ok(Some(dir))
}
fn path(dir:&Path,scope:&str)->PathBuf{
    dir.join(format!("{:x}.revoked",Sha256::digest(scope.as_bytes())))
}
fn present(file:&Path)->Result<bool,String>{
    match fs::symlink_metadata(file){
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(false),
        Err(_)=>Err("Cannot inspect credential revocation.".into()),
        Ok(_)=>{
            crate::check_regular_file(file)?;
            Ok(true)
        }
    }
}
fn sync_directory(dir:&Path)->Result<(),String>{
    #[cfg(unix)]{fs::File::open(dir).and_then(|f|f.sync_all()).map_err(|_|"Cannot flush credential revocation.")?;}
    #[cfg(not(unix))]let _=dir;
    Ok(())
}
fn blocked_at(root:&Path,scope:&str)->Result<bool,String>{
    match directory(root,false)?{Some(dir)=>present(&path(&dir,scope)),None=>Ok(false)}
}
fn revoke_at(root:&Path,scope:&str)->Result<(),String>{
    let dir=directory(root,true)?.ok_or("Credential revocation directory unavailable.")?;
    let file=path(&dir,scope);
    if present(&file)?{return sync_directory(&dir);}
    let mut options=fs::OpenOptions::new();options.write(true).create_new(true);
    #[cfg(unix)]{use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
    match options.open(&file){
        Ok(mut f)=>f.write_all(b"revoked-v1\n").and_then(|_|f.sync_all()).map_err(|_|"Cannot persist credential revocation.")?,
        Err(e) if e.kind()==std::io::ErrorKind::AlreadyExists&&present(&file)?=>(),
        Err(_)=>return Err("Cannot persist credential revocation.".into())
    }
    sync_directory(&dir)
}
fn authorize_at(root:&Path,scope:&str)->Result<(),String>{
    let Some(dir)=directory(root,false)?else{return Ok(())};
    let file=path(&dir,scope);
    if present(&file)?{
        fs::remove_file(file).map_err(|_|"Could not clear the local credential revocation. Sign in again.")?;
        sync_directory(&dir)?;
    }
    Ok(())
}
pub(crate) fn blocked(scope:&str)->Result<bool,String>{blocked_at(&crate::external_store::account_config_dir()?,scope)}
pub(crate) fn revoke(scope:&str)->Result<(),String>{revoke_at(&crate::external_store::account_config_dir()?,scope)}
/// Called only after explicit verification and successful vault write.
pub(crate) fn authorize(scope:&str)->Result<(),String>{authorize_at(&crate::external_store::account_config_dir()?,scope)}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn revocation_survives_restart_and_is_scope_specific(){
        let root=std::env::temp_dir().join(format!("updainium-revocation-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        assert!(!blocked_at(&root,"gist").unwrap());
        revoke_at(&root,"gist").unwrap();
        revoke_at(&root,"catalog:a").unwrap();
        assert!(blocked_at(&root,"gist").unwrap());
        assert!(blocked_at(&root,"catalog:a").unwrap());
        assert!(!blocked_at(&root,"api").unwrap());
        assert!(!blocked_at(&root,"catalog:b").unwrap());
        revoke_at(&root,"gist").unwrap();
        authorize_at(&root,"gist").unwrap();
        assert!(!blocked_at(&root,"gist").unwrap());
        assert!(blocked_at(&root,"catalog:a").unwrap());
        fs::remove_dir_all(root).unwrap();
    }
}
