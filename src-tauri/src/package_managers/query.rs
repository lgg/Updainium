use super::{directories, is_candidate, MANAGERS};
use super::adapters;
use serde::{Deserialize, Serialize};
use std::{fs::{self, File, OpenOptions}, io::Read, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::{AtomicU64, Ordering}, time::{Duration, Instant}};

const MAX_OUTPUT: u64 = 4 * 1024 * 1024;
const MAX_ROWS: usize = 10000;
const TIMEOUT: Duration = Duration::from_secs(30);
static NEXT: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ManagerQuery {
    Version,
    Installed,
    Updates,
    Search { query: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub id: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub scope: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct QueryResult {
    pub manager: String,
    pub version: Option<String>,
    pub packages: Vec<Package>,
    pub truncated: bool,
}

#[derive(Clone, Copy)]
pub(super) enum Output {
    Version,
    Tabs,
    Pipe,
    Words,
    Brew(&'static str),
    AptInstalled,
    AptSearch,
    Flatpak,
    Macports,
    Snap,
    PacmanSearch,
    AptUpdates,
    ArrowUpdates,
    ChocolateyUpdates,
}

pub(super) struct Plan {
    pub executable: &'static str,
    pub args: Vec<String>,
    pub output: Output,
    pub source: Option<&'static str>,
    pub scope: Option<&'static str>,
}

fn find_executable(name: &str, dirs: &[PathBuf]) -> Result<PathBuf, String> {
    dirs.iter().filter(|dir| dir.is_absolute()).map(|dir| dir.join(name))
        .find(|path| is_candidate(path)).ok_or_else(|| format!("Required local executable {name} was not found."))
}

struct Capture { path: PathBuf }
impl Capture {
    fn new() -> Result<(Self, File), String> {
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
    fn len(&self) -> Result<u64,String> { fs::metadata(&self.path).map(|meta|meta.len()).map_err(|_|"Could not inspect package query output.".into()) }
    fn read(&self) -> Result<String,String> {
        let mut bytes=Vec::new();
        File::open(&self.path).and_then(|file| file.take(MAX_OUTPUT+1).read_to_end(&mut bytes)).map_err(|_|"Could not read package query output.")?;
        if bytes.len() as u64 > MAX_OUTPUT { return Err("Package query output exceeded its size limit.".into()); }
        String::from_utf8(bytes).map_err(|_|"Package manager returned non-UTF-8 output.".into())
    }
}
impl Drop for Capture { fn drop(&mut self) { let _=fs::remove_file(&self.path); } }

fn run(executable: &Path, args: &[String], deadline: Instant, empty_exit_one:bool) -> Result<String,String> {
    if Instant::now() >= deadline { return Err("Package query timed out.".into()); }
    let (stdout, out)=Capture::new()?;
    let (stderr, err)=Capture::new()?;
    let mut command=Command::new(executable);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::from(out)).stderr(Stdio::from(err))
        .env("LC_ALL","C").env("LANG","C").env("NO_COLOR","1").env("HOMEBREW_NO_AUTO_UPDATE","1").env("HOMEBREW_NO_ANALYTICS","1");
    #[cfg(windows)] { use std::os::windows::process::CommandExt; command.creation_flags(0x08000000); }
    let mut child=command.spawn().map_err(|_|"Could not start the local package manager.")?;
    loop {
        let exceeded=stdout.len().and_then(|a|stderr.len().map(|b|a.saturating_add(b)>MAX_OUTPUT));
        let status=child.try_wait();
        match (exceeded,status) {
            (Ok(false),Ok(Some(status))) => {
                if !status.success() && !(empty_exit_one && status.code()==Some(1) && stdout.len()?==0 && stderr.len()?==0) { return Err(format!("Package manager query failed (exit {}).",status.code().map(|v|v.to_string()).unwrap_or_else(||"unknown".into()))); }
                return stdout.read();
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

pub(super) fn valid_search(value: &str) -> bool {
    !value.is_empty() && value.len()<=128 && !value.starts_with('-') &&
        value.bytes().all(|b|b.is_ascii_alphanumeric() || b" ._+-".contains(&b)) && value.trim()==value
}

pub(super) fn package(id: &str, version: Option<&str>, source: Option<&str>, scope: Option<&str>) -> Option<Package> {
    let id=id.trim();
    if id.is_empty() || id.len()>256 || id.starts_with('-') || !id.bytes().all(|b|b.is_ascii_alphanumeric() || b"._+@:/-".contains(&b)) { return None; }
    let field=|value:Option<&str>|value.map(str::trim).filter(|v|!v.is_empty() && v.len()<=256 && !v.chars().any(char::is_control)).map(str::to_owned);
    Some(Package {id:id.into(),version:field(version),source:field(source),scope:field(scope)})
}

pub(super) fn parse(text: &str, plan: &Plan) -> Vec<Package> {
    let mut result=Vec::new();
    for line in text.lines() {
        let row=match plan.output {
            Output::Tabs|Output::Pipe|Output::Flatpak|Output::AptInstalled => {
                let sep=if matches!(plan.output,Output::Pipe) {'|'} else {'\t'};
                let fields:Vec<_>=line.split(sep).collect();
                match (plan.output,fields.as_slice()) {
                    (Output::AptInstalled,[id,ver,state]) if state.starts_with("ii") => package(id,Some(ver),plan.source,plan.scope),
                    (Output::Flatpak,[id,ver,remote,scope]) if matches!(*scope,"user"|"system") => package(id,Some(ver),Some(remote),Some(scope)),
                    (Output::Tabs|Output::Pipe,[id,ver]) => package(id,Some(ver),plan.source,plan.scope),
                    _=>None,
                }
            },
            Output::AptUpdates => {
                let mut fields=line.split_whitespace();
                let name=fields.next().and_then(|part|part.split_once('/')).map(|(name,_)|name);
                let version=fields.next();
                let arch=fields.next();
                name.zip(version).zip(arch).and_then(|((name,version),arch)|{
                    if !line.contains("[upgradable from:"){return None;}
                    package(&format!("{name}:{arch}"),Some(version),plan.source,plan.scope)
                })
            },
            Output::ArrowUpdates => {
                let fields:Vec<_>=line.split_whitespace().collect();
                match fields.as_slice(){
                    [id,_old,"->",new,..]|[id,_old,"<",new,..]=>package(id,Some(new.trim_start_matches('@')),plan.source,plan.scope),
                    _=>None,
                }
            },
            Output::ChocolateyUpdates => {
                let fields:Vec<_>=line.split('|').collect();
                match fields.as_slice(){
                    [id,_current,new,pinned] if pinned.eq_ignore_ascii_case("false")=>package(id,Some(new),plan.source,plan.scope),
                    _=>None,
                }
            },
            Output::AptSearch => line.split_once(" - ").and_then(|(id,_)|package(id,None,plan.source,plan.scope)),
            Output::Words|Output::Brew(_)|Output::Macports|Output::Snap|Output::PacmanSearch => {
                let mut fields=line.split_whitespace();
                let id=fields.next(); let ver=fields.next();
                match plan.output {
                    Output::Words => id.zip(ver).and_then(|(id,ver)|package(id,Some(ver),plan.source,plan.scope)),
                    Output::Brew(kind) => id.and_then(|id|package(id,ver,Some(kind),plan.scope)),
                    Output::Macports => id.zip(ver).filter(|(_,ver)|ver.starts_with('@')).and_then(|(id,ver)|package(id,Some(ver.trim_start_matches('@')),plan.source,plan.scope)),
                    Output::Snap => id.zip(ver).filter(|(id,_)|*id!="Name").and_then(|(id,ver)|package(id,Some(ver),plan.source,plan.scope)),
                    Output::PacmanSearch => if line.starts_with(char::is_whitespace) { None } else {
                        id.zip(ver).and_then(|(id,ver)|id.split_once('/').and_then(|(repo,name)|package(name,Some(ver),Some(repo),plan.scope)))
                    },
                    _=>None,
                }
            },
            Output::Version=>None,
        };
        if let Some(row)=row { result.push(row); if result.len()>MAX_ROWS {break;} }
    }
    result
}

pub fn query(manager: &str, request: ManagerQuery) -> Result<QueryResult,String> {
    let descriptor=MANAGERS.iter().find(|item|item.id==manager && item.platform==std::env::consts::OS).ok_or("Unknown manager or unsupported operating system.")?;
    let dirs=directories(std::env::var_os("PATH"),descriptor.platform);
    let primary=descriptor.executables.iter().find_map(|name|find_executable(name,&dirs).ok()).ok_or("Package manager is not installed or not on PATH.")?;
    let plans=adapters::plans(manager,&primary,&request)?;
    let deadline=Instant::now()+TIMEOUT;
    let mut packages=Vec::new(); let mut version=None; let mut truncated=false;
    for plan in plans {
        let exe=find_executable(plan.executable,&dirs)?;
        let output=run(&exe,&plan.args,deadline,manager=="pacman" && matches!(&request,ManagerQuery::Updates))?;
        if matches!(plan.output,Output::Version) {
            version=output.lines().map(str::trim).find(|line|!line.is_empty()).map(|line|line.chars().take(256).collect());
            if version.is_none() {return Err("Package manager returned no version.".into());}
        } else {
            packages.extend(parse(&output,&plan));
            if packages.len()>MAX_ROWS {packages.truncate(MAX_ROWS);truncated=true;break;}
        }
    }
    Ok(QueryResult {manager:manager.into(),version,packages,truncated})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rejects_search_flags_and_shell_syntax() {
        for input in ["--help","-x","foo;bar","$(id)","x\n"," x","x|y","x\\y"] { assert!(!valid_search(input),"{input}"); }
        assert!(valid_search("visual-studio code"));
    }
    #[test] fn parses_installed_scope_and_rejects_malformed_rows() {
        let plan=Plan{executable:"flatpak",args:vec![],output:Output::Flatpak,source:None,scope:None};
        let rows=parse("org.example.App\t1.2\tflathub\tuser\norg.example.App\t2\tflathub\tsystem\nbad id\t1\tflathub\tuser\norg.bad\t1\tflathub\tunknown",&plan);
        assert_eq!(rows.len(),2);assert_eq!(rows[0].scope.as_deref(),Some("user"));assert_eq!(rows[1].scope.as_deref(),Some("system"));
    }
    #[test] fn apt_ignores_non_installed_and_pacman_preserves_repo() {
        let plan=Plan{executable:"dpkg-query",args:vec![],output:Output::AptInstalled,source:None,scope:Some("system")};
        let rows=parse("curl:amd64\t8.1\tii \nold\t1\trc \nmalformed",&plan);
        assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"curl:amd64");
        let plan=Plan{output:Output::PacmanSearch,..plan};
        let rows=parse("extra/firefox 120 [installed]\n    description\ncore/curl 8.1",&plan);
        assert_eq!(rows.len(),2);assert_eq!(rows[0].source.as_deref(),Some("extra"));
    }
}
