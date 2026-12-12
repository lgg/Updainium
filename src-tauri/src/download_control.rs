//! Foreground transfer boundaries: cancellable network waits and exact-length hashing.
use super::{DownloadControl,open_regular_file};
use futures_util::future::{select,Either};
use sha2::{Digest,Sha256};
use std::{fs,future::Future,io::{Read,Seek,SeekFrom},path::Path,sync::atomic::Ordering,time::{Duration,Instant}};
use crate::download_budget::MAX_ASSET_BYTES;
#[cfg(test)]use crate::download_budget::ActiveClock;

#[derive(Clone,Copy)]
pub(super) enum ControlAction{Pause,Resume,Cancel}
impl DownloadControl{
    pub(super) fn check_budget(&self)->Result<(),String>{self.clock.lock().map_err(|_|"Download clock unavailable.")?.check(Instant::now())}
    fn checked_sequence(value:u64)->Result<u64,String>{
        if value==0||value>9_007_199_254_740_991{return Err("Invalid download control sequence.".into());}Ok(value)
    }
    pub(super) fn observed(&self)->&'static str{
        if self.cancelled.load(Ordering::SeqCst){"cancelled"}else if self.paused.load(Ordering::SeqCst){"paused"}else{"running"}
    }
    // Callers hold the same registry mutex for both methods. A successful
    // readback retires a delayed command even if it has not started yet.
    pub(super) fn fence(&self,sequence:Option<u64>)->Result<(),String>{
        if let Some(sequence)=sequence{self.sequence.fetch_max(Self::checked_sequence(sequence)?,Ordering::SeqCst);}
        Ok(())
    }
    pub(super) fn apply(&self,sequence:Option<u64>,action:ControlAction)->Result<bool,String>{
        let current=self.sequence.load(Ordering::SeqCst);
        let desired=match action{ControlAction::Pause=>"paused",ControlAction::Resume=>"running",ControlAction::Cancel=>"cancelled"};
        if let Some(sequence)=sequence{
            let sequence=Self::checked_sequence(sequence)?;
            if sequence<=current{return Ok(sequence==current&&self.observed()==desired);}
            self.sequence.store(sequence,Ordering::SeqCst);
        }else if current!=0{return Ok(false);}
        if self.observed()=="cancelled"{return Ok(matches!(action,ControlAction::Cancel));}
        let mut clock=self.clock.lock().map_err(|_|"Download clock unavailable.")?;
        match action{
            ControlAction::Pause=>{clock.pause(Instant::now());self.paused.store(true,Ordering::SeqCst);},
            ControlAction::Resume=>{clock.resume(Instant::now());self.paused.store(false,Ordering::SeqCst);},
            ControlAction::Cancel=>{clock.resume(Instant::now());self.cancelled.store(true,Ordering::SeqCst);self.paused.store(false,Ordering::SeqCst);}
        }
        Ok(true)
    }
}

pub(super) async fn transfer_or_cancel<T>(control:&DownloadControl,future:impl Future<Output=T>)->Option<T>{
    if control.cancelled.load(Ordering::SeqCst){return None;}
    let cancelled=async{while !control.cancelled.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(100)).await;}};
    match select(Box::pin(cancelled),Box::pin(future)).await{
        Either::Left(_)=>None,
        Either::Right((value,_))=>if control.cancelled.load(Ordering::SeqCst){None}else{Some(value)},
    }
}
pub(super) async fn budgeted_transfer<T>(control:&DownloadControl,future:impl Future<Output=T>)->Result<Option<T>,String>{
    control.check_budget()?;
    let guard=async{
        loop{
            if control.cancelled.load(Ordering::SeqCst){return Ok(None);}
            control.check_budget()?;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    };
    match select(Box::pin(guard),Box::pin(future)).await{
        Either::Left((result,_))=>result,
        Either::Right((value,_))=>{control.check_budget()?;Ok(if control.cancelled.load(Ordering::SeqCst){None}else{Some(value)})}
    }
}
pub(super) async fn transfer_ready(control:&DownloadControl)->bool{
    while control.paused.load(Ordering::SeqCst)&&!control.cancelled.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(100)).await;}
    !control.cancelled.load(Ordering::SeqCst)
}
#[derive(Debug,PartialEq,Eq)]
struct FileStamp{
    len:u64,modified:std::time::SystemTime,
    #[cfg(unix)] identity:(u64,u64,i64,i64),
    #[cfg(windows)] identity:(u32,u32,u32),
}
impl FileStamp{
    fn read(file:&fs::File)->Result<Self,String>{
        let meta=file.metadata().map_err(|e|e.to_string())?;
        if !meta.is_file(){return Err("Unsafe cached file.".into());}
        #[cfg(unix)]
        let identity={
            use std::os::unix::fs::MetadataExt;
            if meta.nlink()!=1||meta.uid()!=unsafe{libc::geteuid()}{return Err("Cached file ownership or links are unsafe.".into());}
            (meta.dev(),meta.ino(),meta.ctime(),meta.ctime_nsec())
        };
        #[cfg(windows)]
        let identity={
            use std::os::windows::{fs::MetadataExt,io::AsRawHandle};
            use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
            let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
            if meta.file_attributes()&0x400!=0||unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0||info.nNumberOfLinks!=1{return Err("Unsafe cached file or hard links.".into());}
            (info.dwVolumeSerialNumber,info.nFileIndexHigh,info.nFileIndexLow)
        };
        Ok(Self{len:meta.len(),modified:meta.modified().map_err(|e|e.to_string())?,#[cfg(any(unix,windows))]identity})
    }
}
pub(super) struct DigestReview{pub(super) digest:String,stamp:FileStamp}
impl DigestReview{
    pub(super) fn recheck(&self,path:&Path)->Result<(),String>{
        if FileStamp::read(&open_regular_file(path)?)?!=self.stamp{return Err("Cached file identity changed after verification.".into());}
        Ok(())
    }
}
pub(super) fn reviewed_digest(path:&Path,expected_len:Option<u64>,max_len:Option<u64>,check:impl Fn()->Result<(),String>)->Result<DigestReview,String>{
    check()?;
    let mut file=open_regular_file(path)?;
    let stamp=FileStamp::read(&file)?;
    let len=stamp.len;
    if expected_len.is_some_and(|expected|expected!=len){return Err("Downloaded file size changed before verification.".into());}
    if max_len.is_some_and(|max|len>max){return Err("Cached file exceeds verification budget.".into());}
    let mut hash=Sha256::new();let mut buffer=[0u8;65536];let mut bytes=0u64;
    loop{
        check()?;
        let n=file.read(&mut buffer).map_err(|e|e.to_string())?;
        if n==0{break;}
        bytes=bytes.checked_add(n as u64).ok_or("Download size overflow.")?;
        if bytes>len{return Err("Downloaded file grew during verification.".into());}
        hash.update(&buffer[..n]);
    }
    if bytes!=len||FileStamp::read(&file)?!=stamp{return Err("Downloaded file changed during verification.".into());}
    check()?;
    let review=DigestReview{digest:format!("{:x}",hash.finalize()),stamp};
    review.recheck(path)?;
    Ok(review)
}
pub(super) fn controlled_digest(path:&Path,expected_len:Option<u64>,control:&DownloadControl)->Result<DigestReview,String>{
    reviewed_digest(path,expected_len,Some(MAX_ASSET_BYTES),||if control.cancelled.load(Ordering::SeqCst){Err("Download cancelled".into())}else{control.check_budget()})
}
/// Open before truncation and verify the actual handle. A resumable write
/// requires a regular, single-link file and exact expected offset.
pub(super) fn open_partial(path:&Path,offset:u64,allow_truncate:bool)->Result<fs::File,String>{
    let exists=match fs::symlink_metadata(path){
        Ok(_)=>{super::check_regular_file(path)?;true},
        Err(e) if e.kind()==std::io::ErrorKind::NotFound=>false,
        Err(e)=>return Err(e.to_string()),
    };
    if !exists&&(offset!=0||!allow_truncate){return Err("Reviewed partial download is missing.".into());}
    let mut options=fs::OpenOptions::new();
    options.write(true);
    if !exists{options.create_new(true);}
    #[cfg(unix)]{
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW|libc::O_NONBLOCK);
    }
    #[cfg(windows)]{
        use std::os::windows::fs::OpenOptionsExt;
        // No concurrent access or deletion while the write handle is open.
        options.share_mode(0).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let mut file=options.open(path).map_err(|e|e.to_string())?;
    let opened=file.metadata().map_err(|e|e.to_string())?;
    if !opened.is_file()||opened.file_type().is_symlink(){return Err("Unsafe partial download file.".into());}
    #[cfg(unix)]{
        use std::os::unix::fs::MetadataExt;
        let observed=fs::symlink_metadata(path).map_err(|e|e.to_string())?;
        if !observed.is_file()||opened.nlink()!=1||opened.uid()!=unsafe{libc::geteuid()}||opened.dev()!=observed.dev()||opened.ino()!=observed.ino(){return Err("Partial download ownership or identity is not confirmed.".into());}
    }
    #[cfg(windows)]{
        use std::os::windows::{fs::MetadataExt,io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION};
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
        if opened.file_attributes()&0x400!=0||unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0||info.nNumberOfLinks!=1{return Err("Unsafe or linked partial download file.".into());}
    }
    if opened.len()<offset||!allow_truncate&&opened.len()!=offset{return Err("Partial download size changed; retry from a new review.".into());}
    if opened.len()!=offset{file.set_len(offset).map_err(|e|e.to_string())?;}
    file.seek(SeekFrom::Start(offset)).map_err(|e|e.to_string())?;
    Ok(file)
}

pub(super) fn backoff_delay(attempt: u32) -> Duration {
    let delay_ms = (2u64.pow(attempt.min(6)) * 500).min(30_000);
    Duration::from_millis(delay_ms)
}

pub(super) fn is_strong_etag(value:&str)->bool {
    value.len() >= 2 && value.starts_with('"') && value.ends_with('"') && !value[1..value.len()-1].contains('"')
}

pub(super) fn parse_resume_range(header:&str, received:u64, length:Option<u64>)->Option<(u64,u64)> {
    let (range,size)=header.strip_prefix("bytes ")?.split_once('/')?;
    let (start,end)=range.split_once('-')?;
    let (start,end,size)=(start.parse::<u64>().ok()?,end.parse::<u64>().ok()?,size.parse::<u64>().ok()?);
    if received==0 || start!=received || end<start || end>=size || length.is_some_and(|n|n!=end-start+1){return None;}
    Some((end,size))
}

#[cfg(test)]
#[test]
fn resume_range_checks_full_response_bounds(){
    assert_eq!(parse_resume_range("bytes 5-9/10",5,Some(5)),Some((9,10)));
    for header in ["bytes 0-9/10","bytes 5-10/10","bytes 5-4/10","bytes 5-9/*","bytes 5-x/10"]{
        assert_eq!(parse_resume_range(header,5,Some(5)),None);
    }
    assert_eq!(parse_resume_range("bytes 5-9/10",5,Some(4)),None);
}


#[cfg(test)]
mod tests{
    use super::*;
    use std::{fs,sync::{Arc,atomic::{AtomicBool,AtomicU64}}};
    fn control()->DownloadControl{DownloadControl{cancelled:Arc::new(AtomicBool::new(false)),paused:Arc::new(AtomicBool::new(false)),sequence:Arc::new(AtomicU64::new(0)),clock:Arc::new(std::sync::Mutex::new(ActiveClock::new(Instant::now())))}}
    #[test]
    fn readback_fence_prevents_delayed_commands_from_mutating(){
        let c=control();
        assert!(c.apply(None,ControlAction::Pause).unwrap());
        assert!(c.apply(Some(1),ControlAction::Resume).unwrap());
        c.fence(Some(2)).unwrap();
        assert!(!c.apply(Some(2),ControlAction::Pause).unwrap());
        assert!(!c.apply(Some(1),ControlAction::Pause).unwrap());
        assert!(!c.apply(None,ControlAction::Pause).unwrap());
        assert_eq!(c.observed(),"running");
        assert!(c.apply(Some(3),ControlAction::Cancel).unwrap());
        assert!(c.apply(Some(3),ControlAction::Cancel).unwrap());
        assert!(!c.apply(Some(4),ControlAction::Resume).unwrap());
        assert_eq!(c.observed(),"cancelled");
        assert!(c.apply(Some(0),ControlAction::Resume).is_err());
        assert!(c.fence(Some(u64::MAX)).is_err());
    }
    #[test]
    fn controlled_hash_requires_exact_length_and_honors_cancel(){
        let dir=std::env::temp_dir().join(format!("updainium-controlled-hash-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let file=dir.join("package");fs::write(&file,b"payload").unwrap();
        let control=control();
        assert_eq!(controlled_digest(&file,Some(7),&control).unwrap().digest,crate::file_digest(&file).unwrap());
        assert!(controlled_digest(&file,Some(6),&control).is_err());
        control.cancelled.store(true,Ordering::SeqCst);
        assert!(controlled_digest(&file,Some(7),&control).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn digest_review_refuses_replaced_or_linked_cache_files(){
        let dir=std::env::temp_dir().join(format!("updainium-digest-review-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let file=dir.join("package");let original=dir.join("original");
        fs::write(&file,b"payload").unwrap();
        let review=reviewed_digest(&file,None,Some(7),||Ok(())).unwrap();
        assert!(review.recheck(&file).is_ok());
        assert!(reviewed_digest(&file,None,Some(6),||Ok(())).is_err());
        fs::rename(&file,&original).unwrap();
        fs::write(&file,b"payload").unwrap();
        assert!(review.recheck(&file).is_err());
        fs::remove_file(&file).unwrap();
        fs::hard_link(&original,&file).unwrap();
        assert!(reviewed_digest(&file,None,None,||Ok(())).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn partial_writes_reject_linked_files_and_changed_offsets(){
        use std::io::Write;
        let dir=std::env::temp_dir().join(format!("updainium-partial-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let path=dir.join("partial");let target=dir.join("target");
        fs::write(&target,b"protected").unwrap();
        fs::hard_link(&target,&path).unwrap();
        assert!(open_partial(&path,0,true).is_err());assert_eq!(fs::read(&target).unwrap(),b"protected");
        fs::remove_file(&path).unwrap();
        #[cfg(unix)]{
            std::os::unix::fs::symlink(&target,&path).unwrap();
            assert!(open_partial(&path,0,true).is_err());assert_eq!(fs::read(&target).unwrap(),b"protected");
            fs::remove_file(&path).unwrap();
        }
        let mut file=open_partial(&path,0,true).unwrap();file.write_all(b"abc").unwrap();drop(file);
        assert!(open_partial(&path,1,false).is_err());
        let mut file=open_partial(&path,3,false).unwrap();file.write_all(b"d").unwrap();drop(file);
        assert_eq!(fs::read(&path).unwrap(),b"abcd");
        drop(open_partial(&path,2,true).unwrap());assert_eq!(fs::read(&path).unwrap(),b"ab");
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn cancellation_releases_a_pending_network_wait(){
        tauri::async_runtime::block_on(async{
            let control=control();
            let signal=control.clone();
            let task=tauri::async_runtime::spawn(async move{tokio::time::sleep(Duration::from_millis(10)).await;signal.cancelled.store(true,Ordering::SeqCst);});
            let result=tokio::time::timeout(Duration::from_secs(2),transfer_or_cancel(&control,std::future::pending::<()>())).await.unwrap();
            assert_eq!(result,None);task.await.unwrap();
        });
    }
}
