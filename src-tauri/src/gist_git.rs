//! Atomic Gist updates through an explicitly leased Git branch; never check out remote files.
use std::{fs::{self, File, OpenOptions}, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{Arc, atomic::{AtomicBool,AtomicU64,Ordering}}, time::{Duration,Instant}};

const MAX_OUTPUT:u64=1024*1024;
const MAX_REPOSITORY:u64=64*1024*1024;
const LIMIT:Duration=Duration::from_secs(90);
static NEXT:AtomicU64=AtomicU64::new(0);
static WRITING:AtomicBool=AtomicBool::new(false);
/// Shared by the async request and the native worker. Aborting the request
/// cannot release the lease while a Git child can still change the remote.
pub(crate) struct WriteLease;
impl WriteLease{
    pub(crate) fn acquire()->Result<Self,String>{
        WRITING.compare_exchange(false,true,Ordering::AcqRel,Ordering::Acquire).map(|_|Self).map_err(|_|"A Gist write is still settling; refresh before retrying.".into())
    }
    pub(crate) fn busy()->bool{WRITING.load(Ordering::Acquire)}
}
impl Drop for WriteLease{fn drop(&mut self){WRITING.store(false,Ordering::Release);}}


pub struct Cancel(Arc<AtomicBool>);
impl Cancel {
    pub fn new()->Self{Self(Arc::new(AtomicBool::new(false)))}
    pub fn flag(&self)->Arc<AtomicBool>{self.0.clone()}
}
impl Drop for Cancel{fn drop(&mut self){self.0.store(true,Ordering::Release);}}

struct Workspace(PathBuf);
impl Workspace{
    fn new()->Result<Self,String>{
        for _ in 0..32{
            let path=std::env::temp_dir().join(format!("updainium-gist-{}-{}",std::process::id(),NEXT.fetch_add(1,Ordering::Relaxed)));
            let builder=fs::DirBuilder::new();
            #[cfg(unix)] let builder={use std::os::unix::fs::DirBuilderExt;let mut builder=builder;builder.mode(0o700);builder};
            match builder.create(&path){
                Ok(())=>return Ok(Self(path)),
                Err(error) if error.kind()==std::io::ErrorKind::AlreadyExists=>continue,
                Err(_)=>return Err("Could not create an isolated Gist workspace.".into()),
            }
        }
        Err("Could not allocate an isolated Gist workspace.".into())
    }
    fn file(&self,name:&str)->Result<File,String>{
        let mut options=OpenOptions::new();options.write(true).read(true).create_new(true);
        #[cfg(unix)] {use std::os::unix::fs::OpenOptionsExt;options.mode(0o600);}
        options.open(self.0.join(name)).map_err(|_|"Could not create a Gist workspace file.".into())
    }
}
impl Drop for Workspace{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}

fn executable()->Result<PathBuf,String>{
    let name=if cfg!(windows){"git.exe"}else{"git"};
    let path=std::env::var_os("PATH").ok_or("Git is not installed or not on PATH.")?;
    std::env::split_paths(&path).filter(|dir|dir.is_absolute()).map(|dir|dir.join(name)).find(|path|{
        let Ok(meta)=path.metadata() else{return false;};
        if !meta.is_file(){return false;}
        #[cfg(unix)] {use std::os::unix::fs::PermissionsExt;if meta.permissions().mode()&0o111==0{return false;}}
        true
    }).ok_or_else(||"Install Git separately to enable atomic updates of an existing Gist.".into())
}

pub fn available()->bool{executable().is_ok()}

fn valid_oid(value:&str)->bool{value.len()==40 && value.bytes().all(|b|b.is_ascii_hexdigit())}
fn valid_ref(value:&str)->bool{
    let Some(name)=value.strip_prefix("refs/heads/") else{return false;};
    !name.is_empty() && name.len()<=128 && !name.contains("..") && !name.contains("@{") &&
        name.split('/').all(|part|!part.is_empty()&&!part.starts_with('.')&&!part.ends_with('.')&&!part.ends_with(".lock")&&
            part.bytes().all(|b|b.is_ascii_alphanumeric()||b"_-.".contains(&b)))
}

fn remote_head(text:&str,expected:&str)->Result<String,String>{
    let mut branch=None;let mut oid=None;
    for line in text.lines(){
        let Some((value,name))=line.split_once('\t') else{continue;};
        if name!="HEAD"{continue;}
        if let Some(value)=value.strip_prefix("ref: "){
            if branch.is_some()||!valid_ref(value){return Err("Gist returned an invalid default branch.".into());}
            branch=Some(value);
        }else{
            if oid.is_some()||!valid_oid(value){return Err("Gist returned an invalid current revision.".into());}
            oid=Some(value);
        }
    }
    if oid!=Some(expected){return Err("Gist changed after review. Refresh before updating.".into());}
    branch.map(str::to_owned).ok_or_else(||"Gist default branch could not be determined.".into())
}

// HTTP Basic credentials are passed only in the isolated Git child's environment.
fn basic_auth(token:&str)->String{
    const ALPHABET:&[u8;64]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let input=format!("x-access-token:{token}");
    let mut output=String::from("Authorization: Basic ");
    for chunk in input.as_bytes().chunks(3){
        let n=((chunk[0] as u32)<<16)|((chunk.get(1).copied().unwrap_or(0) as u32)<<8)|chunk.get(2).copied().unwrap_or(0) as u32;
        for i in 0..4{
            output.push(if i>chunk.len(){'='}else{ALPHABET[((n>>(18-6*i))&63) as usize] as char});
        }
    }
    output
}

fn size_within(path:&Path,remaining:&mut u64,entries:&mut usize)->bool{
    let mut pending=vec![(path.to_path_buf(),0u8)];
    while let Some((directory,depth))=pending.pop(){
        if depth>32{return false;}
        let items=match fs::read_dir(directory){Ok(items)=>items,Err(e) if depth>0&&e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>return false};
        for item in items{
            let Ok(item)=item else{return false;};
            if *entries==0{return false;}*entries-=1;
            let meta=match item.path().symlink_metadata(){Ok(meta)=>meta,Err(e) if e.kind()==std::io::ErrorKind::NotFound=>continue,Err(_)=>return false};
            if meta.file_type().is_symlink(){return false;}
            #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if meta.file_attributes()&0x400!=0{return false;}}
            if meta.is_dir(){pending.push((item.path(),depth+1));}
            else if meta.is_file(){if meta.len()>*remaining{return false;}*remaining-=meta.len();}
            else{return false;}
        }
    }
    true
}

struct Git<'a>{
    executable:PathBuf,workspace:&'a Workspace,authorization:String,deadline:Instant,cancel:Arc<AtomicBool>,
}
impl Git<'_>{
    fn run(&mut self,args:&[&str],input:Option<File>)->Result<String,String>{
        if self.cancel.load(Ordering::Acquire)||Instant::now()>=self.deadline{return Err("Gist update cancelled or timed out; refresh the remote state.".into());}
        use crate::package_managers::process::{Capture,run_contained};
        let (stdout,out)=Capture::new()?;let (stderr,err)=Capture::new()?;
        let mut command=Command::new(&self.executable);
        command.current_dir(&self.workspace.0).args(args).stdin(input.map(Stdio::from).unwrap_or_else(Stdio::null)).stdout(Stdio::from(out)).stderr(Stdio::from(err));
        for (key,_) in std::env::vars_os(){if key.to_string_lossy().to_ascii_uppercase().starts_with("GIT_"){command.env_remove(key);}}
        let null=if cfg!(windows){"NUL"}else{"/dev/null"};
        command.env("GIT_CONFIG_NOSYSTEM","1").env("GIT_CONFIG_GLOBAL",null).env("GIT_TERMINAL_PROMPT","0")
            .env("GIT_CONFIG_COUNT","5")
            .env("GIT_CONFIG_KEY_0","http.https://gist.github.com/.extraHeader").env("GIT_CONFIG_VALUE_0",&self.authorization)
            .env("GIT_CONFIG_KEY_1","http.followRedirects").env("GIT_CONFIG_VALUE_1","false")
            .env("GIT_CONFIG_KEY_2","credential.helper").env("GIT_CONFIG_VALUE_2","")
            .env("GIT_CONFIG_KEY_3","core.hooksPath").env("GIT_CONFIG_VALUE_3",null)
            .env("GIT_CONFIG_KEY_4","http.sslVerify").env("GIT_CONFIG_VALUE_4","true")
            .env("GIT_AUTHOR_NAME","Updainium").env("GIT_AUTHOR_EMAIL","updainium@users.noreply.github.com")
            .env("GIT_COMMITTER_NAME","Updainium").env("GIT_COMMITTER_EMAIL","updainium@users.noreply.github.com");
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let status=run_contained(command,self.deadline,Some(self.cancel.as_ref()),Duration::from_millis(100),||{
            let mut remaining=MAX_REPOSITORY;let mut entries=20000usize;
            if !size_within(&self.workspace.0,&mut remaining,&mut entries)||stdout.len()?.saturating_add(stderr.len()?)>MAX_OUTPUT{
                return Err("Gist Git operation exceeded its resource limits.".into());
            }
            Ok(())
        }).map_err(|_|"Gist Git operation cancelled, timed out or exceeded its limits; refresh remote state before retrying.")?;
        if !status.success(){return Err("Gist Git command failed or the reviewed revision changed; refresh remote state before retrying.".into());}
        stdout.read().map_err(|_|"Could not read Git output.".into())
    }
}

pub fn update(id:&str,expected:&str,token:&str,content:&str,cancel:Arc<AtomicBool>,authorize_push:impl FnOnce()->Result<(),String>)->Result<String,String>{
    if id.is_empty()||id.len()>64||!id.bytes().all(|b|b.is_ascii_hexdigit())||!valid_oid(expected)||token.is_empty()||token.chars().any(char::is_control){
        return Err("Invalid Gist identity, revision or credential.".into());
    }
    crate::backup::validate_backup_size(content)?;
    let workspace=Workspace::new()?;
    let mut git=Git{executable:executable()?,workspace:&workspace,authorization:basic_auth(token),deadline:Instant::now()+LIMIT,cancel};
    let remote=format!("https://gist.github.com/{id}.git");
    let branch=remote_head(&git.run(&["ls-remote","--symref",&remote,"HEAD"],None)?,expected)?;
    git.run(&["init","--bare","--template=","repo"],None)?;
    git.run(&["--git-dir=repo","fetch","--no-tags","--depth=1",&remote,&branch],None)?;
    let fetched=git.run(&["--git-dir=repo","rev-parse","FETCH_HEAD"],None)?;
    if fetched.trim()!=expected{return Err("Gist changed after review. Refresh before updating.".into());}
    git.run(&["--git-dir=repo","read-tree",expected],None)?;
    let mut input=workspace.file("backup.json")?;
    use std::io::{Write,Seek};
    input.write_all(content.as_bytes()).and_then(|_|input.rewind()).map_err(|_|"Could not prepare Gist backup.")?;
    let blob=git.run(&["--git-dir=repo","hash-object","-w","--stdin"],Some(input))?;
    let blob=blob.trim();if !valid_oid(blob){return Err("Git returned an invalid object ID.".into());}
    git.run(&["--git-dir=repo","update-index","--add","--cacheinfo",&format!("100644,{blob},updainium-settings.json")],None)?;
    let tree=git.run(&["--git-dir=repo","write-tree"],None)?;
    let tree=tree.trim();if !valid_oid(tree){return Err("Git returned an invalid tree ID.".into());}
    let previous_tree=git.run(&["--git-dir=repo","rev-parse",&format!("{expected}^{{tree}}")],None)?;
    if previous_tree.trim()==tree{return Ok(expected.into());}
    let commit=git.run(&["--git-dir=repo","commit-tree",tree,"-p",expected,"-m","Update Updainium backup"],None)?;
    let commit=commit.trim();if !valid_oid(commit){return Err("Git returned an invalid commit ID.".into());}
    authorize_push()?;
    let lease=format!("--force-with-lease={branch}:{expected}");
    git.run(&["--git-dir=repo","push","--porcelain",&lease,&remote,&format!("{commit}:{branch}")],None)?;
    Ok(commit.into())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn cancelled_request_cannot_release_an_active_worker_lease(){
        let request=Arc::new(WriteLease::acquire().unwrap());
        let worker=request.clone();drop(request);
        assert!(WriteLease::busy());assert!(WriteLease::acquire().is_err());
        drop(worker);assert!(!WriteLease::busy());
        assert!(WriteLease::acquire().is_ok());
    }
    #[test]fn validates_branch_and_revision(){
        let oid="a".repeat(40);
        let response=format!("ref: refs/heads/master\tHEAD\n{oid}\tHEAD\n");
        assert_eq!(remote_head(&response,&oid).unwrap(),"refs/heads/master");
        assert!(remote_head(&response,&"b".repeat(40)).is_err());
        for branch in ["refs/heads/../master","refs/tags/main","refs/heads/a.lock","refs/heads/-a/..","refs/heads/a b"]{assert!(!valid_ref(branch));}
    }
    #[test]fn auth_header_has_correct_padding(){
        assert_eq!(basic_auth("abc"),"Authorization: Basic eC1hY2Nlc3MtdG9rZW46YWJj");
        assert_eq!(basic_auth("a"),"Authorization: Basic eC1hY2Nlc3MtdG9rZW46YQ==");
    }
}
