use super::is_candidate;
use std::{fs::{self, File, OpenOptions}, io::Read, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::{AtomicU64, AtomicBool, Ordering}, time::{Duration, Instant}};

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
static NEXT: AtomicU64 = AtomicU64::new(0);

pub(super) fn find_executable(name: &str, dirs: &[PathBuf]) -> Result<PathBuf, String> {
    dirs.iter().filter(|dir| dir.is_absolute()).map(|dir| dir.join(name))
        .find(|path| is_candidate(path)).ok_or_else(|| format!("Required local executable {name} was not found."))
}

pub(crate) struct Capture { path: PathBuf }
impl Capture {
    pub(crate) fn new() -> Result<(Self, File), String> {
        for _ in 0..32 {
            let path = std::env::temp_dir().join(format!("updainium-query-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            let mut opts = OpenOptions::new();
            opts.write(true).create_new(true);
            #[cfg(unix)] { use std::os::unix::fs::OpenOptionsExt; opts.mode(0o600); }
            match opts.open(&path) {
                Ok(file) => return Ok((Self {path},file)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Err("Could not create a private package query output file.".into()),
            }
        }
        Err("Could not allocate a package query output file.".into())
    }
    pub(crate) fn len(&self) -> Result<u64,String> { fs::metadata(&self.path).map(|meta|meta.len()).map_err(|_|"Could not inspect package query output.".into()) }
    pub(crate) fn read(&self) -> Result<String,String> {
        let mut bytes=Vec::new();
        File::open(&self.path).and_then(|file| file.take(MAX_OUTPUT+1).read_to_end(&mut bytes)).map_err(|_|"Could not read package query output.")?;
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

fn capture_prepared(mut command:Command,deadline:Instant,cancel:Option<&AtomicBool>)->Result<(std::process::ExitStatus,Capture,Capture),String>{
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Native query cancelled.".into());}
    if Instant::now() >= deadline { return Err("Native query timed out.".into()); }
    let (stdout, out)=Capture::new()?;
    let (stderr, err)=Capture::new()?;
    command.stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err));
    let mut child=command.spawn().map_err(|_|"Could not start the local package manager.")?;
    loop {
        if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){
            let _=child.kill();let _=child.wait();return Err("Package query cancelled.".into());
        }
        let exceeded=stdout.len().and_then(|a|stderr.len().map(|b|a.saturating_add(b)>MAX_OUTPUT));
        let status=child.try_wait();
        match (exceeded,status) {
            (Ok(false),Ok(Some(status))) => {
                if Instant::now()>=deadline{return Err("Package query timed out.".into());}
                if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Package query cancelled.".into());}
                return Ok((status,stdout,stderr));
            }
            (Ok(false),Ok(None)) if Instant::now()<deadline => std::thread::sleep(Duration::from_millis(40)),
            (output,status) => {
                let _=child.kill();
                let _=child.wait();
                return Err(if matches!(output,Ok(true)) {"Package query output exceeded its size limit."} else if output.is_err()||status.is_err() {"Could not monitor package manager query."} else {"Package query timed out."}.into());
            }
        }
    }
}

pub(crate) fn run(executable:&Path,args:&[String],deadline:Instant,empty_exit_one:bool,cancel:Option<&AtomicBool>)->Result<String,String>{
    let (status,stdout,stderr)=capture_command(executable,args,deadline,cancel)?;
    if executable.file_name().and_then(|v|v.to_str())==Some("winget.exe")&&status.code().map(|v|v as u32)==Some(0x8A150014){return Ok("\0winget-no-applications".into());}
    if !status.success()&&!(empty_exit_one&&status.code()==Some(1)&&stdout.len()?==0&&stderr.len()?==0){return Err(format!("Package manager query failed (exit {}).",status.code().map(|v|v.to_string()).unwrap_or_else(||"unknown".into())));}
    stdout.read()
}
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) fn run_raw(executable:&Path,args:&[String],deadline:Instant)->Result<(Option<i32>,String,String),String>{
    let (status,stdout,stderr)=capture_command(executable,args,deadline,None)?;
    Ok((status.code(),stdout.read()?,stderr.read()?))
}

#[cfg(windows)]
pub(crate) fn run_raw_command(command:Command,deadline:Instant)->Result<(Option<i32>,String,String),String>{
    let (status,stdout,stderr)=capture_prepared(command,deadline,None)?;
    Ok((status.code(),stdout.read()?,stderr.read()?))
}
