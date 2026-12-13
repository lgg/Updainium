//! Foreground transfer resource limits. A server-provided length is evidence,
//! not permission to exceed the local storage budget.
use std::{fs,path::Path,time::{Duration,Instant}};
pub(crate) const MAX_ASSET_BYTES:u64=8*1024*1024*1024;
const MAX_CACHE_BYTES:u64=32*1024*1024*1024;
const RESERVE_BYTES:u64=512*1024*1024;
const ACTIVE_LIMIT:Duration=Duration::from_secs(2*60*60);
pub(crate) fn configured_limit(root:&serde_json::Value,prefetch:bool)->Duration{
    let key=if prefetch{"prefetchMinutes"}else{"foregroundMinutes"};
    let choices:&[u64]=if prefetch{&[1,3,5,10,15]}else{&[15,30,60,120]};
    let minutes=root["plugins"]["downloadBudget"][key].as_u64().filter(|v|choices.contains(v)).unwrap_or(if prefetch{3}else{120});
    Duration::from_secs(minutes*60)
}
pub(crate) struct ActiveClock{start:Instant,paused:Option<Instant>,excluded:Duration,limit:Duration}
impl ActiveClock{
    pub(crate) fn new(now:Instant)->Self{Self{start:now,paused:None,excluded:Duration::ZERO,limit:ACTIVE_LIMIT}}
    pub(crate) fn set_limit(&mut self,limit:Duration){self.limit=limit.min(ACTIVE_LIMIT);}
    pub(crate) fn pause(&mut self,now:Instant){if self.paused.is_none(){self.paused=Some(now);}}
    pub(crate) fn resume(&mut self,now:Instant){if let Some(at)=self.paused.take(){self.excluded+=now.saturating_duration_since(at);}}
    pub(crate) fn check(&self,now:Instant)->Result<(),String>{
        let active=self.paused.unwrap_or(now).saturating_duration_since(self.start).saturating_sub(self.excluded);
        if active>=self.limit{Err("Active download deadline exceeded; resume from the last durable checkpoint.".into())}else{Ok(())}
    }
}
pub(crate) fn file_limit(directory:&Path,partial:&Path)->Result<u64,String>{
    crate::cache_permissions::validate_directory(directory)?;
    let mut other=0u64;
    let start=Instant::now();
    for (index,entry) in fs::read_dir(directory).map_err(|e|e.to_string())?.enumerate(){
        if index>=100_000||start.elapsed()>Duration::from_secs(15){return Err("Installer cache inventory exceeds its review budget.".into());}
        let entry=entry.map_err(|e|e.to_string())?;
        let path=entry.path();
        if path==partial{continue;}
        let meta=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
        if meta.file_type().is_symlink(){return Err("Installer cache contains an unsafe link.".into());}
        #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return Err("Installer cache contains a reparse point.".into());}}
        if meta.is_file(){other=other.checked_add(meta.len()).ok_or("Installer cache size overflow.")?;}
    }
    Ok(MAX_CACHE_BYTES.saturating_sub(other).min(MAX_ASSET_BYTES))
}
pub(crate) fn check_size(limit:u64,received:u64,total:Option<u64>)->Result<(),String>{
    if received>limit||total.is_some_and(|size|size>limit){return Err("Download exceeds installer cache or per-file budget; review Storage before retrying.".into());}
    Ok(())
}
#[cfg(unix)]
fn available(directory:&Path)->Result<u64,String>{
    use std::{ffi::CString,os::unix::ffi::OsStrExt};
    let path=CString::new(directory.as_os_str().as_bytes()).map_err(|_|"Invalid cache directory.")?;
    let mut data=std::mem::MaybeUninit::<libc::statvfs>::uninit();
    if unsafe{libc::statvfs(path.as_ptr(),data.as_mut_ptr())}!=0{return Err("Cannot determine free installer-cache disk space.".into());}
    let data=unsafe{data.assume_init()};
    Ok((data.f_bavail as u64).saturating_mul(data.f_frsize as u64))
}
#[cfg(windows)]
fn available(directory:&Path)->Result<u64,String>{
    use std::os::windows::ffi::OsStrExt;
    let path:Vec<u16>=directory.as_os_str().encode_wide().chain(Some(0)).collect();
    let mut free=0u64;
    if unsafe{windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(path.as_ptr(),&mut free,std::ptr::null_mut(),std::ptr::null_mut())}==0{return Err("Cannot determine free installer-cache disk space.".into());}
    Ok(free)
}
#[cfg(not(any(unix,windows)))]
fn available(_: &Path)->Result<u64,String>{Err("Free-space review is unavailable on this platform.".into())}
pub(crate) fn check_space(directory:&Path,next:u64)->Result<(),String>{
    check_available(available(directory)?,next)
}
fn check_available(free:u64,next:u64)->Result<(),String>{
    if free.saturating_sub(RESERVE_BYTES)<next{return Err("Insufficient installer-cache disk space; review Storage before retrying.".into());}
    Ok(())
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn configured_limits_and_disk_reserve_are_bounded(){
        let mut root=serde_json::json!({"plugins":{"downloadBudget":{"foregroundMinutes":15,"prefetchMinutes":5}}});
        assert_eq!(configured_limit(&root,false),Duration::from_secs(900));
        assert_eq!(configured_limit(&root,true),Duration::from_secs(300));
        root["plugins"]["downloadBudget"]["foregroundMinutes"]=999.into();
        assert_eq!(configured_limit(&root,false),ACTIVE_LIMIT);
        let start=Instant::now();let mut clock=ActiveClock::new(start);clock.set_limit(Duration::from_secs(60));
        clock.pause(start+Duration::from_secs(20));clock.resume(start+Duration::from_secs(80));
        assert!(clock.check(start+Duration::from_secs(119)).is_ok());
        assert!(clock.check(start+Duration::from_secs(120)).is_err());
        assert!(check_available(RESERVE_BYTES+1,1).is_ok());
        assert!(check_available(RESERVE_BYTES,1).is_err());
    }
    #[test]fn size_limits_apply_without_content_length_and_to_resumed_total(){
        assert!(check_size(100,101,None).is_err());
        assert!(check_size(100,20,Some(101)).is_err());
        assert!(check_size(100,100,Some(100)).is_ok());
    }
    #[test]fn clock_excludes_pause_but_never_resets_active_elapsed_time(){
        let start=Instant::now();let mut clock=ActiveClock::new(start);
        clock.pause(start+Duration::from_secs(3600));
        clock.pause(start+Duration::from_secs(7200));
        assert!(clock.check(start+Duration::from_secs(10_000)).is_ok());
        clock.resume(start+Duration::from_secs(10_000));
        assert!(clock.check(start+Duration::from_secs(13_599)).is_ok());
        assert!(clock.check(start+Duration::from_secs(13_600)).is_err());
    }
}
