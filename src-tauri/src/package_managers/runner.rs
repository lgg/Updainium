use std::{env,fs,io::Read,path::{Path,PathBuf},process::{Command,Stdio},sync::{Arc,atomic::{AtomicBool,AtomicU64,Ordering}},thread,time::{Duration,Instant}};
const LIMIT:u64=8*1024*1024;
static NEXT:AtomicU64=AtomicU64::new(0);
thread_local!{static QUERY_CANCEL:std::cell::RefCell<Option<Arc<AtomicBool>>>=const{std::cell::RefCell::new(None)};}
struct RestoreCancel(Option<Arc<AtomicBool>>);
impl Drop for RestoreCancel{fn drop(&mut self){QUERY_CANCEL.with(|slot|{slot.replace(self.0.take());});}}
pub fn with_cancel<T>(flag:Arc<AtomicBool>,work:impl FnOnce()->T)->T{
    let previous=QUERY_CANCEL.with(|slot|slot.replace(Some(flag)));
    let _restore=RestoreCancel(previous);
    work()
}
pub fn cancel_flag()->Option<Arc<AtomicBool>>{QUERY_CANCEL.with(|slot|slot.borrow().clone())}
pub fn cancelled()->bool{QUERY_CANCEL.with(|slot|slot.borrow().as_ref().is_some_and(|flag|flag.load(Ordering::Acquire)))}
pub struct TempDir(PathBuf);
impl TempDir{
    pub fn new()->Result<Self,String>{
        let dir=env::temp_dir().join(format!("updainium-pkg-{}-{}-{}",std::process::id(),crate::external_store::now_ms(),NEXT.fetch_add(1,Ordering::Relaxed)));
        let mut builder=fs::DirBuilder::new();
        #[cfg(unix)] {use std::os::unix::fs::DirBuilderExt;builder.mode(0o700);}
        builder.create(&dir).map_err(|_|"Cannot create private package query directory.")?;
        Ok(Self(dir))
    }
    pub fn path(&self)->&Path{&self.0}
}
impl Drop for TempDir{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
pub fn bounded_read(path:&Path)->Result<String,String>{
    let mut bytes=Vec::new();
    fs::File::open(path).map_err(|_|"Cannot read package manager output.")?.take(LIMIT+1).read_to_end(&mut bytes).map_err(|_|"Cannot read package manager output.")?;
    if bytes.len() as u64>LIMIT{return Err("Package manager output exceeds the size limit.".into());}
    String::from_utf8(bytes).map_err(|_|"Package manager returned unsupported output encoding.".into())
}
#[cfg(unix)]
pub(super) fn protected_system_program(path:&str)->Result<PathBuf,String>{
    use std::os::unix::fs::MetadataExt;
    let path=fs::canonicalize(path).map_err(|_|"Required system executable is unavailable.")?;
    let meta=fs::metadata(&path).map_err(|_|"Cannot inspect system executable.")?;
    if !meta.is_file()||meta.uid()!=0||meta.mode()&0o022!=0||meta.mode()&0o111==0{return Err("System executable is not root-owned and protected.".into());}
    for parent in path.ancestors().skip(1){
        let meta=fs::metadata(parent).map_err(|_|"Cannot inspect system executable directory.")?;
        if !meta.is_dir()||meta.uid()!=0||meta.mode()&0o022!=0{return Err("System executable directory is not protected.".into());}
    }
    Ok(path)
}
pub fn find(names:&[&str])->Option<PathBuf>{
    #[cfg(target_os="linux")]
    if !names.is_empty()&&names.iter().all(|name|matches!(*name,"dpkg-query"|"dpkg"|"apt-cache"|"apt-get"|"dnf"|"dnf5"|"rpm"|"pacman"|"vercmp")){
        return names.iter().find_map(|name|protected_system_program(&format!("/usr/bin/{name}")).ok());
    }
    let mut dirs:Vec<PathBuf>=env::var_os("PATH").map(|p|env::split_paths(&p).filter(|p|p.is_absolute()).collect()).unwrap_or_default();
    #[cfg(target_os="macos")] dirs.extend(["/opt/homebrew/bin","/usr/local/bin","/opt/local/bin"].iter().map(PathBuf::from));
    #[cfg(unix)] dirs.extend(["/usr/bin","/bin"].iter().map(PathBuf::from));
    for name in names{
        for dir in &dirs{
            let path=dir.join(name);
            if !path.is_file(){continue;}
            #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;if !fs::metadata(&path).is_ok_and(|m|m.permissions().mode()&0o111!=0){continue;}}
            return Some(path);
        }
    }
    None
}
fn command_for(exe:&Path)->Result<Command,String>{
    if exe.extension().is_some_and(|x|x.eq_ignore_ascii_case("ps1")){
        let system=env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Cannot find Windows PowerShell.")?;
        let mut c=Command::new(system.join("System32/WindowsPowerShell/v1.0/powershell.exe"));
        c.args(["-NoLogo","-NoProfile","-NonInteractive","-File"]).arg(exe);
        Ok(c)
    }else{Ok(Command::new(exe))}
}
// Static, application-owned query script. Data is passed as separate positional
// arguments, never inserted into script source or shell command text.
pub fn powershell_query(script:&str,arguments:&[String])->Result<String,String>{
    let dir=TempDir::new()?;
    let path=dir.path().join("query.ps1");
    fs::write(&path,script).map_err(|_|"Cannot write native query helper.")?;
    run(&path,arguments,Duration::from_secs(90))
}
pub fn powershell7_query(script:&str,arguments:&[String])->Result<String,String>{
    let pwsh=find(&["pwsh.exe"]).ok_or("PowerShell 7 is unavailable; install it manually to use the WinGet structured client.")?;
    let dir=TempDir::new()?;
    let path=dir.path().join("query.ps1");
    fs::write(&path,script).map_err(|_|"Cannot write native query helper.")?;
    let mut command=vec!["-NoLogo".into(),"-NoProfile".into(),"-NonInteractive".into(),"-File".into(),path.to_str().ok_or("Unsupported query helper path.")?.to_owned()];
    command.extend_from_slice(arguments);
    run(&pwsh,&command,Duration::from_secs(90))
}
pub fn run(exe:&Path,args:&[String],timeout:Duration)->Result<String,String>{
    let (_,out)=run_status(exe,args,timeout,&[0])?;
    Ok(out)
}
pub fn run_status(exe:&Path,args:&[String],timeout:Duration,accepted:&[i32])->Result<(i32,String),String>{
    run_status_inner(exe,args,timeout,accepted,false)
}
pub fn run_isolated(exe:&Path,args:&[String],timeout:Duration)->Result<String,String>{
    run_status_inner(exe,args,timeout,&[0],true).map(|(_,out)|out)
}
fn run_status_inner(exe:&Path,args:&[String],timeout:Duration,accepted:&[i32],isolated:bool)->Result<(i32,String),String>{
    if cancelled(){return Err("Package query cancelled.".into());}
    let tmp=TempDir::new()?;
    let out=tmp.path().join("stdout");
    let err=tmp.path().join("stderr");
    let mut command=command_for(exe)?;
    if isolated{
        command.env_clear();
        for key in ["PATH","HOME","USERPROFILE","SystemRoot","WINDIR","APPDATA","LOCALAPPDATA","TMP","TEMP","TMPDIR","XDG_CONFIG_HOME","XDG_DATA_HOME","XDG_RUNTIME_DIR"]{
            if let Some(value)=env::var_os(key){command.env(key,value);}
        }
    }
    command.args(args).stdin(Stdio::null())
        .stdout(fs::File::create(&out).map_err(|_|"Cannot capture package output.")?)
        .stderr(fs::File::create(&err).map_err(|_|"Cannot capture package output.")?)
        .env("LC_ALL","C").env("LANG","C").env("HOMEBREW_NO_AUTO_UPDATE","1")
        .env("HOMEBREW_NO_ANALYTICS","1").current_dir(tmp.path());
    #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
    let mut child=command.spawn().map_err(|_|"Could not start the package manager.")?;
    let started=Instant::now();
    loop{
        if cancelled(){let _=child.kill();let _=child.wait();return Err("Package query cancelled.".into());}
        match child.try_wait(){
            Ok(Some(status))=>{
                let code=status.code().ok_or("Package manager was terminated.")?;
                if !accepted.contains(&code){return Err(format!("Package manager exited unsuccessfully ({code})."));}
                let diagnostic=bounded_read(&err)?;
                if code!=0&&!diagnostic.trim().is_empty(){return Err("Package manager reported a query error.".into());}
                return Ok((code,bounded_read(&out)?));
            }
            Ok(None)=>{},
            Err(_)=>{let _=child.kill();let _=child.wait();return Err("Could not observe package manager process.".into());}
        }
        let oversized=[&out,&err].iter().any(|p|fs::metadata(p).is_ok_and(|m|m.len()>LIMIT));
        if oversized||started.elapsed()>timeout{
            let _=child.kill();let _=child.wait();
            return Err(if oversized{"Package query output exceeded its limit."}else{"Package query timed out."}.into());
        }
        thread::sleep(Duration::from_millis(100));
    }
}

// Mutations run to process exit, never get force-killed on a read-query timeout,
// and are never automatically repeated. Native prompts and dependency safeguards
// remain in the manager. No elevated shell or arbitrary command strings.
pub fn mutate(exe:&Path,args:&[String])->Result<bool,String>{
    let mut command=command_for(exe)?;
    command.args(args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .env("LC_ALL","C").env("LANG","C").env("HOMEBREW_NO_AUTO_UPDATE","1").env("HOMEBREW_NO_ANALYTICS","1");
    let status=command.status().map_err(|_|"Could not execute the native package manager.")?;
    Ok(status.success())
}

#[cfg(all(test,unix))]mod process_tests{
    use super::*;
    fn shell(script:&str)->Vec<String>{vec!["-c".into(),script.into()]}
    #[test]fn query_exit_and_output_contract(){
        let sh=Path::new("/bin/sh");
        let timeout=Duration::from_secs(3);
        assert_eq!(run(sh,&shell("printf ok"),timeout).unwrap(),"ok");
        assert!(run(sh,&shell("exit 7"),timeout).is_err());
        assert_eq!(run_status(sh,&shell("exit 1"),timeout,&[0,1]).unwrap(),(1,String::new()));
        assert!(run_status(sh,&shell("printf failed >&2; exit 1"),timeout,&[0,1]).is_err());
    }
    #[test]fn cancelled_and_timed_out_queries_fail_closed(){
        let sh=Path::new("/bin/sh");
        let flag=Arc::new(AtomicBool::new(true));
        assert!(with_cancel(flag,||run(sh,&shell("printf never"),Duration::from_secs(1))).unwrap_err().contains("cancelled"));
        assert!(!cancelled());
        assert!(run(sh,&shell("while :; do :; done"),Duration::from_millis(20)).unwrap_err().contains("timed out"));
    }
    #[test]fn oversized_and_invalid_utf8_output_rejected(){
        let dir=TempDir::new().unwrap();
        let file=dir.path().join("output");
        fs::write(&file,[0xff]).unwrap();
        assert!(bounded_read(&file).is_err());
        fs::File::create(&file).unwrap().set_len(LIMIT+1).unwrap();
        assert!(bounded_read(&file).unwrap_err().contains("size limit"));
    }
}
