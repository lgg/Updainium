//! Revision-conditional Gist updates. REST PATCH has no atomic expected-revision
//! parameter. Build a single-file commit on the reviewed revision and push with
//! an exact lease; never overwrite a concurrent edit or retry a mutation.
use crate::package_managers::runner::{find,TempDir,bounded_read};
use std::{env,fs,path::{Path,PathBuf},process::{Command,Stdio},time::{Duration,Instant},thread};

const FILE:&str="updainium-settings.json";
const MAX_OUTPUT:u64=8*1024*1024;
fn oid(s:&str)->bool{s.len()==40&&s.bytes().all(|b|b.is_ascii_hexdigit())}
fn basic(value:&[u8])->String{
    const ABC:&[u8]=b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out=String::new();
    for c in value.chunks(3){
        let n=(u32::from(c[0])<<16)|(u32::from(*c.get(1).unwrap_or(&0))<<8)|u32::from(*c.get(2).unwrap_or(&0));
        for (i,shift) in [18,12,6,0].into_iter().enumerate(){
            out.push(if i>c.len(){'='}else{ABC[((n>>shift)&63)as usize] as char});
        }
    }
    out
}
fn remote_head(output:&str)->Result<(String,String),String>{
    let mut reference=None;let mut revision=None;
    for line in output.lines(){
        let Some((value,name))=line.split_once('\t')else{continue;};
        if name!="HEAD"{continue;}
        if let Some(value)=value.strip_prefix("ref: "){
            if reference.replace(value.to_owned()).is_some(){return Err("Ambiguous Gist branch.".into());}
        }else if oid(value){
            if revision.replace(value.to_owned()).is_some(){return Err("Ambiguous Gist revision.".into());}
        }
    }
    let reference=reference.ok_or("Gist default branch is unavailable.")?;
    let branch=reference.strip_prefix("refs/heads/").ok_or("Unsupported Gist reference.")?;
    if branch.is_empty()||branch.len()>200||branch.contains("..")||branch.split('/').any(|p|p.is_empty()||p.starts_with('.')||p.ends_with('.')||p.ends_with(".lock")||!p.bytes().all(|b|b.is_ascii_alphanumeric()||b"._-".contains(&b))){return Err("Unsupported Gist branch name.".into());}
    Ok((reference,revision.ok_or("Gist revision is unavailable.")?))
}
struct Git<'a>{exe:PathBuf,dir:&'a Path,header:String,current:&'a dyn Fn()->bool}
impl Git<'_>{
    fn run(&self,args:&[&str],mutation:bool)->Result<String,String>{
        if !(self.current)(){return Err("GitHub request cancelled.".into());}
        let stdout=self.dir.join("git.stdout");let stderr=self.dir.join("git.stderr");
        let mut command=Command::new(&self.exe);
        for (key,_) in env::vars_os(){if key.to_string_lossy().to_ascii_uppercase().starts_with("GIT_"){command.env_remove(key);}}
        command.current_dir(self.dir).args(args).stdin(Stdio::null())
            .stdout(fs::File::create(&stdout).map_err(|_|"Cannot capture Git output.")?)
            .stderr(fs::File::create(&stderr).map_err(|_|"Cannot capture Git output.")?)
            .env("GIT_CONFIG_NOSYSTEM","1").env("GIT_CONFIG_GLOBAL",self.dir.join("empty-config"))
            .env("GIT_TERMINAL_PROMPT","0").env("GCM_INTERACTIVE","Never")
            .env("GIT_CONFIG_COUNT","6")
            .env("GIT_CONFIG_KEY_0","http.https://gist.github.com/.extraHeader").env("GIT_CONFIG_VALUE_0",&self.header)
            .env("GIT_CONFIG_KEY_1","credential.helper").env("GIT_CONFIG_VALUE_1","")
            .env("GIT_CONFIG_KEY_2","http.followRedirects").env("GIT_CONFIG_VALUE_2","false")
            .env("GIT_CONFIG_KEY_3","core.hooksPath").env("GIT_CONFIG_VALUE_3",self.dir.join("no-hooks"))
            .env("GIT_CONFIG_KEY_4","http.sslVerify").env("GIT_CONFIG_VALUE_4","true")
            .env("GIT_CONFIG_KEY_5","protocol.file.allow").env("GIT_CONFIG_VALUE_5","never")
            .env("GIT_AUTHOR_NAME","Updainium").env("GIT_AUTHOR_EMAIL","updainium@localhost")
            .env("GIT_COMMITTER_NAME","Updainium").env("GIT_COMMITTER_EMAIL","updainium@localhost")
            .env("LC_ALL","C");
        #[cfg(windows)] {use std::os::windows::process::CommandExt;command.creation_flags(0x08000000);}
        let mut child=command.spawn().map_err(|_|"Cannot start Git.")?;
        let started=Instant::now();
        loop{
            match child.try_wait(){
                Ok(Some(status))=>{if !status.success(){return Err(if mutation{"Gist update rejected or outcome uncertain. Refresh and review the remote revision before retrying."}else{"Cannot read or prepare the reviewed Gist revision."}.into());}return bounded_read(&stdout);},
                Ok(None)=>{},
                Err(_)=>{let _=child.kill();let _=child.wait();return Err("Cannot observe Git process; review the remote revision.".into());}
            }
            let oversized=[&stdout,&stderr].iter().any(|p|fs::metadata(p).is_ok_and(|m|m.len()>MAX_OUTPUT));
            if oversized||started.elapsed()>Duration::from_secs(90)||(!mutation&&!(self.current)()){
                let _=child.kill();let _=child.wait();
                return Err(if mutation{"Gist update outcome uncertain. Refresh the remote revision before retrying."}else{"Git query cancelled or exceeded its limits."}.into());
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}
pub fn update(id:&str,expected:&str,login:&str,token:&str,content:&str,current:impl Fn()->bool)->Result<String,String>{
    if !oid(expected)||id.is_empty()||id.len()>64||!id.bytes().all(|b|b.is_ascii_hexdigit())||
        login.is_empty()||!login.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-')||token.is_empty()||token.bytes().any(|b|!b.is_ascii_graphic()){
        return Err("Invalid Gist revision or credentials.".into());
    }
    let exe=find(if cfg!(windows){&["git.exe"]}else{&["git"]}).ok_or("Git is required for conflict-safe updates to existing Gists. Install Git or export a local backup.")?;
    let tmp=TempDir::new()?;
    fs::write(tmp.path().join("empty-config"),"").map_err(|_|"Cannot initialize private Git configuration.")?;
    fs::create_dir(tmp.path().join("no-hooks")).map_err(|_|"Cannot initialize Git workspace.")?;
    let git=Git{exe,dir:tmp.path(),header:format!("Authorization: Basic {}",basic(format!("{login}:{token}").as_bytes())),current:&current};
    let url=format!("https://gist.github.com/{id}.git");
    let (reference,remote)=remote_head(&git.run(&["ls-remote","--symref",&url,"HEAD"],false)?)?;
    if remote!=expected{return Err("This backup changed on GitHub. Review the latest revision.".into());}
    git.run(&["init","--bare","--object-format=sha1"],false)?;
    git.run(&["fetch","--depth=1","--no-tags",&url,&reference],false)?;
    let actual=git.run(&["rev-parse","FETCH_HEAD"],false)?;
    if actual.trim()!=expected{return Err("This backup changed on GitHub. Review the latest revision.".into());}
    let entry=git.run(&["ls-tree",expected,"--",FILE],false)?;
    if !entry.starts_with("100644 blob ")||!entry.trim_end().ends_with(&format!("\t{FILE}"))||entry.lines().count()!=1{return Err("The Gist backup is not a regular file.".into());}
    git.run(&["read-tree",expected],false)?;
    let payload=tmp.path().join("backup-payload");
    fs::write(&payload,content).map_err(|_|"Cannot prepare backup contents.")?;
    let payload=payload.to_str().ok_or("Unsupported Git workspace path.")?;
    let blob=git.run(&["hash-object","-w","--no-filters",payload],false)?;
    let blob=blob.trim();if !oid(blob){return Err("Invalid Git object identifier.".into());}
    let index_entry=format!("100644,{blob},{FILE}");
    git.run(&["update-index","--add","--cacheinfo",&index_entry],false)?;
    let tree=git.run(&["write-tree"],false)?;let tree=tree.trim();
    if !oid(tree){return Err("Invalid Git tree identifier.".into());}
    let old_tree=git.run(&["rev-parse",&format!("{expected}^{{tree}}")],false)?;
    if tree==old_tree.trim(){return Ok(expected.to_owned());}
    let commit=git.run(&["commit-tree",tree,"-p",expected,"-m","Update Updainium settings backup"],false)?;
    let commit=commit.trim();if !oid(commit){return Err("Invalid Git commit identifier.".into());}
    // An explicit lease is an atomic equality check, not an unconditional force.
    // The only new commit is a direct child of the reviewed remote revision.
    let lease=format!("--force-with-lease={reference}:{expected}");
    let target=format!("{commit}:{reference}");
    git.run(&["push","--porcelain",&lease,&url,&target],true)?;
    Ok(commit.to_owned())
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn basic_encoding(){assert_eq!(basic(b"user:token"),"dXNlcjp0b2tlbg==");assert_eq!(basic(b"a"),"YQ==");assert_eq!(basic(b"ab"),"YWI=");}
    #[test]fn head_requires_one_safe_branch_and_revision(){
        let hash="a".repeat(40);
        assert_eq!(remote_head(&format!("ref: refs/heads/main\tHEAD\n{hash}\tHEAD\n")).unwrap(),("refs/heads/main".into(),hash.clone()));
        assert!(remote_head(&format!("ref: refs/heads/a/../b\tHEAD\n{hash}\tHEAD")).is_err());
        assert!(remote_head(&hash).is_err());
    }
}
