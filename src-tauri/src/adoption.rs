//! Verified portable adoption and bounded discovery in explicitly selected roots.
use serde::{Serialize,Deserialize};
use std::sync::{Mutex,OnceLock,Arc,atomic::{AtomicBool,Ordering}};
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct AdoptionPreview{directory:String,version:String,owned_count:usize,extra_count:usize,owned_sample:Vec<String>,extra_sample:Vec<String>,executables:Vec<String>,revision:String}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct PortableCandidate{directory:String,executable:String}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct Discovery{candidates:Vec<PortableCandidate>,visited:usize,complete:bool,cancelled:bool,reason:Option<String>}
fn finish_discovery(result:&mut Discovery,cancel:&AtomicBool){
    result.cancelled=cancel.load(Ordering::Acquire);
    if result.cancelled{result.complete=false;result.reason=Some("Discovery cancelled.".into());}
    else if !result.complete&&result.reason.is_none(){result.reason=Some("Discovery was incomplete or reached its time, entry or candidate budget.".into());}
}
fn valid_executable_name(name:&str)->bool{
    name.len()<=255&&name.to_ascii_lowercase().ends_with(".exe")&&name.len()>4&&
        !name.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c))&&!name.ends_with(['.',' '])&&name.trim()==name
}
fn valid_unix_candidate(name:&str,macos:bool)->bool{
    !name.is_empty()&&name.len()<=255&&!name.starts_with('.')&&name.trim()==name&&
    !name.chars().any(|c|c.is_control()||"/\\:*?[]".contains(c))&&(!macos||name.ends_with(".app")&&name.len()>4)
}
fn excluded_discovery_name(name:&str)->bool{
    let n=name.to_ascii_lowercase();
    n.starts_with(".updainium-")||matches!(n.as_str(),"cache"|"caches"|"temp"|"tmp"|"node_modules"|".git"|"$recycle.bin"|"system volume information"|"windows"|"programdata"|"appdata"|"library"|".cache"|".config"|".local"|".ssh"|".gnupg"|".npm"|".cargo"|".rustup")
}
static ACTIVE:OnceLock<Mutex<Option<(String,Arc<AtomicBool>)>>>=OnceLock::new();
fn active()->&'static Mutex<Option<(String,Arc<AtomicBool>)>>{ACTIVE.get_or_init(||Mutex::new(None))}
struct Lease{flag:Arc<AtomicBool>}
impl Lease{
    fn acquire(id:String)->Result<Self,String>{
        if id.is_empty()||id.len()>100||!id.bytes().all(|b|b.is_ascii_alphanumeric()||b==b'-'){return Err("Invalid adoption request identifier.".into());}
        let mut a=active().lock().map_err(|_|"Adoption registry unavailable.")?;
        if a.is_some(){return Err("Another adoption operation is active.".into());}
        let flag=Arc::new(AtomicBool::new(false));*a=Some((id,flag.clone()));Ok(Self{flag})
    }
}
impl Drop for Lease{fn drop(&mut self){if let Ok(mut a)=active().lock(){*a=None;}}}
#[tauri::command]
pub fn cancel_portable_adoption(request_id:String)->Result<bool,String>{
    let a=active().lock().map_err(|_|"Adoption registry unavailable.")?;
    if let Some((id,flag))=&*a{if id==&request_id{flag.store(true,Ordering::Release);return Ok(true);}}Ok(false)
}
#[cfg(windows)]
mod windows{
    use super::*;
    use std::{fs,io::{Read,Write},path::{Path,PathBuf,Component,Prefix},time::{Instant,Duration,SystemTime,UNIX_EPOCH},collections::{BTreeMap,BTreeSet},os::windows::fs::MetadataExt};
    use sha2::{Sha256,Digest};
    use serde_json::Value;
    use tauri::Manager;
    const MARKER:&str=".updainium-portable.json";
    const MAX_ENTRIES:usize=100_000;
    const MAX_HASH:u64=8*1024*1024*1024;
    struct Budget<'a>{cancel:&'a AtomicBool,deadline:Instant,count:usize,bytes:u64}
    impl Budget<'_>{
        fn check(&self)->Result<(),String>{if self.cancel.load(Ordering::Acquire){Err("Adoption cancelled.".into())}else if Instant::now()>=self.deadline{Err("Adoption time budget exceeded.".into())}else{Ok(())}}
        fn entry(&mut self)->Result<(),String>{self.check()?;self.count+=1;if self.count>MAX_ENTRIES{return Err("Adoption entry budget exceeded.".into());}Ok(())}
    }
    #[derive(Serialize,Deserialize)]
    struct Owned{path:String,sha256:String}
    #[derive(Serialize)]
    #[serde(rename_all="camelCase")]
    struct Manifest{schema:u32,source_id:String,source_url:String,directory_key:String,version:String,executable:String,files:Vec<Owned>,package_format:String}
    struct FileEntry{relative:String,path:PathBuf,size:u64,modified:u64}
    fn path_string(path:&Path)->Result<String,String>{path.to_str().map(str::to_owned).ok_or("Non-Unicode path.".into())}
    fn safe_name(name:&str)->bool{
        !name.is_empty()&&!name.starts_with(".updainium-")&&!name.eq_ignore_ascii_case(MARKER)&&!name.ends_with(['.',' '])&&!name.chars().any(|c|c.is_control()||"<>:\"/\\|?*".contains(c))
    }
    fn relative_key(path:&str)->String{path.replace('/',"\\").to_uppercase()}
    fn walk(root:&Path,budget:&mut Budget<'_>)->Result<BTreeMap<String,FileEntry>,String>{
        let mut entries=BTreeMap::new();let mut directories=vec![(root.to_path_buf(),String::new(),0usize)];let mut names=BTreeSet::new();
        while let Some((dir,prefix,depth))=directories.pop(){
            budget.check()?;if depth>32{return Err("Directory depth exceeds adoption limit.".into());}
            crate::portable::checked_folder(&path_string(&dir)?)?;
            for item in fs::read_dir(&dir).map_err(|e|e.to_string())?{
                budget.entry()?;let item=item.map_err(|e|e.to_string())?;let name=item.file_name().into_string().map_err(|_|"Non-Unicode filename.")?;
                if !safe_name(&name){return Err("Reserved or unsafe path in selected directory.".into());}
                let path=item.path();let relative=if prefix.is_empty(){name}else{format!("{prefix}\\{name}")};
                let key=relative_key(&relative);if !names.insert(key.clone()){return Err("Ambiguous directory spelling.".into());}
                let m=fs::symlink_metadata(&path).map_err(|e|e.to_string())?;
                if m.file_attributes()&0x400!=0||m.file_type().is_symlink(){return Err("Linked files or mount points are not eligible for adoption.".into());}
                if m.is_dir(){directories.push((path,relative,depth+1));}
                else if m.is_file(){entries.insert(key,FileEntry{relative,path,size:m.len(),modified:m.last_write_time()});}
                else{return Err("Special file in selected directory.".into());}
            }
        }Ok(entries)
    }
    fn hash(file:&FileEntry,budget:&mut Budget<'_>)->Result<String,String>{
        budget.check()?;if budget.bytes.saturating_add(file.size)>MAX_HASH{return Err("Adoption hash budget exceeded.".into());}
        let mut reader=crate::open_regular_file(&file.path)?;let mut digest=Sha256::new();let mut count=0u64;let mut buffer=[0;65536];
        loop{budget.check()?;let n=reader.read(&mut buffer).map_err(|e|e.to_string())?;if n==0{break;}count+=n as u64;budget.bytes+=n as u64;if count>file.size||budget.bytes>MAX_HASH{return Err("File changed during adoption inspection.".into());}digest.update(&buffer[..n]);}
        let meta=reader.metadata().map_err(|e|e.to_string())?;
        if count!=file.size||meta.last_write_time()!=file.modified{return Err("File changed during adoption inspection.".into());}Ok(format!("{:x}",digest.finalize()))
    }
    fn root(raw:&str)->Result<PathBuf,String>{
        crate::portable::ensure_not_current_directory(raw)?;
        let path=crate::portable::checked_folder(raw)?;
        crate::storage::fixed_drive(&path)?;
        if path.file_name().is_none()||!matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_))){return Err("Choose an app-specific local directory.".into());}
        let canonical=fs::canonicalize(&path).map_err(|e|e.to_string())?;
        let dos=canonical.to_str().and_then(|s|s.strip_prefix(r"\\?\")).ok_or("Local DOS path unavailable.")?;
        let root=PathBuf::from(dos);let normalized=relative_key(dos);
        for var in ["SystemRoot","ProgramFiles","ProgramFiles(x86)","ProgramData","USERPROFILE","LOCALAPPDATA","APPDATA"]{
            if let Some(raw)=std::env::var_os(var){let p=relative_key(&raw.to_string_lossy());if normalized==p||p.starts_with(&(normalized.clone()+"\\"))||matches!(var,"SystemRoot"|"ProgramFiles"|"ProgramFiles(x86)"|"ProgramData")&&normalized.starts_with(&(p+"\\")){return Err("Choose a dedicated portable application directory, not a system or shared root.".into());}}
        }
        for ancestor in root.ancestors(){
            match fs::symlink_metadata(ancestor.join(MARKER)){
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                _=>return Err("An existing or unreadable managed marker protects this path.".into()),
            }
        }
        for component in root.components(){if let Component::Normal(name)=component{if !safe_name(&name.to_string_lossy()){return Err("Reserved adoption directory.".into());}}}
        Ok(root)
    }
    pub(super) fn discover(app:&tauri::AppHandle,request_id:&str,raw:&str,name:&str,depth:usize,limit:usize,cancel:&AtomicBool)->Result<Discovery,String>{
        use tauri::Emitter;
        if !valid_executable_name(name)||!(1..=4).contains(&depth)||!(100..=10_000).contains(&limit){return Err("Invalid discovery filename, depth or entry budget.".into());}
        let selected=root(raw)?;
        if selected.components().any(|c|matches!(c,Component::Normal(v) if excluded_discovery_name(&v.to_string_lossy()))){return Err("System and cache roots are excluded from portable discovery.".into());}
        for var in ["LOCALAPPDATA","APPDATA","TEMP","TMP"]{
            if let Some(raw)=std::env::var_os(var){let p=relative_key(&raw.to_string_lossy());let selected=relative_key(&path_string(&selected)?);if selected==p||selected.starts_with(&(p+"\\")){return Err("Application data and temporary roots are excluded.".into());}}
        }
        let deadline=Instant::now()+Duration::from_secs(20);
        let mut result=Discovery{candidates:vec![],visited:0,complete:true,cancelled:false,reason:None};
        let mut pending=vec![(selected,0usize)];
        'scan:while let Some((dir,level))=pending.pop(){
            if cancel.load(Ordering::Acquire)||Instant::now()>=deadline{result.complete=false;result.reason=Some("Discovery cancelled or timed out.".into());break;}
            if crate::portable::checked_folder(&path_string(&dir)?).is_err(){result.complete=false;continue;}
            match fs::symlink_metadata(dir.join(MARKER)){
                Ok(_)=>continue,
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                Err(_)=>{result.complete=false;continue;}
            }
            let iter=match fs::read_dir(&dir){Ok(v)=>v,Err(_)=>{result.complete=false;continue;}};
            for item in iter{
                if cancel.load(Ordering::Acquire)||Instant::now()>=deadline||result.visited>=limit{
                    result.complete=false;result.reason=Some("Discovery cancellation, time or entry budget reached.".into());break 'scan;
                }
                result.visited+=1;
                if result.visited%128==0{let _=app.emit("portable-discovery-progress",serde_json::json!({"requestId":request_id,"visited":result.visited,"limit":limit,"candidates":result.candidates.len()}));}
                let Ok(item)=item else{result.complete=false;continue;};let Ok(filename)=item.file_name().into_string()else{result.complete=false;continue;};
                if excluded_discovery_name(&filename)||!safe_name(&filename){continue;}
                let path=item.path();let Ok(m)=fs::symlink_metadata(&path)else{result.complete=false;continue;};
                if m.file_attributes()&0x400!=0||m.file_type().is_symlink(){continue;}
                if m.is_dir()&&level+1<depth{pending.push((path,level+1));}
                else if m.is_file()&&filename.eq_ignore_ascii_case(name){
                    result.candidates.push(PortableCandidate{directory:path_string(&dir)?,executable:path_string(&path)?});
                    if result.candidates.len()>=100{result.complete=false;result.reason=Some("Candidate limit reached; narrow the selected directory.".into());break 'scan;}
                }
            }
        }
        finish_discovery(&mut result,cancel);
        result.candidates.sort_by(|a,b|a.directory.to_lowercase().cmp(&b.directory.to_lowercase()));
        Ok(result)
    }
    struct Stage(PathBuf);
    impl Drop for Stage{fn drop(&mut self){let _=fs::remove_dir_all(&self.0);}}
    fn stage(cache:&Path)->Result<Stage,String>{
        let nonce=SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos();
        let path=cache.join(format!(".updainium-adoption-{}-{nonce}",std::process::id()));
        fs::create_dir(&path).map_err(|e|e.to_string())?;Ok(Stage(path))
    }
    fn catalog(app:&tauri::AppHandle,id:&str,url:&str,root:&Path)->Result<Value,String>{
        if !crate::external::valid_id(id){return Err("Invalid tracked application ID.".into());}
        crate::external::repository_url(url)?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
        let value:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
        if value["version"]!=1{return Err("Invalid catalog version.".into());}
        let rows=value["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?;
        let mut found=None;
        let target=relative_key(&path_string(root)?);
        for row in rows{
            if row["id"].as_str()==Some(id){
                if found.is_some()||row["url"].as_str()!=Some(url)||row["trackingOnly"].as_bool()!=Some(true)||!row["packageIdentity"].is_null()||!row["portableDirectory"].is_null()||!row["appIdentifier"].is_null(){return Err("Adoption requires an unregistered tracking-only source.".into());}
                crate::tracked_authority::require(row)?;
                found=Some(row.clone());
            }
            if let Some(path)=row["portableDirectory"].as_str(){
                let other=relative_key(path.trim_end_matches(['\\','/']));
                if other==target||other.starts_with(&(target.clone()+"\\"))||target.starts_with(&(other+"\\")){return Err("Selected directory overlaps another managed installation.".into());}
            }
        }
        found.ok_or("Tracked source unavailable.".into())
    }
    pub(super) fn inspect(app:&tauri::AppHandle,id:&str,url:&str,raw:&str,expected:Option<(&str,&str)>,cancel:&AtomicBool)->Result<AdoptionPreview,String>{
        let mut budget=Budget{cancel,deadline:Instant::now()+Duration::from_secs(120),count:0,bytes:0};
        let root=root(raw)?;let root_text=path_string(&root)?;
        let lock=crate::portable::directory_lock(&root_text)?;let _guard=lock.try_lock().map_err(|_|"Portable operation is active.")?;
        let state=app.state::<crate::DownloadsState>();let _transfer=state.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
        let row=catalog(app,id,url,&root)?;
        let field=|key:&str|row.get(key).and_then(Value::as_str).filter(|s|!s.is_empty()).ok_or("A downloaded, verified portable release is required.");
        let version=field("version")?;
        if version.len()>256||version.chars().any(char::is_control)||row["releaseCheckSucceeded"].as_bool()!=Some(true)||row["hashVerified"].as_bool()!=Some(true){return Err("A downloaded release with confirmed published checksum is required.".into());}
        let identity=reviewed_release_identity(&row)?;
        let asset=field("assetName")?;
        let standalone=asset.to_ascii_lowercase().ends_with(".exe");
        if !standalone&&!asset.to_ascii_lowercase().ends_with(".zip"){return Err("Windows adoption requires a compatible ZIP or explicitly reviewed standalone EXE release.".into());}
        let checksum=crate::normalize_expected_sha256(Some(field("sha256")?.to_owned()))?.ok_or("Missing published checksum.")?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let archive=crate::cached_installer_path(&cache,Path::new(field("downloadPath")?))?;
        let expected_name=crate::verified_cache_name(field("assetUrl")?,asset,&checksum,Some(id))?;
        if archive.file_name().and_then(|s|s.to_str())!=Some(expected_name.as_str()){return Err("Downloaded archive does not match the saved release identity.".into());}
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        crate::require_cached_asset_binding(&cache,&expected_name,id,field("assetUrl")?,asset,Some(&checksum),&checksum)?;
        let (_,signature_policy)=crate::signature::require_release(&config,id,url,version,field("assetUrl")?,asset,Some(&checksum),&archive)?;
        let actual=walk(&root,&mut budget)?;
        let mut owned=Vec::new();let mut executables=Vec::new();
        if standalone{
            crate::installer_location::validate_standalone_exe(&archive,asset)?;
            if crate::file_digest(&archive)?!=checksum{return Err("Standalone EXE cache checksum mismatch.".into());}
            if crate::signature::inspect(&archive).status==crate::signature::Status::Invalid{return Err("Standalone executable signature is invalid.".into());}
            let size=fs::metadata(&archive).map_err(|e|e.to_string())?.len();
            for (_,target) in actual.iter().filter(|(_,f)|f.size==size&&!f.relative.contains('\\')&&valid_executable_name(&f.relative)){
                if hash(target,&mut budget)?.eq_ignore_ascii_case(&checksum){
                    crate::installer_location::validate_standalone_exe(&target.path,&target.relative)?;
                    executables.push(target.relative.clone());
                    owned.push(Owned{path:target.relative.clone(),sha256:checksum.clone()});
                }
            }
            if owned.len()!=1{return Err("Select a dedicated directory with exactly one top-level executable matching the verified release.".into());}
        }else{
            let stage=stage(&cache)?;
            crate::archive::extract_verified_control(&archive,&stage.0,&checksum,&||budget.check().map_err(|e|std::io::Error::new(std::io::ErrorKind::Interrupted,e))).map_err(|e|e.to_string())?;
            let top=fs::read_dir(&stage.0).map_err(|e|e.to_string())?.take(2).collect::<Result<Vec<_>,_>>().map_err(|e|e.to_string())?;
            let package_root=if top.len()==1&&top[0].file_type().map_err(|e|e.to_string())?.is_dir(){top[0].path()}else{stage.0.clone()};
            let files=walk(&package_root,&mut budget)?;
            if files.is_empty(){return Err("ZIP package is empty.".into());}
            for (key,file) in &files{
                let target=actual.get(key).ok_or_else(||format!("Missing package file: {}",file.relative))?;
                if target.size!=file.size{return Err(format!("Package file size differs: {}",file.relative));}
                let digest=hash(file,&mut budget)?;
                if hash(target,&mut budget)?!=digest{return Err(format!("Package file differs: {}. Leave the existing installation tracking-only.",file.relative));}
                if file.relative.to_ascii_lowercase().ends_with(".exe"){executables.push(target.relative.clone());}
                owned.push(Owned{path:target.relative.clone(),sha256:digest});
            }
        }
        if executables.is_empty()||executables.len()>100{return Err("Package executable list is missing or ambiguous.".into());}
        let owned_keys:BTreeSet<_>=owned.iter().map(|f|relative_key(&f.path)).collect();
        let owned_sample=owned.iter().take(100).map(|f|f.path.clone()).collect::<Vec<_>>();
        let owned_count=owned.len();
        let extra:Vec<_>=actual.iter().filter(|(key,_)|!owned_keys.contains(*key)).map(|(_,f)|(&f.relative,f.size,f.modified)).collect();
        let revision=format!("{:x}",Sha256::digest(serde_json::to_vec(&(id,url,&root_text,version,identity,field("assetUrl")?,asset,&checksum,&owned,&extra)).map_err(|e|e.to_string())?));
        if let Some((expected_revision,executable))=expected{
            if revision!=expected_revision||!executables.iter().any(|v|v==executable){return Err("Installation or release changed; review again.".into());}
            let _transaction=crate::SETTINGS_TRANSACTION.try_lock().map_err(|_|"Catalog write active; review adoption again.")?;
            if catalog(app,id,url,&root)?!=row{return Err("Catalog changed during adoption; review again.".into());}
            crate::signature::require_same_policy(&config,id,&signature_policy)?;
            budget.check()?;
            let key=format!("{:X}",Sha256::digest(root_text.to_uppercase().as_bytes()));
            let manifest=Manifest{schema:1,source_id:id.into(),source_url:url.into(),directory_key:key,version:version.into(),executable:executable.into(),files:owned,package_format:if standalone{"exe".into()}else{"zip".into()}};
            let bytes=serde_json::to_vec(&manifest).map_err(|e|e.to_string())?;
            if bytes.len()>8*1024*1024{return Err("Adoption manifest exceeds the supported size.".into());}
            let marker=root.join(MARKER);
            let temp=root.join(format!(".updainium-adoption-{}-{}.tmp",std::process::id(),SystemTime::now().duration_since(UNIX_EPOCH).map_err(|_|"Clock unavailable.")?.as_nanos()));
            let result=(||->Result<(),String>{
                let mut file=fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e|e.to_string())?;
                file.write_all(&bytes).and_then(|_|file.sync_all()).map_err(|e|e.to_string())?;drop(file);budget.check()?;
                fs::hard_link(&temp,&marker).map_err(|e|e.to_string())?;
                if crate::file_digest(&marker)?!=format!("{:x}",Sha256::digest(&bytes)){return Err("Adoption manifest requires reconciliation.".into());}
                Ok(())
            })();
            let _=fs::remove_file(&temp);result?;
        }
        Ok(AdoptionPreview{directory:root_text,version:version.into(),owned_count,extra_count:extra.len(),owned_sample,extra_sample:extra.into_iter().take(100).map(|(p,_,_)|p.clone()).collect(),executables,revision})
    }
}
#[cfg(any(target_os="linux",target_os="macos"))]
mod unix_discovery{
    use super::*;
    use std::{fs,io::Read,path::{Path,PathBuf},os::unix::fs::MetadataExt,time::{Duration,Instant}};
    use tauri::Emitter;
    fn marker(path:&Path)->Result<bool,String>{
        for name in [".updainium-appimage.json",".updainium-archive.json",".updainium-portable.json"]{
            match fs::symlink_metadata(path.join(name)){Ok(_)=>return Ok(true),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>{},Err(e)=>return Err(e.to_string())}
        }Ok(false)
    }
    fn safe(meta:&fs::Metadata,dev:u64,uid:u32)->bool{
        meta.dev()==dev&&meta.uid()==uid&&!meta.file_type().is_symlink()&&meta.mode()&0o7022==0
    }
    fn candidate(path:&Path,meta:&fs::Metadata,dev:u64,uid:u32)->Result<bool,String>{
        #[cfg(target_os="linux")]{
            if !meta.is_file()||meta.mode()&0o100==0||meta.nlink()!=1{return Ok(false);}
            let mut file=crate::open_regular_file(path)?;
            let opened=file.metadata().map_err(|e|e.to_string())?;
            if !safe(&opened,dev,uid)||opened.ino()!=meta.ino(){return Err("Candidate changed during discovery.".into());}
            let mut head=[0u8;4];let n=file.read(&mut head).map_err(|e|e.to_string())?;
            Ok(n>=2&&&head[..2]==b"#!"||n==4&&&head==b"\x7fELF")
        }
        #[cfg(target_os="macos")]{
            if !meta.is_dir(){return Ok(false);}
            let contents=path.join("Contents");let m=fs::symlink_metadata(&contents).map_err(|e|e.to_string())?;
            if !m.is_dir()||!safe(&m,dev,uid){return Ok(false);}
            let info=contents.join("Info.plist");
            let m=fs::symlink_metadata(&info).map_err(|e|e.to_string())?;
            Ok(m.is_file()&&safe(&m,dev,uid)&&m.nlink()==1&&m.len()<=128*1024)
        }
    }
    pub(super) fn discover(app:&tauri::AppHandle,id:&str,raw:&str,name:&str,depth:usize,limit:usize,cancel:&AtomicBool)->Result<Discovery,String>{
        if !valid_unix_candidate(name,cfg!(target_os="macos"))||!(1..=4).contains(&depth)||!(100..=10_000).contains(&limit){return Err("Invalid candidate name, depth or entry budget.".into());}
        let root=crate::portable::unix_review_root(raw)?;
        if root.components().any(|c|excluded_discovery_name(&c.as_os_str().to_string_lossy()))||marker(&root)?{return Err("System, cache and managed roots are excluded.".into());}
        let root_meta=fs::symlink_metadata(&root).map_err(|e|e.to_string())?;
        let (dev,uid)=(root_meta.dev(),unsafe{libc::geteuid()});
        let deadline=Instant::now()+Duration::from_secs(20);
        let mut result=Discovery{candidates:vec![],visited:0,complete:true,cancelled:false,reason:None};
        let mut pending=vec![(root,0usize)];
        'scan:while let Some((dir,level))=pending.pop(){
            if cancel.load(Ordering::Acquire)||Instant::now()>=deadline{result.complete=false;break;}
            let Ok(m)=fs::symlink_metadata(&dir)else{result.complete=false;continue;};
            if !m.is_dir()||!safe(&m,dev,uid){result.complete=false;continue;}
            match marker(&dir){Ok(true)=>continue,Ok(false)=>{},Err(_)=>{result.complete=false;continue;}}
            let iter=match fs::read_dir(&dir){Ok(v)=>v,Err(_)=>{result.complete=false;continue;}};
            for item in iter{
                if cancel.load(Ordering::Acquire)||Instant::now()>=deadline||result.visited>=limit{result.complete=false;break 'scan;}
                result.visited+=1;
                if result.visited%128==0{let _=app.emit("portable-discovery-progress",serde_json::json!({"requestId":id,"visited":result.visited,"limit":limit,"candidates":result.candidates.len()}));}
                let Ok(item)=item else{result.complete=false;continue;};
                let Ok(filename)=item.file_name().into_string()else{result.complete=false;continue;};
                if filename.starts_with('.')||excluded_discovery_name(&filename){continue;}
                let path=item.path();
                let Ok(m)=fs::symlink_metadata(&path)else{result.complete=false;continue;};
                if !safe(&m,dev,uid){continue;}
                if filename==name{
                    match candidate(&path,&m,dev,uid){
                        Ok(true)=>{
                            let (Some(directory),Some(executable))=(dir.to_str(),path.to_str())else{result.complete=false;continue;};
                            result.candidates.push(PortableCandidate{directory:directory.into(),executable:executable.into()});
                            if result.candidates.len()>=100{result.complete=false;break 'scan;}
                        },
                        Ok(false)=>{},Err(_)=>result.complete=false
                    }
                }
                if m.is_dir()&&level+1<depth&&!(cfg!(target_os="macos")&&filename.ends_with(".app")){pending.push((path,level+1));}
            }
        }
        finish_discovery(&mut result,cancel);
        result.candidates.sort_by(|a,b|a.executable.cmp(&b.executable));Ok(result)
    }
}
#[tauri::command]
pub async fn portable_discovery(app:tauri::AppHandle,request_id:String,root:String,executable_name:String,depth:usize,limit:usize)->Result<Discovery,String>{
    #[cfg(windows)]{
        let lease=Lease::acquire(request_id.clone())?;
        tauri::async_runtime::spawn_blocking(move||windows::discover(&app,&request_id,&root,&executable_name,depth,limit,&lease.flag)).await.map_err(|_|"Discovery worker failed.".to_owned())?
    }
    #[cfg(any(target_os="linux",target_os="macos"))]{
        let lease=Lease::acquire(request_id.clone())?;
        tauri::async_runtime::spawn_blocking(move||unix_discovery::discover(&app,&request_id,&root,&executable_name,depth,limit,&lease.flag)).await.map_err(|_|"Discovery worker failed.".to_owned())?
    }
    #[cfg(not(any(windows,target_os="linux",target_os="macos")))]{let _=(app,request_id,root,executable_name,depth,limit);Err("Targeted portable discovery is unavailable on this platform.".into())}
}
#[tauri::command]
pub async fn portable_adoption_preview(app:tauri::AppHandle,request_id:String,source_id:String,source_url:String,directory:String)->Result<AdoptionPreview,String>{
    #[cfg(windows)]{
        let lease=Lease::acquire(request_id)?;
        tauri::async_runtime::spawn_blocking(move||windows::inspect(&app,&source_id,&source_url,&directory,None,&lease.flag)).await.map_err(|_|"Adoption worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=(app,request_id,source_id,source_url,directory);Err("Managed ZIP adoption is currently Windows-only.".into())}
}
#[tauri::command]
pub async fn portable_adoption_commit(app:tauri::AppHandle,request_id:String,source_id:String,source_url:String,directory:String,revision:String,executable:String)->Result<AdoptionPreview,String>{
    #[cfg(windows)]{
        let lease=Lease::acquire(request_id)?;
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            windows::inspect(&app,&source_id,&source_url,&directory,Some((&revision,&executable)),&lease.flag)
        }).await.map_err(|_|"Adoption worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=(app,request_id,source_id,source_url,directory,revision,executable);Err("Managed ZIP adoption is currently Windows-only.".into())}
}

fn reviewed_release_identity(row:&serde_json::Value)->Result<&str,String>{
    let version=row["version"].as_str().filter(|v|!v.trim().is_empty()).ok_or("Missing release version.")?;
    let identity=match &row["releaseTag"]{
        serde_json::Value::Null=>version,
        serde_json::Value::String(tag) if !tag.is_empty()=>tag.as_str(),
        _=>return Err("Invalid exact release identity.".into()),
    };
    if identity.len()>256||identity.chars().any(char::is_control)||!crate::version_semantics::policy_allows(row,Some(identity),false)||
        row["verificationStatus"].as_str()==Some("failed")||row["hashVerified"].as_bool()==Some(false){
        return Err("Release is blocked by its identity, saved version policy or failed verification.".into());
    }
    Ok(identity)
}
#[derive(Serialize)]
#[serde(rename_all="camelCase")]
pub struct ImportPreview{
    original_path:String,directory:String,version:String,asset_extension:String,executable:Option<String>,
    owned_count:usize,extra_count:usize,owned_sample:Vec<String>,extra_sample:Vec<String>,revision:String
}
#[cfg(any(target_os="linux",target_os="macos"))]
pub(crate) struct ImportEvidence{
    pub(crate) owned_count:usize,pub(crate) extra_count:usize,pub(crate) owned_sample:Vec<String>,pub(crate) extra_sample:Vec<String>,pub(crate) fingerprint:String
}
#[cfg(any(target_os="linux",target_os="macos"))]
mod unix_import{
    use super::*;
    use std::{fs,path::{Path,PathBuf},time::{Instant,Duration}};
    use serde_json::Value;
    use sha2::{Sha256,Digest};
    use tauri::Manager;
    fn text(path:&Path)->Result<&str,String>{path.to_str().ok_or("Invalid Unicode import path.".into())}
    fn overlaps(a:&Path,b:&Path)->bool{
        #[cfg(target_os="macos")]
        let (a,b)=(a.to_string_lossy().to_lowercase(),b.to_string_lossy().to_lowercase());
        #[cfg(target_os="macos")]
        let (a,b)=(Path::new(&a),Path::new(&b));
        a==b||a.starts_with(b)||b.starts_with(a)
    }
    fn catalog(app:&tauri::AppHandle,id:&str,url:&str,original:&Path,dest:&Path)->Result<Value,String>{
        if !crate::external::valid_id(id){return Err("Invalid tracked application ID.".into());}
        crate::external::repository_url(url)?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let cache=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let canonical=|p:&Path|fs::canonicalize(p).unwrap_or_else(|_|p.to_path_buf());
        for path in [canonical(&config),canonical(&cache)]{
            if overlaps(&path,original)||overlaps(&path,dest){return Err("Import paths overlap Updainium configuration or cache.".into());}
        }
        let raw=crate::external_store::read_settings(&config)?.ok_or("Catalog unavailable.")?;
        let data:Value=serde_json::from_str(&raw).map_err(|_|"Invalid catalog.")?;
        if data["version"]!=1{return Err("Invalid catalog version.".into());}
        let mut found=None;
        for row in data["sources"].as_array().filter(|rows|rows.len()<=1000).ok_or("Invalid catalog.")?{
            if row["id"].as_str()==Some(id){
                if found.is_some()||row["url"].as_str()!=Some(url)||row["trackingOnly"].as_bool()!=Some(true)||!row["packageIdentity"].is_null()||!row["portableDirectory"].is_null()||!row["appIdentifier"].is_null(){return Err("Import requires an unregistered tracking-only source.".into());}
                crate::tracked_authority::require(row)?;
                found=Some(row.clone());
            }
            if let Some(path)=row["portableDirectory"].as_str(){
                let p=canonical(Path::new(path));
                if overlaps(&p,original)||overlaps(&p,dest){return Err("Import overlaps another managed installation.".into());}
            }
        }
        found.ok_or("Tracked source unavailable.".into())
    }
    pub(super) fn inspect(app:&tauri::AppHandle,id:&str,url:&str,original:&str,destination:&str,launch:Option<&str>,expected:Option<&str>,cancel:&AtomicBool)->Result<ImportPreview,String>{
        let deadline=Instant::now()+Duration::from_secs(180);
        let check=||if cancel.load(Ordering::Acquire){Err("Import cancelled.".to_owned())}else if Instant::now()>=deadline{Err("Import review timed out.".to_owned())}else{Ok(())};
        check()?;
        let dest=crate::portable::unix_review_root(destination)?;
        crate::portable::ensure_not_current_directory(text(&dest)?)?;
        let raw=Path::new(original);
        let is_file=fs::symlink_metadata(raw).map_err(|e|e.to_string())?.is_file();
        let original_root=if is_file{raw.parent().ok_or("Missing source parent.")?}else{raw};
        let root=crate::portable::unix_review_root(text(original_root)?)?;
        let original=if is_file{root.join(raw.file_name().ok_or("Missing source filename.")?)}else{root.clone()};
        if original!=raw||fs::canonicalize(&original).map_err(|e|e.to_string())?!=original{return Err("Use an exact canonical existing path.".into());}
        if overlaps(&root,&dest){return Err("Original and destination directories must not overlap.".into());}
        if fs::read_dir(&dest).map_err(|e|e.to_string())?.next().is_some(){return Err("Choose an empty dedicated destination directory.".into());}
        let transfers=app.state::<crate::DownloadsState>();
        let _transfer=transfers.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
        let row=catalog(app,id,url,&original,&dest)?;
        let field=|key:&str|row.get(key).and_then(Value::as_str).filter(|v|!v.is_empty()).ok_or("A downloaded release with published SHA-256 is required.");
        let version=field("version")?;
        if version.len()>256||version.chars().any(char::is_control)||row["releaseCheckSucceeded"].as_bool()!=Some(true)||row["hashVerified"].as_bool()!=Some(true){return Err("A successful release check and verified published checksum are required.".into());}
        let identity=reviewed_release_identity(&row)?;
        let asset=field("assetName")?;
        let lower=asset.to_ascii_lowercase();
        let format=if cfg!(target_os="linux")&&lower.ends_with(".appimage"){"appimage"}else if lower.ends_with(".zip"){"zip"}else if cfg!(target_os="linux")&&lower.ends_with(".tar.gz"){"tar.gz"}else if cfg!(target_os="macos")&&lower.ends_with(".dmg"){"dmg"}else{return Err("Unsupported managed import format.".into());};
        if (format=="appimage")!=is_file{return Err("Select an AppImage file or the exact extracted archive directory, as appropriate.".into());}
        let launch=if format=="appimage"{
            if launch.is_some_and(|v|!v.is_empty()){return Err("AppImage launch path is determined by the verified package.".into());}None
        }else{Some(launch.filter(|v|!v.is_empty()).ok_or("Enter the package-relative executable or bundle path.")?)};
        let checksum=crate::normalize_expected_sha256(Some(field("sha256")?.to_owned()))?.ok_or("Missing published checksum.")?;
        let cache=fs::canonicalize(app.path().app_cache_dir().map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
        let archive=crate::cached_installer_path(&cache,Path::new(field("downloadPath")?))?;
        let name=crate::verified_cache_name(field("assetUrl")?,asset,&checksum,Some(id))?;
        if archive.file_name().and_then(|v|v.to_str())!=Some(name.as_str()){return Err("Cached package does not match the reviewed release.".into());}
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        crate::require_cached_asset_binding(&cache,&name,id,field("assetUrl")?,asset,Some(&checksum),&checksum)?;
        let (_,signature_policy)=crate::signature::require_release(&config,id,url,version,field("assetUrl")?,asset,Some(&checksum),&archive)?;
        let evidence=match format{
            #[cfg(target_os="linux")]
            "appimage"=>crate::portable::appimage::review_import(&original,&archive,&checksum,deadline,&check)?,
            _=>crate::portable::unix_archive::review_import(&original,&archive,&cache,&checksum,version,format,launch.ok_or("Missing archive launch path.")?,deadline,&check)?,
        };
        check()?;
        let revision=format!("{:x}",Sha256::digest(serde_json::to_vec(&(id,url,text(&original)?,text(&dest)?,version,identity,field("assetUrl")?,asset,&checksum,launch,&evidence.fingerprint)).map_err(|e|e.to_string())?));
        if let Some(expected)=expected{
            if revision!=expected{return Err("Original installation or selected release changed; review again.".into());}
            let _transaction=crate::SETTINGS_TRANSACTION.try_lock().map_err(|_|"Catalog write active; review import again.")?;
            if catalog(app,id,url,&original,&dest)?!=row{return Err("Catalog changed during import; review again.".into());}
            check()?;
            crate::signature::require_same_policy(&config,id,&signature_policy)?;
            crate::portable::install_verified_import(&dest,id,url,&archive,version,&checksum,launch)?;
        }
        Ok(ImportPreview{original_path:text(&original)?.into(),directory:text(&dest)?.into(),version:version.into(),asset_extension:format!(".{format}"),executable:launch.map(str::to_owned),owned_count:evidence.owned_count,extra_count:evidence.extra_count,owned_sample:evidence.owned_sample,extra_sample:evidence.extra_sample,revision})
    }
}
#[tauri::command]
pub async fn portable_import_preview(app:tauri::AppHandle,request_id:String,source_id:String,source_url:String,original:String,destination:String,executable:Option<String>)->Result<ImportPreview,String>{
    #[cfg(any(target_os="linux",target_os="macos"))]{
        let lease=Lease::acquire(request_id)?;
        tauri::async_runtime::spawn_blocking(move||unix_import::inspect(&app,&source_id,&source_url,&original,&destination,executable.as_deref(),None,&lease.flag)).await.map_err(|_|"Import review worker failed.".to_owned())?
    }
    #[cfg(not(any(target_os="linux",target_os="macos")))]{let _=(app,request_id,source_id,source_url,original,destination,executable);Err("Verified Unix import is unavailable on this platform.".into())}
}
#[tauri::command]
pub async fn portable_import_commit(app:tauri::AppHandle,request_id:String,source_id:String,source_url:String,original:String,destination:String,executable:Option<String>,revision:String)->Result<ImportPreview,String>{
    #[cfg(any(target_os="linux",target_os="macos"))]{
        let lease=Lease::acquire(request_id)?;
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            unix_import::inspect(&app,&source_id,&source_url,&original,&destination,executable.as_deref(),Some(&revision),&lease.flag)
        }).await.map_err(|_|"Import worker failed; review the destination.".to_owned())?
    }
    #[cfg(not(any(target_os="linux",target_os="macos")))]{let _=(app,request_id,source_id,source_url,original,destination,executable,revision);Err("Verified Unix import is unavailable on this platform.".into())}
}
#[cfg(test)]mod discovery_tests{
    use super::*;
    #[test]fn adoption_respects_exact_release_policy(){
        let mut row=serde_json::json!({"version":"1","releaseTag":"v1"});
        assert_eq!(reviewed_release_identity(&row).unwrap(),"v1");
        row["pinnedVersion"]=serde_json::json!("v2");assert!(reviewed_release_identity(&row).is_err());
        row["pinnedVersion"]=serde_json::json!("v1");row["skippedVersions"]=serde_json::json!(["v1"]);assert!(reviewed_release_identity(&row).is_err());
        for patch in [
            serde_json::json!({"skippedVersion":"1.0"}),
            serde_json::json!({"skippedVersions":["v2","v2"]}),
            serde_json::json!({"pinnedVersion":1}),
            serde_json::json!({"releaseTag":false}),
            serde_json::json!({"verificationStatus":"failed"}),
            serde_json::json!({"hashVerified":false}),
        ]{
            let mut row=serde_json::json!({"version":"1","releaseTag":"v1"});
            row.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
            assert!(reviewed_release_identity(&row).is_err(),"{row}");
        }
        assert!(reviewed_release_identity(&serde_json::json!({"version":"1","releaseTag":"v1","skippedVersions":["1"]})).is_ok());
    }
    #[test]fn late_discovery_cancellation_never_reports_complete(){
        let mut result=Discovery{candidates:vec![],visited:1,complete:true,cancelled:false,reason:None};
        finish_discovery(&mut result,&AtomicBool::new(true));
        assert!(result.cancelled);assert!(!result.complete);assert!(result.reason.is_some());
        let mut partial=Discovery{candidates:vec![],visited:1,complete:false,cancelled:false,reason:None};
        finish_discovery(&mut partial,&AtomicBool::new(false));
        assert!(!partial.cancelled);assert!(!partial.complete);assert!(partial.reason.is_some());
    }
    #[test]fn targeted_discovery_uses_exact_filename_and_excludes_shared_roots(){
        assert!(valid_executable_name("Example App.EXE"));
        for bad in ["*.exe","a/b.exe","..\\app.exe",".exe"," a.exe","x.exe\n","x.exe "] {assert!(!valid_executable_name(bad));}
        for excluded in ["CACHE","AppData","temp",".updainium-stage","node_modules"]{assert!(excluded_discovery_name(excluded));}
        assert!(!excluded_discovery_name("Portable Apps"));
    }
    #[test]fn unix_discovery_names_are_exact_and_platform_specific(){
        assert!(valid_unix_candidate("Example.AppImage",false));
        assert!(valid_unix_candidate("Example App.app",true));
        assert!(!valid_unix_candidate("example",true));
        for name in ["","../App.app","a/b","*.app","[abc].app",".hidden","a\n"," x"]{assert!(!valid_unix_candidate(name,false));}
        for name in [".cache",".ssh",".config","Library"]{assert!(excluded_discovery_name(name));}
    }
}
