//! Process identity for conservative recovery; never terminate a manager.
use serde::{Deserialize,Serialize};
#[derive(Clone,Debug,PartialEq,Eq,Deserialize,Serialize)]
#[serde(rename_all="camelCase",deny_unknown_fields)]
pub(crate) struct Identity{pub pid:u32,pub creation:String}
#[derive(Clone,Copy,PartialEq,Eq,Debug)]
pub(super) enum State{Running,Exited,Unknown}
impl State{pub fn label(self)->&'static str{match self{Self::Running=>"running",Self::Exited=>"exited",Self::Unknown=>"unknown"}}}
#[cfg(target_os="linux")]
fn observed(pid:u32)->Result<Option<String>,String>{
    let stat=match std::fs::read_to_string(format!("/proc/{pid}/stat")){
        Ok(value)=>value,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{
            let pid:i32=pid.try_into().map_err(|_|"Invalid process identity.")?;
            if pid>0&&unsafe{libc::kill(pid,0)}==-1&&std::io::Error::last_os_error().raw_os_error()==Some(libc::ESRCH){return Ok(None);}
            return Err("Process identity unavailable.".into());
        },
        Err(_)=>return Err("Process identity unavailable.".into()),
    };
    let start=parse_start(&stat).ok_or("Malformed process identity.")?;
    let boot=std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|_|"Boot identity unavailable.")?;
    let boot=boot.trim();if boot.len()!=36||!boot.bytes().all(|b|b.is_ascii_hexdigit()||b==b'-'){return Err("Invalid boot identity.".into());}
    Ok(Some(format!("{boot}:{start}")))
}
#[cfg(any(target_os="linux",test))]
fn parse_start(stat:&str)->Option<&str>{
    let (_,fields)=stat.rsplit_once(") ")?;
    // Field 3 starts here; starttime is field 22.
    let start=fields.split_ascii_whitespace().nth(19)?;
    start.parse::<u64>().ok().filter(|v|*v>0).map(|_|start)
}
#[cfg(windows)]
fn observed(pid:u32)->Result<Option<String>,String>{
    use windows_sys::Win32::{Foundation::{CloseHandle,FILETIME},System::Threading::{OpenProcess,GetProcessTimes,PROCESS_QUERY_LIMITED_INFORMATION}};
    let handle=unsafe{OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION,0,pid)};
    if handle.is_null(){return if std::io::Error::last_os_error().raw_os_error()==Some(87){Ok(None)}else{Err("Process identity unavailable.".into())};}
    let mut created:FILETIME=unsafe{std::mem::zeroed()};let mut exit=created;let mut kernel=created;let mut user=created;
    let ok=unsafe{GetProcessTimes(handle,&mut created,&mut exit,&mut kernel,&mut user)};
    unsafe{CloseHandle(handle);}
    if ok==0{return Err("Process creation time unavailable.".into());}
    if exit.dwLowDateTime!=0||exit.dwHighDateTime!=0{return Ok(None);}
    let value=(u64::from(created.dwHighDateTime)<<32)|u64::from(created.dwLowDateTime);
    if value==0{return Err("Invalid process creation time.".into());}Ok(Some(value.to_string()))
}
#[cfg(target_os="macos")]
fn observed(pid:u32)->Result<Option<String>,String>{
    let pid:i32=pid.try_into().map_err(|_|"Invalid process identity.")?;
    if pid<=0{return Err("Invalid process identity.".into());}
    let mut info:libc::proc_bsdinfo=unsafe{std::mem::zeroed()};
    let size=std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    let got=unsafe{libc::proc_pidinfo(pid,libc::PROC_PIDTBSDINFO,0,(&mut info as *mut libc::proc_bsdinfo).cast(),size)};
    if got!=size{
        // A failed inspection alone does not establish process exit: the
        // process may belong to another user or have become inaccessible.
        if unsafe{libc::kill(pid,0)}==-1&&std::io::Error::last_os_error().raw_os_error()==Some(libc::ESRCH){return Ok(None);}
        return Err("Process identity unavailable.".into());
    }
    if info.pbi_pid!=pid as u32||info.pbi_start_tvsec==0||info.pbi_start_tvusec>=1_000_000{return Err("Invalid process creation time.".into());}
    Ok(Some(format!("macos:{}:{}",info.pbi_start_tvsec,info.pbi_start_tvusec)))
}
#[cfg(not(any(windows,target_os="linux",target_os="macos")))]
fn observed(_:u32)->Result<Option<String>,String>{Err("Process identity unsupported on this platform.".into())}
pub(super) fn capture(pid:u32)->Option<Identity>{observed(pid).ok().flatten().map(|creation|Identity{pid,creation})}
/// Capture from the actual unreaped child, rather than reopening an
/// untrusted PID that may already have been recycled on Windows.
pub(super) fn capture_child(child:&std::process::Child)->Option<Identity>{
    #[cfg(windows)]{
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::{Foundation::FILETIME,System::Threading::GetProcessTimes};
        let mut created:FILETIME=unsafe{std::mem::zeroed()};let mut exit=created;let mut kernel=created;let mut user=created;
        if unsafe{GetProcessTimes(child.as_raw_handle(),&mut created,&mut exit,&mut kernel,&mut user)}==0{return None;}
        let creation=(u64::from(created.dwHighDateTime)<<32)|u64::from(created.dwLowDateTime);
        if creation==0{return None;}
        Some(Identity{pid:child.id(),creation:creation.to_string()})
    }
    #[cfg(not(windows))]{capture(child.id())}
}
pub(super) fn status(identity:Option<&Identity>)->State{
    let Some(identity)=identity else{return State::Unknown;};
    match observed(identity.pid){Ok(Some(value)) if value==identity.creation=>State::Running,Ok(_)=>State::Exited,Err(_)=>State::Unknown}
}
#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn stat_handles_spaces_and_parentheses(){
        let text=format!("123 (a ) b) S {} 345 0", (0..18).map(|_|"0").collect::<Vec<_>>().join(" "));
        assert_eq!(parse_start(&text),Some("345"));
        assert_eq!(parse_start("123 (broken) S"),None);
    }
    #[cfg(any(windows,target_os="linux",target_os="macos"))]
    #[test]fn owned_child_identity_is_distinct_from_parent(){
        #[cfg(windows)]
        let mut command={let mut c=std::process::Command::new(std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32").join("cmd.exe"));c.args(["/d","/c","ping -n 3 127.0.0.1 >nul"]);c};
        #[cfg(not(windows))]
        let mut command={let mut c=std::process::Command::new("/bin/sleep");c.arg("2");c};
        let mut child=command.spawn().unwrap();
        let identity=capture_child(&child);
        let current=capture(std::process::id()).unwrap();
        let _=child.wait();
        let identity=identity.expect("owned child creation identity");
        assert_ne!(identity.pid,current.pid);
        assert_eq!(status(Some(&identity)),State::Exited);
    }
    #[cfg(any(windows,target_os="linux",target_os="macos"))]
    #[test]fn current_identity_and_pid_reuse(){
        let mut current=capture(std::process::id()).unwrap();
        assert_eq!(status(Some(&current)),State::Running);
        current.creation.push('0');
        assert_eq!(status(Some(&current)),State::Exited);
        assert_eq!(status(None),State::Unknown);
    }
}
