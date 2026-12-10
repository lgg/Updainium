//! Foreground transfer boundaries: cancellable network waits and exact-length hashing.
use super::{DownloadControl,open_regular_file};
use futures_util::future::{select,Either};
use sha2::{Digest,Sha256};
use std::{future::Future,io::Read,path::Path,sync::atomic::Ordering,time::Duration};

pub(super) async fn transfer_or_cancel<T>(control:&DownloadControl,future:impl Future<Output=T>)->Option<T>{
    if control.cancelled.load(Ordering::SeqCst){return None;}
    let cancelled=async{while !control.cancelled.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(100)).await;}};
    match select(Box::pin(cancelled),Box::pin(future)).await{
        Either::Left(_)=>None,
        Either::Right((value,_))=>if control.cancelled.load(Ordering::SeqCst){None}else{Some(value)},
    }
}
pub(super) async fn transfer_ready(control:&DownloadControl)->bool{
    while control.paused.load(Ordering::SeqCst)&&!control.cancelled.load(Ordering::SeqCst){tokio::time::sleep(Duration::from_millis(100)).await;}
    !control.cancelled.load(Ordering::SeqCst)
}
pub(super) fn controlled_digest(path:&Path,expected_len:Option<u64>,control:&DownloadControl)->Result<String,String>{
    if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
    let mut file=open_regular_file(path)?;
    let len=file.metadata().map_err(|e|e.to_string())?.len();
    if expected_len.is_some_and(|expected|expected!=len){return Err("Downloaded file size changed before verification.".into());}
    let mut hash=Sha256::new();let mut buffer=[0u8;65536];let mut bytes=0u64;
    loop{
        if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
        let n=file.read(&mut buffer).map_err(|e|e.to_string())?;
        if n==0{break;}
        bytes=bytes.checked_add(n as u64).ok_or("Download size overflow.")?;
        if bytes>len{return Err("Downloaded file grew during verification.".into());}
        hash.update(&buffer[..n]);
    }
    if bytes!=len||file.metadata().map_err(|e|e.to_string())?.len()!=len{return Err("Downloaded file changed during verification.".into());}
    if control.cancelled.load(Ordering::SeqCst){return Err("Download cancelled".into());}
    Ok(format!("{:x}",hash.finalize()))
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
    use std::{fs,sync::{Arc,atomic::AtomicBool}};
    fn control()->DownloadControl{DownloadControl{cancelled:Arc::new(AtomicBool::new(false)),paused:Arc::new(AtomicBool::new(false))}}
    #[test]
    fn controlled_hash_requires_exact_length_and_honors_cancel(){
        let dir=std::env::temp_dir().join(format!("updainium-controlled-hash-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        fs::create_dir(&dir).unwrap();
        let file=dir.join("package");fs::write(&file,b"payload").unwrap();
        let control=control();
        assert_eq!(controlled_digest(&file,Some(7),&control).unwrap(),crate::file_digest(&file).unwrap());
        assert!(controlled_digest(&file,Some(6),&control).is_err());
        control.cancelled.store(true,Ordering::SeqCst);
        assert!(controlled_digest(&file,Some(7),&control).is_err());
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
