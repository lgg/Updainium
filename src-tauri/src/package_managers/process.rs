use super::is_candidate;
use std::{fs::{self, File, OpenOptions}, io::{Read,Seek,SeekFrom}, path::{Path, PathBuf}, process::{Child,Command,ExitStatus,Stdio}, sync::atomic::{AtomicU64, AtomicBool, Ordering}, time::{Duration, Instant}};

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) fn find_executable(name: &str, dirs: &[PathBuf]) -> Result<PathBuf, String> {
    let mut candidates=dirs.iter().filter(|dir|dir.is_absolute()).map(|dir|dir.join(name)).filter(|path|is_candidate(path));
    let first=candidates.next().ok_or_else(||format!("Required local executable {name} was not found."))?;
    if name=="brew"{
        let canonical=fs::canonicalize(&first).map_err(|_|"Cannot verify Homebrew executable identity.")?;
        for candidate in candidates{
            if fs::canonicalize(candidate).map_err(|_|"Cannot verify Homebrew executable identity.")?!=canonical{
                return Err("Multiple Homebrew installations found. Select a single installation before managing packages.".into());
            }
        }
    }
    Ok(first)
}

pub(crate) struct Capture { path: PathBuf, file: File }
impl Capture {
    pub(crate) fn new() -> Result<(Self, File), String> {
        for _ in 0..32 {
            let path = std::env::temp_dir().join(format!("updainium-query-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let mut opts = OpenOptions::new();
            opts.read(true).write(true).create_new(true);
            #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
            match opts.open(&path) {
                Ok(file) => match file.try_clone(){
                    Ok(writer)=>return Ok((Self{path,file},writer)),
                    Err(_)=>{drop(file);let _=fs::remove_file(path);return Err("Could not duplicate private query output handle.".into());}
                },
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("Could not create a private package query output file.".into()),
            }
        }
        Err("Could not allocate a package query output file.".into())
    }
    pub(crate) fn len(&self) -> Result<u64,String> { self.file.metadata().map(|meta|meta.len()).map_err(|_|"Could not inspect package query output.".into()) }
    pub(crate) fn read(&self) -> Result<String,String> {
        let mut bytes=Vec::new();
        let mut file=self.file.try_clone().map_err(|_|"Could not duplicate query output handle.")?;
        file.seek(SeekFrom::Start(0)).and_then(|_|file.take(MAX_OUTPUT+1).read_to_end(&mut bytes)).map_err(|_|"Could not read package query output.")?;
        if bytes.len() as u64 > MAX_OUTPUT { return Err("Package query output exceeded its size limit.".into()); }
        String::from_utf8(bytes).map_err(|_|"Package manager returned non-UTF-8 output.".into())
    }
}
impl Drop for Capture { fn drop(&mut self) { let _=fs::remove_file(&self.path); } }

pub(super) fn native_command(executable:&Path,args:&[String],structured:bool)->Result<Command,String>{
    let mut command=if executable.extension().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case("ps1")) {
        let root=std::env::var_os("SystemRoot").map(PathBuf::from).filter(|p|p.is_absolute()).ok_or("Windows system directory is unavailable.")?;
        let powershell=root.join(r"System32\WindowsPowerShell\v1.0\powershell.exe");
        if !cfg!(windows)||!is_candidate(&powershell){return Err("Windows PowerShell is unavailable.".into());}
        let mut command=Command::new(powershell);
        command.args(["-NoLogo","-NoProfile","-NonInteractive"]);
        if structured{
            command.args(["-Command",r#"$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding($false); $a = @(ConvertFrom-Json $env:UPDAINIUM_SCOOP_ARGS); $global:LASTEXITCODE = 0; $rows = @(& $env:UPDAINIUM_SCOOP_SCRIPT @a); if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }; ConvertTo-Json -InputObject $rows -Depth 8 -Compress"#]).env("UPDAINIUM_SCOOP_SCRIPT",executable).env("UPDAINIUM_SCOOP_ARGS",serde_json::to_string(args).map_err(|_|"Could not encode Scoop arguments.")?);
        }else{command.arg("-File").arg(executable).args(args);}
        command
    }else{
        if structured{return Err("Structured Scoop queries require PowerShell.".into());}
        let mut command=Command::new(executable);command.args(args);command
    };
    command.env("LC_ALL","C").env("LANG","C").env("NO_COLOR","1").env("HOMEBREW_NO_AUTO_UPDATE","1").env("HOMEBREW_NO_ANALYTICS","1");
    #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    Ok(command)
}

fn capture_command(executable: &Path, args: &[String], deadline: Instant,cancel:Option<&AtomicBool>) -> Result<(std::process::ExitStatus,Capture,Capture),String> {
    let structured=executable.file_name().and_then(|v|v.to_str())==Some("scoop.ps1")&&args.first().is_some_and(|v|matches!(v.as_str(),"status"|"search"));
    capture_prepared(native_command(executable,args,structured)?,deadline,cancel)
}

// Native query helpers may spawn interpreters or subprocesses. Own only the
// group/job created for this invocation; never kill processes by image name.
#[cfg(windows)]
struct QueryJob(std::os::windows::io::OwnedHandle);
#[cfg(windows)]
impl QueryJob{
    fn new()->Result<Self,String>{
        use std::os::windows::io::{AsRawHandle,FromRawHandle,OwnedHandle};
        use windows_sys::Win32::System::JobObjects::{CreateJobObjectW,SetInformationJobObject,JobObjectExtendedLimitInformation,JOBOBJECT_EXTENDED_LIMIT_INFORMATION,JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE};
        let raw=unsafe{CreateJobObjectW(std::ptr::null(),std::ptr::null())};
        if raw.is_null(){return Err("Could not allocate native query job.".into());}
        let handle=unsafe{OwnedHandle::from_raw_handle(raw)};
        let mut limits=JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags=JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        if unsafe{SetInformationJobObject(handle.as_raw_handle(),JobObjectExtendedLimitInformation,(&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),std::mem::size_of_val(&limits) as u32)}==0{return Err("Could not configure native query job.".into());}
        Ok(Self(handle))
    }
    fn assign(&self,child:&Child)->Result<(),String>{
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::System::JobObjects::AssignProcessToJobObject;
        if unsafe{AssignProcessToJobObject(self.0.as_raw_handle(),child.as_raw_handle())}==0{return Err("Could not contain native query process.".into());}Ok(())
    }
}
#[cfg(unix)]
fn terminate_group(child:&Child){
    // The unreaped direct child reserves the group ID until wait completes.
    // Processes that deliberately leave the group are outside this boundary.
    let pid=child.id() as libc::pid_t;
    if pid>1{unsafe{libc::kill(-pid,libc::SIGKILL);}}
}
#[cfg(unix)]
fn exited(child:&mut Child)->std::io::Result<Option<ExitStatus>>{
    // Observe without reaping, so we can terminate remaining group members
    // before the process ID can be reused by an unrelated process.
    let mut info:libc::siginfo_t=unsafe{std::mem::zeroed()};
    let result=unsafe{libc::waitid(libc::P_PID,child.id() as libc::id_t,&mut info,libc::WEXITED|libc::WNOHANG|libc::WNOWAIT)};
    if result!=0{
        let error=std::io::Error::last_os_error();
        if error.kind()==std::io::ErrorKind::Interrupted{return Ok(None);}
        return Err(error);
    }
    if info.si_signo==0{return Ok(None);}
    terminate_group(child);
    child.wait().map(Some)
}
#[cfg(not(unix))]
fn exited(child:&mut Child)->std::io::Result<Option<ExitStatus>>{child.try_wait()}
pub(super) fn capture_prepared(mut command:Command,deadline:Instant,cancel:Option<&AtomicBool>)->Result<(ExitStatus,Capture,Capture),String>{
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Native query cancelled.".into());}
    if Instant::now() >= deadline { return Err("Native query timed out.".into()); }
    let (stdout, out)=Capture::new()?;
    let (stderr, err)=Capture::new()?;
    command.stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err));
    let status=run_contained(command,deadline,cancel,Duration::from_millis(40),||{
        if stdout.len()?.saturating_add(stderr.len()?)>MAX_OUTPUT{return Err("Package query output exceeded its size limit.".into());}
        Ok(())
    })?;
    Ok((status,stdout,stderr))
}
/// Bounded helper execution, not for launching apps or interactive installers.
pub(crate) fn run_contained(mut command:Command,deadline:Instant,cancel:Option<&AtomicBool>,poll:Duration,mut monitor:impl FnMut()->Result<(),String>)->Result<ExitStatus,String>{
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Native query cancelled.".into());}
    if Instant::now()>=deadline{return Err("Native query timed out.".into());}
    monitor()?;
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Native query cancelled.".into());}
    if Instant::now()>=deadline{return Err("Native query timed out.".into());}
    #[cfg(unix)]{
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]let job=QueryJob::new()?;
    let mut child=command.spawn().map_err(|_|"Could not start the local package manager.")?;
    #[cfg(windows)]if let Err(error)=job.assign(&child){let _=child.kill();let _=child.wait();return Err(error);}
    let mut reaped=false;
    let outcome=loop{
        if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){break Err("Package query cancelled.".to_owned());}
        if Instant::now()>=deadline{break Err("Package query timed out.".to_owned());}
        if let Err(error)=monitor(){break Err(error);}
        if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){break Err("Package query cancelled.".to_owned());}
        if Instant::now()>=deadline{break Err("Package query timed out.".to_owned());}
        match exited(&mut child){
            Ok(Some(status))=>{reaped=true;break Ok(status);},
            Ok(None)=>std::thread::sleep(poll.min(deadline.saturating_duration_since(Instant::now()))),
            Err(_)=>break Err("Could not monitor native helper.".to_owned()),
        }
    };
    #[cfg(windows)]drop(job);
    if !reaped{
        #[cfg(unix)]terminate_group(&child);
        let _=child.kill();let _=child.wait();
    }
    let status=outcome?;
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Package query cancelled.".into());}
    if Instant::now()>=deadline{return Err("Package query timed out.".into());}
    monitor()?;
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Package query cancelled.".into());}
    if Instant::now()>=deadline{return Err("Package query timed out.".into());}
    Ok(status)
}

pub(super) struct QueryOutput{pub stdout:String,pub uncertain:bool}
/// An unknown diagnostic is evidence of incomplete observation, not absence.
/// Never propagate raw stderr (which may contain private repository details).
pub(super) fn diagnostic_uncertain(executable:&Path,stderr:&str)->bool{
    let name=executable.file_name().and_then(|v|v.to_str()).unwrap_or("").to_ascii_lowercase();
    stderr.lines().map(str::trim).filter(|line|!line.is_empty()).any(|line|{
        !matches!(name.as_str(),"apt"|"apt.exe"|"apt-get"|"apt-cache")||
        line!="WARNING: apt does not have a stable CLI interface. Use with caution in scripts."
    })
}
pub(super) fn run_query(executable:&Path,args:&[String],deadline:Instant,empty_exit_one:bool,cancel:Option<&AtomicBool>)->Result<QueryOutput,String>{
    let (status,stdout,stderr)=capture_command(executable,args,deadline,cancel)?;
    let no_applications=executable.file_name().and_then(|v|v.to_str()).is_some_and(|v|v.eq_ignore_ascii_case("winget.exe"))&&status.code().map(|v|v as u32)==Some(0x8A150014);
    if !no_applications&&!status.success()&&!(empty_exit_one&&status.code()==Some(1)&&stdout.len()?==0&&stderr.len()?==0){return Err(format!("Package manager query failed (exit {}).",status.code().map(|v|v.to_string()).unwrap_or_else(||"unknown".into())));}
    let diagnostics=stderr.read()?;
    let uncertain=diagnostic_uncertain(executable,&diagnostics);
    Ok(QueryOutput{stdout:if no_applications{"\0winget-no-applications".into()}else{stdout.read()?},uncertain})
}
/// Direct identity/authority consumers require complete evidence.
pub(crate) fn run(executable:&Path,args:&[String],deadline:Instant,empty_exit_one:bool,cancel:Option<&AtomicBool>)->Result<String,String>{
    let output=run_query(executable,args,deadline,empty_exit_one,cancel)?;
    if output.uncertain{return Err("Package manager reported incomplete or unrecognized diagnostics.".into());}
    Ok(output.stdout)
}
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) fn run_raw(executable:&Path,args:&[String],deadline:Instant)->Result<(Option<i32>,String,String),String>{
    let (status,stdout,stderr)=capture_command(executable,args,deadline,None)?;
    Ok((status.code(),stdout.read()?,stderr.read()?))
}

#[cfg(any(windows,target_os="linux"))]
pub(crate) fn run_raw_command(command:Command,deadline:Instant)->Result<(Option<i32>,String,String),String>{
    let (status,stdout,stderr)=capture_prepared(command,deadline,None)?;
    Ok((status.code(),stdout.read()?,stderr.read()?))
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn capture_reads_the_original_opened_handle(){
        use std::io::Write;
        let (capture,mut writer)=Capture::new().unwrap();
        writer.write_all(b"native output").unwrap();drop(writer);
        assert_eq!(capture.len().unwrap(),13);
        assert_eq!(capture.read().unwrap(),"native output");
        assert_eq!(capture.read().unwrap(),"native output");
    }
    #[cfg(unix)]
    #[test]fn query_cancellation_stops_its_own_subprocess_group(){
        let path=std::env::temp_dir().join(format!("updainium-query-orphan-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
        let mut command=Command::new("/bin/sh");
        command.args(["-c","(sleep 1; printf orphan > \"$1\") & wait","query-test"]).arg(&path);
        let result=capture_prepared(command,Instant::now()+Duration::from_millis(150),None);
        assert!(result.err().unwrap().contains("timed out"));
        std::thread::sleep(Duration::from_millis(1100));
        assert!(!path.exists(),"query child survived its deadline");
    }
    #[cfg(unix)]
    #[test]fn completed_query_does_not_leave_output_writers(){
        let mut command=Command::new("/bin/sh");
        command.args(["-c","(sleep 1; printf late) & printf early"]);
        let (_,stdout,_)=capture_prepared(command,Instant::now()+Duration::from_secs(3),None).unwrap();
        std::thread::sleep(Duration::from_millis(1100));
        assert_eq!(stdout.read().unwrap(),"early");
    }
}

#[cfg(unix)]
#[test]
fn brew_discovery_rejects_multiple_executables_but_accepts_aliases(){
    use std::os::unix::fs::{PermissionsExt,symlink};
    let root=std::env::temp_dir().join(format!("updainium-brew-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
    let a=root.join("a");let b=root.join("b");fs::create_dir_all(&a).unwrap();fs::create_dir_all(&b).unwrap();
    fs::write(a.join("brew"),b"fixture").unwrap();fs::set_permissions(a.join("brew"),fs::Permissions::from_mode(0o700)).unwrap();
    symlink(a.join("brew"),b.join("brew")).unwrap();
    assert_eq!(find_executable("brew",&[a.clone(),b.clone()]).unwrap(),a.join("brew"));
    fs::remove_file(b.join("brew")).unwrap();fs::write(b.join("brew"),b"other").unwrap();fs::set_permissions(b.join("brew"),fs::Permissions::from_mode(0o700)).unwrap();
    assert!(find_executable("brew",&[a.clone(),b.clone()]).is_err());
    assert!(find_executable("brew",&[b,a]).is_err());
    fs::remove_dir_all(root).unwrap();
}
