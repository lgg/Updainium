use std::path::Path;

pub(crate) fn validate_directory(directory:&Path)->Result<(),String>{
    let metadata=std::fs::symlink_metadata(directory).map_err(|e|e.to_string())?;
    if !metadata.is_dir()||metadata.file_type().is_symlink(){return Err("Cache directory is not an ordinary local directory.".into());}
    #[cfg(windows)]{
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes()&0x400!=0{return Err("Cache directory reparse points are not supported.".into());}
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn tighten_private_directory(directory: &Path) -> Result<(), String> {
    use std::os::unix::fs::{MetadataExt,OpenOptionsExt,PermissionsExt};
    validate_directory(directory)?;
    let handle=std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW|libc::O_DIRECTORY|libc::O_NONBLOCK).open(directory).map_err(|e|e.to_string())?;
    let opened=handle.metadata().map_err(|e|e.to_string())?;
    let observed=std::fs::symlink_metadata(directory).map_err(|e|e.to_string())?;
    if !observed.is_dir()||opened.uid()!=unsafe{libc::geteuid()}||opened.dev()!=observed.dev()||opened.ino()!=observed.ino(){return Err("Cache directory ownership or identity is not confirmed.".into());}
    let mode=opened.permissions().mode();
    if mode & 0o022 != 0 {
        handle.set_permissions(std::fs::Permissions::from_mode(mode & 0o755)).map_err(|e|e.to_string())?;
    }
    if handle.metadata().map_err(|e|e.to_string())?.permissions().mode()&0o022!=0{
        return Err("Cache directory is group- or world-writable".into());
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn temporary_directory(label: &str) -> std::path::PathBuf {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let directory =
            std::env::temp_dir().join(format!("updainium-{label}-{}-{unique}", std::process::id()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn assert_mode_after_tightening(initial: u32, expected: u32) {
        let directory = temporary_directory("cache-permissions");
        std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(initial)).unwrap();
        tighten_private_directory(&directory).unwrap();
        let mode = std::fs::metadata(&directory).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, expected, "initial mode {initial:o}");
        std::fs::remove_dir_all(&directory).ok();
    }

    #[test]
    fn tightens_debian_13_group_writable_directories() {
        assert_mode_after_tightening(0o775, 0o755);
    }

    #[test]
    fn tightens_world_writable_directories() {
        assert_mode_after_tightening(0o777, 0o755);
    }

    #[test]
    fn symlink_directory_is_rejected_without_changing_target_permissions(){
        let target=temporary_directory("cache-target");
        std::fs::set_permissions(&target,std::fs::Permissions::from_mode(0o775)).unwrap();
        let alias=target.with_extension("alias");
        std::os::unix::fs::symlink(&target,&alias).unwrap();
        assert!(validate_directory(&alias).is_err());
        assert!(tighten_private_directory(&alias).is_err());
        assert_eq!(std::fs::metadata(&target).unwrap().permissions().mode()&0o777,0o775);
        std::fs::remove_file(alias).unwrap();std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn accepts_private_directories_unchanged() {
        assert_mode_after_tightening(0o700, 0o700);
    }
}
