use super::{directories, is_candidate};
use super::adapters;
use serde::{Deserialize, Serialize};
use std::{fs::{self, File, OpenOptions}, io::Read, path::{Path, PathBuf}, process::{Command, Stdio}, sync::atomic::{AtomicU64, AtomicBool, Ordering}, time::{Duration, Instant}};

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
    Resolve { id:String,source:String },
    #[serde(rename_all="camelCase")]
    Exact { id:String,scope:String,updates:bool },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Package {
    pub id: String,
    pub version: Option<String>,
    pub source: Option<String>,
    pub scope: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub variant: Option<String>,
    #[serde(skip_serializing_if="Option::is_none")]
    pub channel: Option<String>,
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
    BrewInventory,
    BrewUpdates,
    AptInstalled,
    RpmInventory,
    AptSearch,
    Flatpak,
    Macports,
    Snap,
    SnapUpdates,
    SnapSearch,
    FlatpakSearch,
    BrewSearch,
    BrewResolve,
    AptResolve,
    MacportsSearch,
    AurBaseline,
    AurUpdates,
    PacmanSearch,
    AptUpdates,
    ArrowUpdates,
    ChocolateyUpdates,
    Winget,
    WingetUpdates,
    Scoop,
    ScoopBaseline,
    ScoopUpdates,
    ScoopSearch,
}

pub(super) struct Plan {
    pub executable: &'static str,
    pub args: Vec<String>,
    pub output: Output,
    pub source: Option<&'static str>,
    pub scope: Option<&'static str>,
}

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
    if cancel.is_some_and(|flag|flag.load(Ordering::Acquire)){return Err("Package query cancelled.".into());}
    if Instant::now() >= deadline { return Err("Package query timed out.".into()); }
    let (stdout, out)=Capture::new()?;
    let (stderr, err)=Capture::new()?;
    let structured=executable.file_name().and_then(|v|v.to_str())==Some("scoop.ps1")&&args.first().is_some_and(|v|matches!(v.as_str(),"status"|"search"));
    let mut command=native_command(executable,args,structured)?;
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
#[cfg(target_os="linux")]
pub(crate) fn run_raw(executable:&Path,args:&[String],deadline:Instant)->Result<(Option<i32>,String,String),String>{
    let (status,stdout,stderr)=capture_command(executable,args,deadline,None)?;
    Ok((status.code(),stdout.read()?,stderr.read()?))
}
pub(super) fn verify_winget_reference(executable:&Path,manager:&str,id:&str)->Result<(),String>{
    let source=match manager{"winget"=>"winget","msstore"=>"msstore",_=>return Err("Unsupported WinGet source.".into())};
    let plan=Plan{executable:"winget.exe",args:vec!["search".into(),"--id".into(),id.into(),"--exact".into(),"--source".into(),source.into(),"--disable-interactivity".into()],output:Output::Winget,source:Some(source),scope:None};
    let output=run(executable,&plan.args,Instant::now()+TIMEOUT,false,None)?;
    let (rows,partial)=parse_winget(&output,&plan)?;
    if partial||rows.len()!=1||rows[0].id!=id{return Err("The selected source did not confirm the exact package ID and casing.".into());}
    Ok(())
}
pub(super) fn verify_flatpak_reference(executable:&Path,scope:&str,remote:&str,reference:&str)->Result<(),String>{
    let scope=match scope{"user"=>"--user","system"=>"--system",_=>return Err("Unsupported Flatpak scope.".into())};
    let output=run(executable,&["remote-info".into(),scope.into(),"--show-ref".into(),remote.into(),reference.into()],Instant::now()+TIMEOUT,false,None)?;
    if output.trim()!=reference{return Err("The remote did not confirm the exact application reference.".into());}
    Ok(())
}
fn flatpak_search_arch(row:&mut Package,arch:&str){
    if let Some(branch)=row.channel.take(){
        let valid=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b));
        if valid(arch)&&valid(&branch)&&row.source.as_deref().is_some_and(valid){row.variant=Some(format!("{arch}/{branch}"));}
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
    Some(Package {id:id.into(),version:field(version),source:field(source),scope:field(scope),variant:None,channel:None})
}

pub(super) fn parse(text: &str, plan: &Plan) -> Vec<Package> {
    let mut result=Vec::new();
    for line in text.lines() {
        let row=match plan.output {
            Output::Tabs|Output::Pipe|Output::Flatpak|Output::AptInstalled|Output::RpmInventory => {
                let sep=if matches!(plan.output,Output::Pipe) {'|'} else {'\t'};
                let fields:Vec<_>=line.split(sep).collect();
                match (plan.output,fields.as_slice()) {
                    (Output::AptInstalled,[id,ver,state]) if state.starts_with("ii") => package(id,Some(ver),plan.source,plan.scope),
                    (Output::Flatpak,[reference,ver,remote]) => flatpak_package(reference,ver,remote,plan.scope),
                    (Output::Tabs|Output::Pipe,[id,ver]) => package(id,Some(ver),plan.source,plan.scope),
                    (Output::RpmInventory,[id,ver]) => {let normalized=if ver.contains(':'){ver.to_string()}else{format!("0:{ver}")};package(id,Some(&normalized),plan.source,plan.scope)},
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
            Output::ArrowUpdates|Output::AurUpdates => {
                let fields:Vec<_>=line.split_whitespace().collect();
                match fields.as_slice(){
                    [id,_old,"->",new,..]|[id,_old,"<",new,..]=>package(id,Some(new.trim_start_matches('@')),plan.source,plan.scope),
                    [id,new] if matches!(plan.output,Output::AurUpdates)=>package(id,Some(new),plan.source,plan.scope),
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
            Output::FlatpakSearch=>{
                let fields:Vec<_>=line.split('\t').collect();
                match fields.as_slice(){[id,version,branch,remotes] if !remotes.contains(',')&& !branch.is_empty()=>{
                    let mut row=package(id,Some(version),Some(remotes),plan.scope);
                    if let Some(row)=&mut row{row.channel=Some(branch.to_string());}
                    row
                },_=>None}
            },
            Output::BrewSearch=>{
                let id=line.trim();
                package(id,None,plan.source,plan.scope)
            },
            Output::MacportsSearch=>{
                let fields:Vec<_>=line.split('\t').collect();
                if fields.len()>=2{package(fields[0],Some(fields[1].trim_start_matches('@')),plan.source,plan.scope)}else{None}
            },
            Output::AptSearch => line.split_once(" - ").and_then(|(id,_)|package(id,None,plan.source,plan.scope)),
            Output::Words|Output::AurBaseline|Output::Macports|Output::Snap|Output::SnapUpdates|Output::SnapSearch|Output::PacmanSearch => {
                let mut fields=line.split_whitespace();
                let id=fields.next(); let ver=fields.next();
                match plan.output {
                    Output::Words|Output::AurBaseline => id.zip(ver).and_then(|(id,ver)|package(id,Some(ver),plan.source,plan.scope)),
                    Output::Macports => id.zip(ver).filter(|(_,ver)|ver.starts_with('@')).and_then(|(id,ver)|package(id,Some(ver.trim_start_matches('@')),plan.source,plan.scope)),
                    Output::Snap|Output::SnapUpdates|Output::SnapSearch => {
                        if line.starts_with("Name ")||line.trim()=="All snaps up to date."||line.trim()=="No snaps are installed yet."{None}else{
                            id.zip(ver).filter(|(id,_)|id.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-')&&id.len()>=2).and_then(|(id,ver)|{
                                let mut row=package(id,Some(ver),plan.source,plan.scope)?;
                                if matches!(plan.output,Output::Snap){fields.next();row.channel=fields.next().map(str::to_owned);}
                                Some(row)
                            })
                        }
                    },
                    Output::PacmanSearch => if line.starts_with(char::is_whitespace) { None } else {
                        id.zip(ver).and_then(|(id,ver)|id.split_once('/').and_then(|(repo,name)|package(name,Some(ver),Some(repo),plan.scope)))
                    },
                    _=>None,
                }
            },
            Output::Version|Output::Winget|Output::WingetUpdates|Output::Scoop|Output::ScoopBaseline|Output::ScoopUpdates|Output::ScoopSearch|Output::BrewInventory|Output::BrewUpdates|Output::BrewResolve|Output::AptResolve=>None,
        };
        if let Some(row)=row { result.push(row); if result.len()>MAX_ROWS {break;} }
    }
    result
}

pub(super) fn valid_resolve_id(manager:&str,id:&str)->bool{
    if id.is_empty()||id.len()>256{return false;}
    let apt=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b"+.-".contains(&b));
    let brew=|v:&str|!v.is_empty()&&v.as_bytes()[0].is_ascii_alphanumeric()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._+@-".contains(&b));
    match manager{"apt"=>apt(id),"homebrew"=>matches!(id.split('/').count(),1|3)&&id.split('/').all(brew),_=>false}
}
fn parse_apt_resolve(text:&str,id:&str)->Result<Vec<Package>,String>{
    let mut rows=std::collections::BTreeMap::<String,Package>::new();
    let normalized=text.replace("\r\n","\n");
    for paragraph in normalized.split("\n\n").filter(|p|!p.trim().is_empty()){
        let field=|key:&str|{let mut fields=paragraph.lines().filter_map(|line|line.strip_prefix(key)).map(str::trim);let first=fields.next();if fields.next().is_some(){None}else{first}};
        let (Some(name),Some(arch),Some(version))=(field("Package:"),field("Architecture:"),field("Version:"))else{return Err("Incomplete APT package metadata.".into());};
        if name!=id||arch.is_empty()||!arch.as_bytes()[0].is_ascii_alphanumeric()||!arch.bytes().all(|b|b.is_ascii_lowercase()||b.is_ascii_digit()||b==b'-'){return Err("APT did not confirm the requested package identity.".into());}
        let full=format!("{name}:{arch}");
        let row=package(&full,Some(version),Some("apt"),Some("system")).filter(|p|p.version.is_some()).ok_or("Invalid APT package metadata.")?;
        if rows.get(&full).is_some_and(|old|old!=&row){return Err("APT returned conflicting versions for one architecture.".into());}
        rows.insert(full,row);
        if rows.len()>64{return Err("Too many package architectures.".into());}
    }
    if rows.is_empty(){return Err("APT could not resolve the package.".into());}
    Ok(rows.into_values().collect())
}
fn parse_brew_resolve(text:&str,id:&str,source:&str)->Result<Vec<Package>,String>{
    let json:serde_json::Value=serde_json::from_str(text).map_err(|_|"Homebrew did not return valid package metadata.")?;
    let field=if source=="formula"{"formulae"}else{"casks"};
    let items=json.get(field).and_then(|v|v.as_array()).ok_or("Incomplete Homebrew metadata.")?;
    if items.len()!=1{return Err("Homebrew did not resolve exactly one package.".into());}
    let entry=&items[0];
    let name=entry.get(if source=="formula"{"name"}else{"token"}).and_then(|v|v.as_str()).ok_or("Missing Homebrew package name.")?;
    let tap=entry.get("tap").and_then(|v|v.as_str()).ok_or("Missing Homebrew tap.")?;
    let full=format!("{tap}/{name}");
    if name.contains('/')||tap.split('/').count()!=2||!valid_resolve_id("homebrew",&full)||(id!=name&&id!=full){return Err("Homebrew did not confirm the requested package identity.".into());}
    let version=if source=="formula"{entry.get("versions").and_then(|v|v.get("stable")).and_then(|v|v.as_str())}else{entry.get("version").and_then(|v|v.as_str())};
    Ok(vec![package(&full,version,Some(source),Some("prefix")).ok_or("Invalid Homebrew package metadata.")?])
}
fn flatpak_package(reference:&str,version:&str,remote:&str,scope:Option<&str>)->Option<Package>{
    let mut parts=reference.trim().split('/');
    let first=parts.next()?;
    let id=if first=="app"{parts.next()?}else{first};
    let arch=parts.next()?;
    let branch=parts.next()?;
    if parts.next().is_some()||!matches!(scope,Some("user"|"system"))||remote.is_empty()||
        !id.contains('.')||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||
        [arch,branch].iter().any(|part|part.is_empty()||!part.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))||part.starts_with('-')||*part=="."||*part==".."){return None;}
    let mut row=package(id,Some(version),Some(remote),scope)?;
    row.variant=Some(format!("{arch}/{branch}"));
    Some(row)
}
fn parse_brew(text:&str,updates:bool)->Result<(Vec<Package>,bool),String>{
    let json:serde_json::Value=serde_json::from_str(text).map_err(|_|"Homebrew did not return valid inventory JSON.")?;
    let mut rows=Vec::new();let mut partial=false;
    for (field,kind) in [("formulae","formula"),("casks","cask")]{
        let packages=json.get(field).and_then(|v|v.as_array()).ok_or("Homebrew inventory is incomplete.")?;
        for entry in packages{
            if updates {match entry.get("outdated").and_then(|v|v.as_bool()){Some(false)=>continue,Some(true)=>{},None=>{partial=true;continue;}}if entry.get("pinned").and_then(|v|v.as_bool())==Some(true){continue;}}
            let name=entry.get(if kind=="formula"{"name"}else{"token"}).and_then(|v|v.as_str());
            let tap=entry.get("tap").and_then(|v|v.as_str());
            let Some((name,tap))=name.zip(tap)else{partial=true;continue;};
            if tap.split('/').count()!=2||name.contains('/'){partial=true;continue;}
            let owned_version;
            let version=if updates && kind=="formula"{
                let Some(stable)=entry.get("versions").and_then(|v|v.get("stable")).and_then(|v|v.as_str())else{partial=true;continue;};
                let revision=entry.get("revision").and_then(|v|v.as_u64()).unwrap_or(0);
                owned_version=if revision>0{format!("{stable}_{revision}")}else{stable.to_owned()};
                Some(owned_version.as_str())
            }else if updates{
                entry.get("version").and_then(|v|v.as_str())
            }else if kind=="formula"{
                entry.get("installed").and_then(|v|v.as_array()).filter(|v|v.len()==1).and_then(|v|v[0].get("version")).and_then(|v|v.as_str())
            }else{
                entry.get("installed").and_then(|v|v.as_str().or_else(||v.as_array().filter(|a|a.len()==1).and_then(|a|a[0].as_str())))
            };
            if let Some(row)=package(&format!("{tap}/{name}"),version,Some(kind),Some("prefix")){if row.version.is_none(){partial=true;}rows.push(row);}else{partial=true;}
            if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);return Ok((rows,true));}
        }
    }
    Ok((rows,partial))
}

// WinGet emits fixed-width tables, not a structured inventory API. Recognize
// known headers and reject rows with uncertain display widths rather than
// deriving an incorrect package identity from shifted columns.
fn winget_column_start(heading:&str,label:&str)->Option<usize>{
    let needle=format!(" {label}");
    heading.match_indices(needle.as_str()).find_map(|(offset,matched)|{
        let after=offset+matched.len();
        if after==heading.len()||heading.as_bytes().get(after)==Some(&b' '){
            Some(heading[..offset+1].chars().count())
        }else{None}
    })
}
fn winget_width_known(ch:char)->bool{
    (ch.is_ascii()&&!ch.is_ascii_control())||matches!(ch,'\u{0400}'..='\u{0482}'|'\u{048a}'..='\u{04ff}'|'…')
}
fn winget_truncated(value:&str)->bool{value.ends_with("...")||value.ends_with('…')}
fn winget_footer(value:&str)->bool{
    value.strip_suffix(" upgrades available.").or_else(||value.strip_suffix(" upgrade available.")).or_else(||value.strip_prefix("Доступны обновления: ").and_then(|v|v.strip_suffix('.'))).is_some_and(|v|v.parse::<usize>().is_ok())
}
fn parse_winget(text:&str,plan:&Plan)->Result<(Vec<Package>,bool),String>{
    if text=="\0winget-no-applications"{return Ok((vec![],false));}
    let lines:Vec<_>=text.lines().collect();
    let (header,columns)=lines.iter().enumerate().find_map(|(i,line)|{
        for columns in [["Name","Id","Version","Available","Match","Source"],["Имя","ИД","Версия","Доступно","Совпадение","Источник"]]{
            if line.starts_with(format!("{} ",columns[0]).as_str())&&winget_column_start(line,columns[1]).is_some()&&winget_column_start(line,columns[2]).is_some(){return Some((i,columns));}
        }
        None
    }).ok_or("WinGet output is not a recognized English or Russian table.")?;
    let heading=lines[header];
    let id_start=winget_column_start(heading,columns[1]).ok_or("Missing WinGet ID column.")?;
    let version_start=winget_column_start(heading,columns[2]).ok_or("Missing WinGet version column.")?;
    let available=winget_column_start(heading,columns[3]);
    let matched=winget_column_start(heading,columns[4]);
    let source=winget_column_start(heading,columns[5]);
    let end=[available,matched,source].into_iter().flatten().min();
    if id_start>=version_start||end.is_some_and(|v|v<=version_start)||
        (matches!(plan.output,Output::WingetUpdates)&&available.is_none())||
        available.zip(source).is_some_and(|(a,b)|a>=b){
        return Err("WinGet table columns are incomplete or out of order.".into());
    }
    if !lines.get(header+1).is_some_and(|line|line.trim().len()>10&&line.trim().bytes().all(|b|b==b'-')){return Err("WinGet table separator is missing.".into());}
    let mut rows=Vec::new();let mut partial=false;
    for line in lines.iter().skip(header+2){
        let trimmed=line.trim();
        if trimmed.is_empty()||winget_footer(trimmed){continue;}
        if !line.chars().all(winget_width_known){partial=true;continue;}
        let chars:Vec<_>=line.chars().collect();
        let column=|start:usize,end:Option<usize>|->Option<String>{
            let stop=end.unwrap_or(chars.len()).min(chars.len());
            chars.get(start..stop).map(|slice|slice.iter().collect::<String>().trim().to_owned())
        };
        let Some(id)=column(id_start,Some(version_start))else{partial=true;continue;};
        if id.is_empty()||id.contains(' ')||winget_truncated(&id){partial=true;continue;}
        if let Some(start)=source{
            if column(start,None).as_deref()!=plan.source{partial=true;continue;}
        }
        let version=if matches!(plan.output,Output::WingetUpdates){
            available.and_then(|start|column(start,source))
        }else{column(version_start,end)};
        let version=version.filter(|v|!v.is_empty()&&!matches!(v.as_str(),"Unknown"|"Неизвестно"|"Неизвестная"|"Неизвестный")&&!winget_truncated(v)&&v.is_ascii());
        if version.is_none()&&plan.scope.is_some(){partial=true;}
        if let Some(row)=package(&id,version.as_deref(),plan.source,plan.scope){rows.push(row);}else{partial=true;}
        if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);partial=true;break;}
    }
    if rows.is_empty(){partial=true;}
    Ok((rows,partial))
}

fn parse_scoop(text:&str)->Result<(Vec<Package>,bool),String>{
    let value:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Scoop did not return valid export JSON.")?;
    let apps=value.get("apps").and_then(|v|v.as_array()).ok_or("Scoop export has no app array.")?;
    let mut rows=Vec::new();let mut partial=false;
    for app in apps{
        let Some(id)=app.get("Name").and_then(|v|v.as_str())else{partial=true;continue};
        let Some(bucket)=app.get("Source").and_then(|v|v.as_str()).filter(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)))else{partial=true;continue};
        let info=app.get("Info").and_then(|v|v.as_str()).unwrap_or("");
        let scope=if info.contains("Global install"){"machine"}else{"user"};
        if let Some(row)=package(id,app.get("Version").and_then(|v|v.as_str()),Some(bucket),Some(scope)){if row.version.is_none(){partial=true;}rows.push(row);}else{partial=true;}
        if rows.len()>MAX_ROWS{rows.truncate(MAX_ROWS);partial=true;break;}
    }
    Ok((rows,partial))
}

fn scoop_structured(text:&str,baseline:Option<&[Package]>)->Result<(Vec<Package>,bool),String>{
    let value:serde_json::Value=serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_|"Scoop did not return structured JSON.")?;
    let entries=value.as_array().ok_or("Scoop result is not an array.")?;
    let mut rows=Vec::new();let mut partial=false;
    for entry in entries{
        let Some(id)=entry.get("Name").and_then(|v|v.as_str())else{partial=true;continue;};
        let row=if let Some(installed)=baseline{
            let info=entry.get("Info").and_then(|v|v.as_str()).unwrap_or("");
            if info.contains("Held package"){continue;}
            let Some(current)=entry.get("Installed Version").and_then(|v|v.as_str())else{partial=true;continue;};
            let Some(target)=entry.get("Latest Version").and_then(|v|v.as_str()).filter(|v|!v.is_empty())else{continue;};
            let mut candidates=installed.iter().filter(|row|row.id==id&&row.version.as_deref()==Some(current));
            match (candidates.next(),candidates.next()){
                (Some(row),None)=>package(id,Some(target),row.source.as_deref(),row.scope.as_deref()),
                _=>{partial=true;None}
            }
        }else{
            let bucket=entry.get("Source").and_then(|v|v.as_str()).filter(|v|!v.is_empty()&&v.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b)));
            package(id,entry.get("Version").and_then(|v|v.as_str()),bucket,None)
        };
        if let Some(row)=row{rows.push(row);}else{partial=true;}
        if rows.len()>MAX_ROWS{partial=true;rows.truncate(MAX_ROWS);break;}
    }
    Ok((rows,partial))
}

pub fn query(manager: &str, request: ManagerQuery) -> Result<QueryResult,String> {query_with_cancel(manager,request,None)}
pub(super) fn query_with_cancel(manager:&str,request:ManagerQuery,cancel:Option<&AtomicBool>)->Result<QueryResult,String>{
    let descriptor=adapters::contracts().get(manager).filter(|item|item.platform==std::env::consts::OS).ok_or("Unknown manager or unsupported operating system.")?;
    let dirs=directories(std::env::var_os("PATH"),&descriptor.platform);
    let primary=descriptor.executables.iter().find_map(|name|find_executable(name,&dirs).ok()).ok_or("Package manager is not installed or not on PATH.")?;
    let deadline=Instant::now()+TIMEOUT;
    query_with_runner(manager,&primary,request,|name,args,empty_exit_one|{
        let exe=find_executable(name,&dirs)?;
        run(&exe,args,deadline,empty_exit_one,cancel)
    })
}
fn query_with_runner(manager:&str,primary:&Path,request:ManagerQuery,mut runner:impl FnMut(&str,&[String],bool)->Result<String,String>)->Result<QueryResult,String>{
    let name=primary.file_name().and_then(|v|v.to_str()).ok_or("Invalid manager executable name.")?;
    let major=if manager=="chocolatey" && matches!(&request,ManagerQuery::Installed) {
        let output=runner(name,&["--version".into()],false)?;
        output.trim().split('.').next().and_then(|v|v.parse::<u32>().ok())
    }else{None};
    let plans=adapters::plans(manager,primary,&request,major)?;
    let flatpak_arch=if manager=="flatpak"&&matches!(&request,ManagerQuery::Search{..}){Some(runner(name,&["--default-arch".into()],false)?.trim().to_owned())}else{None};
    let mut packages=Vec::new(); let mut version=None; let mut truncated=false;let mut scoop_baseline=Vec::new();let mut aur_baseline=Vec::new();
    for plan in plans {
        let empty_ok=matches!(manager,"pacman"|"aur")&&matches!(&request,ManagerQuery::Installed|ManagerQuery::Updates);
        let output=runner(plan.executable,&plan.args,empty_ok)?;
        if matches!(plan.output,Output::Version) {
            version=output.lines().map(str::trim).find(|line|!line.is_empty()).map(|line|line.chars().take(256).collect());
            if version.is_none() {return Err("Package manager returned no version.".into());}
        } else {
            let mut rows=match plan.output {
                Output::Winget|Output::WingetUpdates=>{let (rows,partial)=parse_winget(&output,&plan)?;truncated|=partial;rows},
                Output::Scoop=>{let (rows,partial)=parse_scoop(&output)?;truncated|=partial;rows},
                Output::ScoopBaseline=>{let (rows,partial)=parse_scoop(&output)?;scoop_baseline=rows;truncated|=partial;continue;},
                Output::ScoopUpdates|Output::ScoopSearch=>{let (rows,partial)=scoop_structured(&output,if matches!(plan.output,Output::ScoopUpdates){Some(&scoop_baseline)}else{None})?;truncated|=partial;rows},
                Output::AptResolve|Output::BrewResolve=>{
                    let ManagerQuery::Resolve{id,source}=&request else{return Err("Invalid resolution request.".into());};
                    if matches!(plan.output,Output::AptResolve){parse_apt_resolve(&output,id)?}else{parse_brew_resolve(&output,id,source)?}
                },
                Output::BrewInventory|Output::BrewUpdates=>{let (rows,partial)=parse_brew(&output,matches!(plan.output,Output::BrewUpdates))?;truncated|=partial;rows},
                Output::AurBaseline=>{
                    aur_baseline=parse(&output,&plan);
                    if output.lines().filter(|line|!line.trim().is_empty()).count()!=aur_baseline.len(){return Err("Foreign package inventory is incomplete.".into());}
                    if aur_baseline.is_empty(){return Ok(QueryResult{manager:manager.into(),version:None,packages:vec![],truncated:false});}
                    continue;
                },
                Output::AurUpdates=>{
                    // Only local foreign identities may receive helper-reported update hints.
                    let mut counts=std::collections::HashMap::new();
                    for row in &aur_baseline{*counts.entry(row.id.as_str()).or_insert(0usize)+=1;}
                    parse(&output,&plan).into_iter().filter(|row|counts.get(row.id.as_str())==Some(&1)).collect()
                },
                _=>parse(&output,&plan),
            };
            if matches!(plan.output,Output::AurUpdates|Output::BrewSearch|Output::MacportsSearch|Output::FlatpakSearch){truncated=true;}
            if matches!(plan.output,Output::Flatpak|Output::Tabs|Output::Pipe|Output::Words|Output::AptInstalled|Output::RpmInventory|Output::Macports|Output::ArrowUpdates|Output::Snap|Output::SnapUpdates|Output::SnapSearch|Output::AptUpdates|Output::AurUpdates|Output::FlatpakSearch|Output::BrewSearch|Output::MacportsSearch|Output::ChocolateyUpdates){
                let non_data=|line:&str|line.trim().is_empty()||match plan.output {
                    Output::Flatpak=>line.starts_with("Ref\t")||line.starts_with("Reference\t"),
                    Output::Snap|Output::SnapUpdates|Output::SnapSearch=>line.starts_with("Name ")||line.trim()=="All snaps up to date."||line.trim()=="No snaps are installed yet.",
                    Output::AptUpdates=>line.trim()=="Listing...",
                    Output::ChocolateyUpdates=>{let fields:Vec<_>=line.split('|').collect();matches!(fields.as_slice(),[id,current,new,pinned] if !id.is_empty()&&!current.is_empty()&&!new.is_empty()&&pinned.eq_ignore_ascii_case("true"))},
                    Output::AptInstalled=>line.split('\t').nth(2).is_some_and(|state|!state.starts_with("ii")&&state.len()>=2),
                    Output::Macports=>line.starts_with("The following ports")||line.trim()=="None of the specified ports are installed.",
                    Output::ArrowUpdates=>line.starts_with("The following installed ports")||line.trim()=="No installed ports are outdated.",
                    _=>false,
                };
                if output.lines().filter(|line|!non_data(line)).count()>rows.len(){truncated=true;}
            }
            if matches!(plan.output,Output::FlatpakSearch){if let Some(arch)=&flatpak_arch{for row in &mut rows{flatpak_search_arch(row,arch);}}}
            // Cache-only RPM queries cannot prove there are no updates when repositories have no cached metadata.
            if manager=="dnf"&&matches!(&request,ManagerQuery::Updates)&&rows.is_empty(){truncated=true;}
            packages.extend(rows);
            if packages.len()>MAX_ROWS {packages.truncate(MAX_ROWS);truncated=true;break;}
        }
    }
    Ok(QueryResult {manager:manager.into(),version,packages,truncated})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn winget_no_match_is_distinct_from_unparseable_output(){
        let plan=Plan{executable:"winget.exe",args:vec![],output:Output::Winget,source:Some("winget"),scope:Some("user")};
        assert_eq!(parse_winget("\0winget-no-applications",&plan).unwrap(),(vec![],false));
        assert!(parse_winget("localized output",&plan).is_err());
    }
    fn winget_table(russian:bool,id:&str,version:&str,source:&str)->String{
        let headings=if russian{["Имя","ИД","Версия","Источник"]}else{["Name","Id","Version","Source"]};
        format!("{:<24}{:<24}{:<16}{}\n{}\n{:<24}{:<24}{:<16}{}\n",headings[0],headings[1],headings[2],headings[3],"-".repeat(75),if russian{"Текстовый редактор"}else{"Text editor"},id,version,source)
    }
    #[test] fn winget_localized_inventory_and_unknown_versions(){
        let plan=Plan{executable:"winget.exe",args:vec![],output:Output::Winget,source:Some("winget"),scope:Some("user")};
        for russian in [false,true]{
            let (rows,partial)=parse_winget(&winget_table(russian,"Vendor.Editor","1.2","winget"),&plan).unwrap();
            assert!(!partial);assert_eq!(rows[0].id,"Vendor.Editor");assert_eq!(rows[0].version.as_deref(),Some("1.2"));
        }
        let (rows,partial)=parse_winget(&winget_table(true,"Vendor.Editor","Неизвестно","winget"),&plan).unwrap();
        assert!(partial);assert_eq!(rows.len(),1);assert!(rows[0].version.is_none());
        for (id,source) in [("Vendor.Edi…","winget"),("Vendor.Editor","msstore")]{
            let (rows,partial)=parse_winget(&winget_table(true,id,"1.2",source),&plan).unwrap();
            assert!(partial);assert!(rows.is_empty());
        }
        let input=format!("{:<24}{:<24}{:<16}{:<16}{}\n{}\n{:<24}{:<24}{:<16}{:<16}{}\nДоступны обновления: 1.", "Имя","ИД","Версия","Доступно","Источник","-".repeat(90),"Редактор","Vendor.Editor","1.2","2.0","winget");
        let (rows,partial)=parse_winget(&input,&Plan{output:Output::WingetUpdates,..plan}).unwrap();
        assert!(!partial);assert_eq!(rows[0].version.as_deref(),Some("2.0"));
    }
    #[test] fn runner_preserves_scopes_and_propagates_second_query_error(){
        let mut calls=0;
        let result=query_with_runner("winget",Path::new("winget.exe"),ManagerQuery::Installed,|name,args,_|{
            assert_eq!(name,"winget.exe");calls+=1;
            let scope=args.windows(2).find(|v|v[0]=="--scope").unwrap()[1].as_str();
            assert_eq!(scope,if calls==1{"user"}else{"machine"});
            Ok(winget_table(calls==1,"Vendor.Editor","1.2","winget"))
        }).unwrap();
        assert_eq!(calls,2);assert!(!result.truncated);
        assert_eq!(result.packages.iter().map(|p|p.scope.as_deref().unwrap()).collect::<Vec<_>>(),["user","machine"]);
        let mut calls=0;
        let err=query_with_runner("winget",Path::new("winget.exe"),ManagerQuery::Installed,|_,_,_|{
            calls+=1;if calls==1{Ok(winget_table(false,"Vendor.Editor","1.2","winget"))}else{Err("Package query cancelled.".into())}
        }).unwrap_err();
        assert_eq!(calls,2);assert_eq!(err,"Package query cancelled.");
    }
    #[test] fn aur_foreign_inventory_and_helper_updates_never_infer_provenance(){
        let result=query_with_runner("aur",Path::new("yay"),ManagerQuery::Installed,|name,args,_|{
            assert_eq!(name,"pacman");assert_eq!(args,["-Qm"]);Ok("example-git 1.0\nlocally-built 2.0".into())
        }).unwrap();
        assert!(!result.truncated);assert_eq!(result.packages.len(),2);assert!(result.packages.iter().all(|row|row.source.as_deref()==Some("foreign")));
        let result=query_with_runner("aur",Path::new("paru"),ManagerQuery::Updates,|name,args,_|{
            if name=="pacman"{assert_eq!(args,["-Qm"]);Ok("example-git 1.0\nlocally-built 2.0".into())}
            else{assert_eq!(name,"paru");assert_eq!(args,["-Qua","--color","never"]);Ok("example-git 1.0 -> 1.1\nnot-installed 1.0 -> 2.0".into())}
        }).unwrap();
        assert!(result.truncated);assert_eq!(result.packages.len(),1);assert_eq!(result.packages[0].id,"example-git");assert_eq!(result.packages[0].source.as_deref(),Some("foreign"));
        let mut calls=0;
        let result=query_with_runner("aur",Path::new("yay"),ManagerQuery::Updates,|name,_,_|{calls+=1;assert_eq!(name,"pacman");Ok("".into())}).unwrap();
        assert_eq!(calls,1);assert!(result.packages.is_empty()&&!result.truncated);
    }
    #[test] fn runner_chocolatey_incomplete_updates_do_not_imply_absence(){
        for (output,partial) in [("git|1|2|false\nheld|1|2|true",false),("git|1|2|false\nbroken row",true)]{
            let result=query_with_runner("chocolatey",Path::new("choco.exe"),ManagerQuery::Updates,|_,_,_|Ok(output.into())).unwrap();
            assert_eq!(result.truncated,partial);assert_eq!(result.packages.len(),1);assert_eq!(result.packages[0].id,"git");
        }
    }
    #[test] fn scoop_export_distinguishes_global_and_local(){
        let (rows,partial)=parse_scoop(r#"{"apps":[{"Name":"git","Version":"2","Source":"main","Info":""},{"Name":"git","Version":"3","Source":"main","Info":"Global install"},{"Name":"unsafe","Source":"https://example.com/manifest.json"}]}"#).unwrap();assert!(partial);
        assert_eq!(rows.len(),2);
        assert_eq!(rows[0].scope.as_deref(),Some("user"));
        assert_eq!(rows[1].scope.as_deref(),Some("machine"));
    }
    #[test] fn scoop_updates_require_unique_scope_and_skip_held(){
        let (baseline,partial)=parse_scoop(r#"{"apps":[{"Name":"git","Version":"2","Source":"main"},{"Name":"git","Version":"2","Source":"main","Info":"Global install"},{"Name":"curl","Version":"1","Source":"main"}]}"#).unwrap();assert!(!partial);
        let (rows,partial)=scoop_structured(r#"[{"Name":"git","Installed Version":"2","Latest Version":"3"},{"Name":"curl","Installed Version":"1","Latest Version":"2"}]"#,Some(&baseline)).unwrap();
        assert!(partial);assert_eq!(rows.len(),1);assert_eq!(rows[0].id,"curl");
    }
    #[test] fn brew_complete_inventory_and_rpm_zero_epoch(){
        let (rows,partial)=parse_brew(r#"{"formulae":[],"casks":[]}"#,false).unwrap();assert!(rows.is_empty()&&!partial);
        let (_,partial)=parse_brew(r#"{"formulae":[{"name":"curl","installed":[]}],"casks":[]}"#,false).unwrap();assert!(partial);
        let plan=Plan{executable:"dnf",args:vec![],output:Output::RpmInventory,source:Some("rpm"),scope:Some("system")};
        let rows=parse("curl.x86_64\t8.1-1\ncurl.i686\t2:8.1-1",&plan);assert_eq!(rows[0].version.as_deref(),Some("0:8.1-1"));assert_eq!(rows[1].version.as_deref(),Some("2:8.1-1"));
    }
    #[test] fn flatpak_search_preserves_candidate_reference(){
        let plan=Plan{executable:"flatpak",args:vec![],output:Output::FlatpakSearch,source:None,scope:Some("user")};
        let mut rows=parse("org.example.App\t1.2\tstable\tflathub",&plan);flatpak_search_arch(&mut rows[0],"x86_64");assert_eq!(rows[0].variant.as_deref(),Some("x86_64/stable"));
        let mut rows=parse("org.example.App\t1.2\tstable\tbad:remote",&plan);flatpak_search_arch(&mut rows[0],"x86_64");assert!(rows[0].variant.is_none());
    }
    #[test] fn snap_inventory_preserves_tracking_channel(){
        let plan=Plan{executable:"snap",args:vec![],output:Output::Snap,source:Some("snap"),scope:Some("system")};
        let rows=parse("Name Version Rev Tracking Publisher Notes\nfirefox 120.0 123 latest/stable mozilla -",&plan);
        assert_eq!(rows.len(),1);assert_eq!(rows[0].channel.as_deref(),Some("latest/stable"));
        assert!(parse("All snaps up to date.",&Plan{output:Output::SnapUpdates,..plan}).is_empty());
    }
    #[test] fn resolves_apt_and_brew_without_guessing_identity(){
        let result=query_with_runner("apt",Path::new("apt-get"),ManagerQuery::Resolve{id:"curl".into(),source:"apt".into()},|name,args,_|{
            assert_eq!(name,"apt-cache");assert_eq!(args,["--no-all-versions","show","curl"]);
            Ok("Package: curl\nArchitecture: amd64\nVersion: 8.1\n\nPackage: curl\nArchitecture: arm64\nVersion: 8.1\n".into())
        }).unwrap();
        assert_eq!(result.packages.iter().map(|p|p.id.as_str()).collect::<Vec<_>>(),["curl:amd64","curl:arm64"]);
        assert!(parse_apt_resolve("Package: other\nArchitecture: amd64\nVersion: 1","curl").is_err());
        assert!(parse_apt_resolve("Package: curl\nVersion: 1","curl").is_err());
        let result=query_with_runner("homebrew",Path::new("brew"),ManagerQuery::Resolve{id:"git".into(),source:"formula".into()},|name,args,_|{
            assert_eq!(name,"brew");assert_eq!(args,["info","--json=v2","--formula","git"]);
            Ok(r#"{"formulae":[{"name":"git","tap":"homebrew/core","versions":{"stable":"2.50"}}],"casks":[]}"#.into())
        }).unwrap();
        assert_eq!(result.packages[0].id,"homebrew/core/git");
        let cask=parse_brew_resolve(r#"{"formulae":[],"casks":[{"token":"firefox","tap":"homebrew/cask","version":"130"}]}"#,"firefox","cask").unwrap();
        assert_eq!(cask[0].id,"homebrew/cask/firefox");assert_eq!(cask[0].source.as_deref(),Some("cask"));
        assert!(parse_brew_resolve(r#"{"formulae":[{"name":"git","tap":"other/tools"}]}"#,"homebrew/core/git","formula").is_err());
        assert!(parse_brew_resolve(r#"{"formulae":[{"name":"other","tap":"homebrew/core"}]}"#,"git","formula").is_err());
        for id in ["--help","../git","https://example.com/a","git;ls"]{assert!(!valid_resolve_id("homebrew",id));assert!(!valid_resolve_id("apt",id));}
        assert!(adapters::plans("winget",Path::new("winget.exe"),&ManagerQuery::Resolve{id:"git".into(),source:"winget".into()},None).is_err());
    }
    #[test] fn rejects_search_flags_and_shell_syntax() {
        for input in ["--help","-x","foo;bar","$(id)","x\n"," x","x|y","x\\y"] { assert!(!valid_search(input),"{input}"); }
        assert!(valid_search("visual-studio code"));
    }
    #[test] fn parses_installed_scope_and_rejects_malformed_rows() {
        let plan=Plan{executable:"flatpak",args:vec![],output:Output::Flatpak,source:None,scope:Some("user")};
        let rows=parse("app/org.example.App/x86_64/stable\t1.2\tflathub\napp/org.example.App/x86_64/beta\t2\tflathub\nbad id\t1\tflathub",&plan);
        assert_eq!(rows.len(),2);assert_eq!(rows[0].scope.as_deref(),Some("user"));assert_eq!(rows[0].variant.as_deref(),Some("x86_64/stable"));assert_eq!(rows[1].variant.as_deref(),Some("x86_64/beta"));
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
