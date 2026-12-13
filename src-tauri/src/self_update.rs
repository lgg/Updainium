//! Windows portable updater. The GUI is the commit marker: replace it last and
//! recover the matching CLI and marker on the next launch. Never touch app-data.
use serde::{Deserialize, Serialize};
use std::path::Path;

pub fn supported_repository(marker: &str) -> bool {
    option_env!("UPDAINIUM_BUILD_REPOSITORY").is_some_and(|repo| marker.eq_ignore_ascii_case(&format!("https://github.com/{repo}")))
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::{fs, io::{Read,Write}, os::windows::{fs::{MetadataExt,OpenOptionsExt},process::CommandExt,ffi::OsStrExt,io::AsRawHandle}, process::Command, time::{Duration,Instant}};
    use windows_sys::Win32::{Foundation::{CloseHandle,FILETIME,WAIT_OBJECT_0,WAIT_TIMEOUT,HANDLE},Storage::FileSystem::{MoveFileExW,MOVEFILE_REPLACE_EXISTING,MOVEFILE_WRITE_THROUGH,GetFileInformationByHandle,BY_HANDLE_FILE_INFORMATION},System::Threading::{OpenProcess,WaitForSingleObject,GetProcessTimes,GetCurrentProcess,PROCESS_QUERY_LIMITED_INFORMATION},UI::WindowsAndMessaging::{MessageBoxW,MB_ICONERROR,MB_OK}};
    const TXN: &str = ".updainium-self-update";
    const FILES: [&str;3] = ["updainium-cli.exe","updainium.portable","updainium.exe"];
    #[derive(Serialize,Deserialize,PartialEq,Eq)]
    struct Plan { schema:u32, repository:String, parent_pid:u32, #[serde(default,skip_serializing_if="Option::is_none")]parent_created:Option<u64>, old:[String;3], new:[String;3] }

    fn err(e:impl std::fmt::Display)->String{e.to_string()}
    fn single_link(file:&fs::File)->Result<(),String>{
        let meta=file.metadata().map_err(err)?;
        let mut info:BY_HANDLE_FILE_INFORMATION=unsafe{std::mem::zeroed()};
        if !meta.is_file()||meta.file_attributes()&0x400!=0||unsafe{GetFileInformationByHandle(file.as_raw_handle(),&mut info)}==0||info.nNumberOfLinks!=1{
            return Err("Self-update requires an ordinary single-link package file.".into());
        }
        Ok(())
    }
    fn open_package(path:&Path)->Result<fs::File,String>{
        let file=crate::open_regular_file(path)?;
        single_link(&file)?;
        Ok(file)
    }
    fn regular(path:&Path)->Result<(),String>{open_package(path).map(drop)}
    fn bounded_json<T:serde::de::DeserializeOwned>(path:&Path,limit:u64)->Result<T,String>{
        let file=open_package(path)?;
        if file.metadata().map_err(err)?.len()>limit{return Err("Invalid self-update metadata length.".into());}
        let mut bytes=Vec::new();file.take(limit+1).read_to_end(&mut bytes).map_err(err)?;
        if bytes.len() as u64>limit{return Err("Invalid self-update metadata length.".into());}
        serde_json::from_slice(&bytes).map_err(err)
    }
    fn package_digest(path:&Path)->Result<String,String>{
        // Bound package hashing even for malformed local recovery directories.
        Ok(crate::download_control::reviewed_digest(path,None,Some(2*1024*1024*1024),||Ok(()))?.digest)
    }
    fn checked_dir(path:&Path)->Result<(),String>{
        for ancestor in path.ancestors(){
            let meta=fs::symlink_metadata(ancestor).map_err(err)?;
            if !meta.is_dir()||meta.file_attributes()&0x400!=0{return Err("Unsafe self-update directory or reparse point.".into());}
        }
        Ok(())
    }
    fn marker(path:&Path)->Result<String,String>{
        let value:serde_json::Value=bounded_json(path,4096)?;
        if value["schema"]!=1{return Err("Unsupported distribution marker.".into());}
        let repo=value["sourceUrl"].as_str().ok_or("Missing distribution identity.")?;
        if !supported_repository(repo){return Err("The distribution does not match this build.".into());}
        Ok(repo.to_owned())
    }
    fn require_release_identity(path:&Path,version:[u32;3],arch:&str)->Result<(),String>{
        let identity:serde_json::Value=bounded_json(&path.join("updainium.portable"),4096)?;
        let expected=format!("{}.{}.{}",version[0],version[1],version[2]);
        if identity["version"].as_str()!=Some(expected.as_str())||identity["architecture"].as_str()!=Some(arch){
            return Err("Release distribution version or architecture is missing or differs from the reviewed asset.".into());
        }
        let machine=match arch{"x64"=>0x8664,"arm64"=>0xaa64,_=>return Err("Unsupported portable architecture.".into())};
        for (name,role) in [("updainium.exe","gui"),("updainium-cli.exe","cli")]{
            let mut file=open_package(&path.join(name))?;
            crate::binary_review::require_identity(&mut file,machine,&expected,role)?;
        }
        Ok(())
    }
    fn hashes(path:&Path)->Result<[String;3],String>{
        let mut result=Vec::new();
        for name in FILES{result.push(package_digest(&path.join(name))?);}
        result.try_into().map_err(|_|"Invalid package manifest.".into())
    }
    fn exact_package(path:&Path,repo:&str)->Result<[String;3],String>{
        checked_dir(path)?;
        let mut names=fs::read_dir(path).map_err(err)?.take(FILES.len()+1).map(|e|e.map(|e|e.file_name().to_string_lossy().to_string())).collect::<Result<Vec<_>,_>>().map_err(err)?;
        names.sort();
        let mut expected=FILES.map(str::to_owned);expected.sort();
        if names.as_slice()!=expected.as_slice(){return Err("Self-update ZIP must contain exactly the three distribution files.".into());}
        if !marker(&path.join("updainium.portable"))?.eq_ignore_ascii_case(repo){return Err("Wrong release distribution.".into());}
        hashes(path)
    }
    fn lock(path:&Path)->Result<fs::File,String>{
        let lock=path.join("lock");
        if lock.exists(){regular(&lock)?;}
        let file=fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).share_mode(0).custom_flags(windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT).open(lock).map_err(err)?;
        let meta=file.metadata().map_err(err)?;
        if !meta.is_file()||meta.file_attributes()&0x400!=0||meta.len()!=0{return Err("Unsafe self-update lock.".into());}
        single_link(&file)?;
        Ok(file)
    }
    fn lock_wait(path:&Path)->Result<fs::File,String>{
        let start=Instant::now();
        loop{match lock(path){Ok(file)=>return Ok(file),Err(e) if start.elapsed()<Duration::from_secs(30)=>{let _=e;std::thread::sleep(Duration::from_millis(200));},Err(e)=>return Err(format!("Another self-update process holds the transaction: {e}"))}}
    }
    fn wide(path:&Path)->Vec<u16>{path.as_os_str().encode_wide().chain(Some(0)).collect()}
    fn replace_file(source:&Path,destination:&Path,txn:&Path,name:&str,expected_source:&str,expected_destination:&str)->Result<(),String>{
        checked_dir(txn)?;
        let source_review=crate::download_control::reviewed_digest(source,None,Some(2*1024*1024*1024),||Ok(()))?;
        let destination_review=crate::download_control::reviewed_digest(destination,None,Some(2*1024*1024*1024),||Ok(()))?;
        if source_review.digest!=expected_source||destination_review.digest!=expected_destination{return Err("Self-update source or destination changed after review.".into());}
        let replacement=txn.join(format!("replace-{name}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos()));
        let mut input=open_package(source)?;
        let mut output=fs::OpenOptions::new().write(true).create_new(true).open(&replacement).map_err(err)?;
        std::io::copy(&mut input,&mut output).map_err(err)?;output.sync_all().map_err(err)?;drop(output);drop(input);
        if package_digest(&replacement)?!=expected_source{return Err("Self-update replacement copy failed verification.".into());}
        source_review.recheck(source)?;
        destination_review.recheck(destination)?;
        let from=wide(&replacement);let to=wide(destination);
        let ok=unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),MOVEFILE_REPLACE_EXISTING|MOVEFILE_WRITE_THROUGH)};
        if ok==0{return Err(format!("Cannot replace {name}: {}",std::io::Error::last_os_error()));}
        Ok(())
    }
    fn load_plan(txn:&Path)->Result<Plan,String>{
        checked_dir(txn)?;
        let plan:Plan=bounded_json(&txn.join("plan.json"),8192)?;
        if !matches!(plan.schema,1|2|3|4)||plan.parent_pid==0||plan.schema>=2&&!plan.parent_created.is_some_and(|v|v>0)||!supported_repository(&plan.repository){return Err("Unknown self-update journal identity.".into());}
        if exact_package(&txn.join("old"),&plan.repository)?!=plan.old||exact_package(&txn.join("new"),&plan.repository)?!=plan.new{return Err("Self-update staged files do not match the journal.".into());}
        Ok(plan)
    }
    fn creation_time(handle:HANDLE)->Result<u64,String>{
        let mut created:FILETIME=unsafe{std::mem::zeroed()};
        let mut exited=created;let mut kernel=created;let mut user=created;
        if unsafe{GetProcessTimes(handle,&mut created,&mut exited,&mut kernel,&mut user)}==0{return Err("Cannot verify self-update parent process identity.".into());}
        let value=(u64::from(created.dwHighDateTime)<<32)|u64::from(created.dwLowDateTime);
        if value==0{return Err("Invalid self-update parent creation time.".into());}Ok(value)
    }
    fn process_exited(plan:&Plan,millis:u32)->Result<bool,String>{
        // Never request termination rights. Schema 1 journals lack creation
        // evidence and conservatively retain their original PID-only behavior.
        let access=0x00100000|if plan.parent_created.is_some(){PROCESS_QUERY_LIMITED_INFORMATION}else{0};
        let handle=unsafe{OpenProcess(access,0,plan.parent_pid)};
        if handle.is_null(){
            let error=std::io::Error::last_os_error();
            return if error.raw_os_error()==Some(87){Ok(true)}else{Err(format!("Cannot establish that the original GUI exited: {error}"))};
        }
        let result=(||{
            if let Some(expected)=plan.parent_created{
                if creation_time(handle)?!=expected{return Ok(true);}
            }
            match unsafe{WaitForSingleObject(handle,millis)}{
                WAIT_OBJECT_0=>Ok(true),WAIT_TIMEOUT=>Ok(false),
                _=>Err("Cannot wait for the original GUI to exit.".into()),
            }
        })();
        unsafe{CloseHandle(handle);}
        result
    }
    fn recover(root:&Path,txn:&Path,plan:&Plan)->Result<(),String>{
        let actual=hashes(root)?;
        let (expected,dir)=if actual[2]==plan.new[2]{(&plan.new,txn.join("new"))}else if actual[2]==plan.old[2]{(&plan.old,txn.join("old"))}else{return Err("The GUI no longer matches either verified self-update package. Restore the saved package manually.".into());};
        // Preflight every companion before modifying any of them.
        for index in 0..2{
            if actual[index]!=plan.old[index]&&actual[index]!=plan.new[index]{return Err(format!("Unexpected change to {}. Refusing to overwrite.",FILES[index]));}
        }
        // The running GUI corresponds to the selected package. Repair only its companion files.
        for index in 0..2{
            if actual[index]!=expected[index]{
                replace_file(&dir.join(FILES[index]),&root.join(FILES[index]),txn,FILES[index],&expected[index],&actual[index])?;
            }
        }
        if hashes(root)?!=*expected{return Err("Self-update recovery verification failed.".into());}
        Ok(())
    }
    fn retire(txn:&Path,kind:&str)->Result<std::path::PathBuf,String>{
        checked_dir(txn)?;
        let retired=txn.with_file_name(format!("{TXN}-{kind}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos()));
        if retired.exists(){return Err("Self-update recovery destination already exists.".into());}
        fs::rename(txn,&retired).map_err(err)?;
        Ok(retired)
    }
    #[derive(Serialize,Deserialize,PartialEq,Eq)]
    #[serde(deny_unknown_fields)]
    struct Ready{schema:u8,plan_revision:String,pid:u32,created:u64}
    fn plan_revision(plan:&Plan)->Result<String,String>{
        Ok(crate::external_store::content_revision(&serde_json::to_string(plan).map_err(err)?))
    }
    fn read_evidence(txn:&Path,plan:&Plan,name:&str)->Result<Option<Ready>,String>{
        let path=txn.join(name);
        match fs::symlink_metadata(&path){Err(e) if e.kind()==std::io::ErrorKind::NotFound=>return Ok(None),Ok(_)=>(),Err(e)=>return Err(err(e))}
        let ready:Ready=bounded_json(&path,4096)?;
        if ready.schema!=1||ready.pid==0||ready.created==0||ready.plan_revision!=plan_revision(plan)?{return Err("Self-update readiness evidence does not match the transaction.".into());}
        Ok(Some(ready))
    }
    fn readiness(txn:&Path,plan:&Plan)->Result<Option<Ready>,String>{
        read_evidence(txn,plan,"ready.json")
    }
    fn confirmation(txn:&Path,plan:&Plan)->Result<Option<Ready>,String>{
        if plan.schema<3{return readiness(txn,plan);}
        let Some(confirmed)=read_evidence(txn,plan,"confirmed.json")? else{return Ok(None);};
        if readiness(txn,plan)?.as_ref()!=Some(&confirmed){return Err("Self-update confirmation does not match the GUI readiness receipt.".into());}
        Ok(Some(confirmed))
    }
    fn publish_evidence(txn:&Path,name:&str,evidence:&Ready,replace:bool)->Result<(),String>{
        checked_dir(txn)?;
        let destination=txn.join(name);
        if replace{regular(&destination)?;}
        let stage=txn.join(format!("{name}-{}-{}.pending",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_err(err)?.as_nanos()));
        let mut file=fs::OpenOptions::new().write(true).create_new(true).open(&stage).map_err(err)?;
        file.write_all(&serde_json::to_vec(evidence).map_err(err)?).map_err(err)?;
        file.sync_all().map_err(err)?;drop(file);
        let from=wide(&stage);let to=wide(&destination);
        let flags=MOVEFILE_WRITE_THROUGH|if replace{MOVEFILE_REPLACE_EXISTING}else{0};
        if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),flags)}==0{return Err(format!("Cannot publish self-update readiness: {}",std::io::Error::last_os_error()));}
        Ok(())
    }
    fn copy_durable_package_file(source:&Path,destination:&Path)->Result<(),String>{
        let mut input=open_package(source)?;
        let mut output=fs::OpenOptions::new().write(true).create_new(true).open(destination).map_err(err)?;
        std::io::copy(&mut input,&mut output).map_err(err)?;
        output.sync_all().map_err(err)?;
        Ok(())
    }
    pub(super) fn acknowledge_ready(config:&Path)->Result<(),String>{
        let exe=std::env::current_exe().map_err(err)?;
        let root=exe.parent().ok_or("Missing application directory.")?;
        let txn=root.join(TXN);
        if !txn.exists(){return Ok(());}
        let _guard=lock_wait(&txn)?;
        let plan=load_plan(&txn)?;
        if hashes(root)?!=plan.new{return Ok(());}
        if !authorized(&txn,&plan)?{return Err("Replacement package lacks approved exit evidence.".into());}
        if fs::canonicalize(config).map_err(err)?!=fs::canonicalize(root.join("app-data")).map_err(err)?{return Err("Self-update settings location differs from the running package.".into());}
        let raw=crate::external_store::read_settings(config)?.ok_or("Self-update settings are missing.")?;
        let settings:serde_json::Value=serde_json::from_str(&raw).map_err(|_|"Self-update settings cannot be read.")?;
        if settings["version"]!=1||!settings["sources"].is_array(){return Err("Self-update settings schema is not readable.".into());}
        if confirmation(&txn,&plan)?.is_some(){return Ok(());}
        let ready=Ready{schema:1,plan_revision:plan_revision(&plan)?,pid:std::process::id(),created:creation_time(unsafe{GetCurrentProcess()})?};
        let previous=readiness(&txn,&plan)?;
        if previous.as_ref()==Some(&ready){return Ok(());}
        if let Some(old)=previous{
            // A second, independently initialized GUI can resolve an interrupted
            // helper only after the previous exact process is proven exited.
            let observed=Plan{schema:2,repository:plan.repository.clone(),parent_pid:old.pid,parent_created:Some(old.created),old:plan.old.clone(),new:plan.new.clone()};
            if !process_exited(&observed,0)?{return Err("Another replacement GUI still owns the readiness receipt.".into());}
            publish_evidence(&txn,"ready.json",&ready,true)?;
            if plan.schema>=3{publish_evidence(&txn,"confirmed.json",&ready,false)?;}
        }else{
            publish_evidence(&txn,"ready.json",&ready,false)?;
        }
        Ok(())
    }
    fn clean_completed(txn:&Path,plan:&Plan)->Result<(),String>{
        // The helper may still hold its own executable open. Do not disturb a
        // live transaction or delete an unknown file, even inside this workspace.
        let helper=txn.join("helper.exe");
        if helper.exists(){
            regular(&helper)?;
            if package_digest(&helper)?!=plan.old[2]{return Err("Unexpected helper identity; recovery data preserved.".into());}
            if fs::remove_file(&helper).is_err(){return Ok(());}
        }
        let retired=retire(txn,"completed")?;
        let mut known=vec!["old","new","lock","plan.json"];
        if readiness(&retired,plan)?.is_some(){known.push("ready.json");}
        if plan.schema>=3&&confirmation(&retired,plan)?.is_some(){known.push("confirmed.json");}
        if plan.schema>=4&&authorized(&retired,plan)?{known.push("authorized.json");}
        let entries=fs::read_dir(&retired).map_err(err)?.take(known.len()+1).collect::<Result<Vec<_>,_>>().map_err(err)?;
        if entries.len()!=known.len()||entries.iter().any(|entry|!known.contains(&entry.file_name().to_string_lossy().as_ref())){
            // Unknown entries and interrupted replacement copies stay in the
            // retired directory; there is no recursive cleanup.
            return Ok(());
        }
        if exact_package(&retired.join("old"),&plan.repository).ok().as_ref()!=Some(&plan.old)||
           exact_package(&retired.join("new"),&plan.repository).ok().as_ref()!=Some(&plan.new){return Ok(());}
        let loaded=load_plan(&retired)?;
        if &loaded!=plan{return Ok(());}
        regular(&retired.join("lock"))?;
        if fs::metadata(retired.join("lock")).map_err(err)?.len()!=0{return Ok(());}
        for (dir,expected) in [("old",&plan.old),("new",&plan.new)]{
            let folder=retired.join(dir);
            for (index,name) in FILES.iter().enumerate(){
                checked_dir(&folder)?;
                let file=folder.join(name);regular(&file)?;
                if package_digest(&file)?!=expected[index]{return Err("Recovery file changed; retained data preserved.".into());}
                fs::remove_file(file).map_err(err)?;
            }
            fs::remove_dir(folder).map_err(err)?;
        }
        for name in known.iter().copied().filter(|name|*name!="old"&&*name!="new"){let file=retired.join(name);regular(&file)?;fs::remove_file(file).map_err(err)?;}
        fs::remove_dir(retired).map_err(err)
    }
    fn catalog_lease(root:&Path)->Result<crate::external_store::CatalogLease,String>{
        let directory=root.join("app-data");
        if directory.exists(){checked_dir(&directory)?;}
        crate::external_store::CatalogLease::acquire(&directory)
    }
    pub fn recover_startup()->Result<(),String>{
        let exe=std::env::current_exe().map_err(err)?;
        let root=exe.parent().ok_or("Missing application directory.")?;
        recover_startup_at(root)
    }
    fn recover_startup_at(root:&Path)->Result<(),String>{
        let txn=root.join(TXN);
        if !txn.exists(){return Ok(());}
        checked_dir(&txn)?;
        let guard=lock_wait(&txn)?;
        if !txn.join("plan.json").exists() && !txn.join("helper.exe").exists(){
            // No journal or executable helper means no replacement could have started.
            marker(&root.join("updainium.portable"))?;
            let _catalog=catalog_lease(root)?;
            drop(guard);retire(&txn,"abandoned")?;return Ok(());
        }
        let plan=load_plan(&txn)?;
        if !process_exited(&plan,0)?{return Err("A portable self-update is pending. Close the original Updainium window and tray before reopening.".into());}
        let _catalog=catalog_lease(root)?;
        if plan.schema>=4&&!authorized(&txn,&plan)?{
            if hashes(root)?!=plan.old{
                return Err("An unapproved self-update transaction changed package files. Recovery evidence was preserved.".into());
            }
            // Only a genuinely absent receipt proves the helper was never
            // authorized. Preserve a conflicting or malformed receipt for review.
            match fs::symlink_metadata(txn.join("authorized.json")){
                Err(e) if e.kind()==std::io::ErrorKind::NotFound=>(),
                _=>return Err("Unapproved self-update authorization evidence is inconsistent; recovery data preserved.".into())
            }
            // The original package, exited parent and catalog lease are verified.
            // Retire the entire directory without inspecting or deleting a
            // partially copied helper; an incomplete copy must not block startup.
            drop(guard);retire(&txn,"unapproved")?;return Ok(());
        }
        recover(root,&txn,&plan)?;
        let pending_readiness=hashes(root)?==plan.new&&confirmation(&txn,&plan)?.is_none();
        drop(guard);
        if pending_readiness{return Ok(());}
        clean_completed(&txn,&plan)
    }
    // The verified executable and transaction lock stay owned until the
    // exact GUI exit request is approved or rejected.
    pub(crate) struct PreparedExit{txn:std::path::PathBuf,plan:Plan,_guard:fs::File,_helper:fs::File}
    impl PreparedExit{
        pub(crate) fn launch(self)->Result<(),String>{
            let receipt=Ready{schema:1,plan_revision:plan_revision(&self.plan)?,pid:self.plan.parent_pid,created:self.plan.parent_created.ok_or("Missing parent identity.")?};
            publish_evidence(&self.txn,"authorized.json",&receipt,false)?;
            match Command::new(self.txn.join("helper.exe")).arg("--internal-self-update").creation_flags(0x08000000).spawn(){
                Ok(_)=>Ok(()),
                Err(error)=>{
                    let path=self.txn.join("authorized.json");
                    if read_evidence(&self.txn,&self.plan,"authorized.json")?.as_ref()==Some(&receipt){
                        regular(&path)?;
                        fs::remove_file(path).map_err(err)?;
                    }
                    Err(err(error))
                }
            }
        }
    }
    fn authorized(txn:&Path,plan:&Plan)->Result<bool,String>{
        if plan.schema<4{return Ok(true);}
        Ok(read_evidence(txn,plan,"authorized.json")?.is_some_and(|receipt|receipt.pid==plan.parent_pid&&Some(receipt.created)==plan.parent_created))
    }
    pub fn prepare(root:&Path,archive:&Path,digest:&str,repo:&str,version:[u32;3],arch:&str)->Result<PreparedExit,String>{
        checked_dir(root)?;
        if !marker(&root.join("updainium.portable"))?.eq_ignore_ascii_case(repo){return Err("Wrong running distribution.".into());}
        let txn=root.join(TXN);
        if txn.exists(){
            let guard=lock_wait(&txn)?;
            let plan=load_plan(&txn)?;
            let actual=hashes(root)?;
            if plan.schema==4&&actual==plan.old&&plan.parent_pid==std::process::id()&&plan.parent_created==Some(creation_time(unsafe{GetCurrentProcess()})?)&&!authorized(&txn,&plan)?{
                // A vetoed preparation never launched a helper. Preserve the
                // previous staged files and allow a fresh explicit review.
                drop(guard);retire(&txn,"unapproved")?;
            }else{
                if actual!=plan.new||confirmation(&txn,&plan)?.is_none(){return Err("Previous self-update has not established GUI readiness; verified recovery files remain available.".into());}
                drop(guard);clean_completed(&txn,&plan)?;
            }
        }
        fs::create_dir(&txn).map_err(|e|format!("Cannot create self-update transaction; recover any previous update first: {e}"))?;
        let result=(||{
            let guard=lock(&txn)?;
            let old=txn.join("old");let new=txn.join("new");
            fs::create_dir(&old).map_err(err)?;fs::create_dir(&new).map_err(err)?;
            let current=hashes(root)?;
            for name in FILES{copy_durable_package_file(&root.join(name),&old.join(name))?;}
            let old_hash=exact_package(&old,repo)?;
            if old_hash!=current{return Err("The running package changed during staging.".into());}
            crate::archive::extract_verified(archive,&new,digest).map_err(err)?;
            let new_hash=exact_package(&new,repo)?;
            require_release_identity(&new,version,arch)?;
            for name in ["updainium.exe","updainium-cli.exe"]{crate::signature::require_not_invalid(&new.join(name))?;}
            if exact_package(&new,repo)?!=new_hash{return Err("Staged self-update package changed during signature inspection.".into());}
            if old_hash[2]==new_hash[2]{return Err("The release does not replace the current GUI binary.".into());}
            let plan=Plan{schema:4,repository:repo.to_owned(),parent_pid:std::process::id(),parent_created:Some(creation_time(unsafe{GetCurrentProcess()})?),old:old_hash,new:new_hash};
            let mut journal=fs::OpenOptions::new().write(true).create_new(true).open(txn.join("plan.pending")).map_err(err)?;
            journal.write_all(&serde_json::to_vec(&plan).map_err(err)?).map_err(err)?;journal.sync_all().map_err(err)?;drop(journal);
            let from=wide(&txn.join("plan.pending"));let to=wide(&txn.join("plan.json"));
            if unsafe{MoveFileExW(from.as_ptr(),to.as_ptr(),MOVEFILE_WRITE_THROUGH)}==0{return Err(err(std::io::Error::last_os_error()));}
            let helper=txn.join("helper.exe");
            copy_durable_package_file(&root.join("updainium.exe"),&helper)?;
            let helper_handle=open_package(&helper)?;
            if package_digest(&helper)?!=plan.old[2]{return Err("Self-update helper verification failed.".into());}
            Ok(PreparedExit{txn:txn.clone(),plan,_guard:guard,_helper:helper_handle})
        })();
        // An incomplete staging directory is preserved for startup reconciliation.
        result
    }
    fn restore_previous_files(root:&Path,txn:&Path,plan:&Plan)->Result<(),String>{
        if hashes(root)?!=plan.new||hashes(&txn.join("old"))?!=plan.old{return Err("Package files changed; automatic rollback is unsafe.".into());}
        // As with forward replacement, the GUI is always the last commit marker.
        for (index,name) in FILES.iter().enumerate(){replace_file(&txn.join("old").join(name),&root.join(name),txn,name,&plan.old[index],&plan.new[index])?;}
        if hashes(root)?!=plan.old{return Err("Previous package could not be verified after rollback.".into());}
        Ok(())
    }
    fn rollback_failed_start(root:&Path,txn:&Path,plan:&Plan,settings_before:&Option<String>)->Result<(),String>{
        let _guard=lock_wait(txn)?;
        let _catalog=catalog_lease(root)?;
        if load_plan(txn)?!=*plan||confirmation(txn,plan)?.is_some(){return Err("The update transaction changed or another GUI confirmed readiness.".into());}
        if &crate::external_store::read_settings(&root.join("app-data"))?!=settings_before{return Err("Settings changed after replacement; automatic rollback would be unsafe.".into());}
        restore_previous_files(root,txn,plan)
    }
    fn failed_start_message(root:&Path,txn:&Path,plan:&Plan,settings_before:&Option<String>,reason:String)->String{
        match rollback_failed_start(root,txn,plan,settings_before){
            Ok(())=>format!("{reason} The verified previous package was restored. Open Updainium again; app-data was not modified."),
            Err(error)=>format!("{reason} Automatic rollback was not completed: {error}. Verified recovery files remain available in .updainium-self-update; close Updainium before recovery."),
        }
    }
    pub fn helper()->Result<(),String>{
        let exe=std::env::current_exe().map_err(err)?;
        let txn=exe.parent().ok_or("Missing update directory.")?;
        if txn.file_name().and_then(|n|n.to_str())!=Some(TXN)||exe.file_name().and_then(|n|n.to_str())!=Some("helper.exe"){return Err("Invalid self-update helper location.".into());}
        let root=txn.parent().ok_or("Missing package root.")?;
        helper_at(root,txn,&exe,120_000,Duration::from_secs(90),|root|Command::new(root.join("updainium.exe")).current_dir(root).spawn())
    }
    fn helper_at(root:&Path,txn:&Path,exe:&Path,parent_timeout:u32,readiness_timeout:Duration,spawn:impl FnOnce(&Path)->std::io::Result<std::process::Child>)->Result<(),String>{
        let guard=lock_wait(txn)?;
        let plan=load_plan(txn)?;
        if package_digest(&exe)?!=plan.old[2]{return Err("Invalid self-update helper identity.".into());}
        if !authorized(txn,&plan)?{return Err("Self-update was not authorized by a completed GUI shutdown request. No package files were replaced.".into());}
        if !process_exited(&plan,parent_timeout)?{return Err("The original GUI or tray did not exit. No package files were replaced.".into());}
        let catalog=catalog_lease(root)?;
        let settings_before=crate::external_store::read_settings(&root.join("app-data"))?;
        if hashes(root)?!=plan.old{return Err("The original package changed after staging; no files were replaced.".into());}
        let result: Result<(), String> = (||{
            for (index,name) in FILES.iter().enumerate(){replace_file(&txn.join("new").join(name),&root.join(name),txn,name,&plan.new[index],&plan.old[index])?;}
            if hashes(root)?!=plan.new{return Err("Updated package verification failed.".into());}
            Ok(())
        })();
        if let Err(error)=result{
            recover(root,txn,&plan)?;
            return Err(format!("Self-update stopped; the matching package was recovered: {error}"));
        }
        drop(catalog);drop(guard);
        let mut child=match spawn(root){
            Ok(child)=>child,
            Err(error)=>return Err(failed_start_message(root,txn,&plan,&settings_before,format!("The replacement GUI could not be started: {error}."))),
        };
        match await_replacement(txn,&plan,&mut child,readiness_timeout){
            Ok(())=>Ok(()),
            Err(reason) if child.try_wait().is_ok_and(|status|status.is_some())=>Err(failed_start_message(root,txn,&plan,&settings_before,reason)),
            Err(reason)=>Err(reason),
        }
    }
    fn await_replacement(txn:&Path,plan:&Plan,child:&mut std::process::Child,timeout:Duration)->Result<(),String>{
        let started=Instant::now();
        let created=creation_time(child.as_raw_handle() as HANDLE)?;
        let mut observed_at:Option<Instant>=None;
        loop{
            if child.try_wait().map_err(err)?.is_some(){return Err("The replacement GUI exited before readiness. Verified old and new packages were retained in .updainium-self-update; close Updainium before manual recovery.".into());}
            if started.elapsed()>=timeout{return Err("Replacement GUI readiness was not confirmed. No process was terminated; verified recovery packages were retained in .updainium-self-update.".into());}
            if let Some(ready)=readiness(txn,plan)?.filter(|r|r.pid==child.id()&&r.created==created){
                if plan.schema<3{return Ok(());}
                let since=*observed_at.get_or_insert_with(Instant::now);
                if since.elapsed()>=Duration::from_secs(2){
                    let _guard=lock_wait(txn)?;
                    let saved:Plan=bounded_json(&txn.join("plan.json"),8192)?;
                    if &saved!=plan||readiness(txn,plan)?.as_ref()!=Some(&ready){return Err("The replacement readiness receipt changed.".into());}
                    if child.try_wait().map_err(err)?.is_some()||started.elapsed()>=timeout{return Err("The replacement GUI did not remain ready.".into());}
                    if confirmation(txn,plan)?.is_none(){publish_evidence(txn,"confirmed.json",&ready,false)?;}
                    return Ok(());
                }
            }else{observed_at=None;}
            std::thread::sleep(Duration::from_millis(250));
        }
    }
    pub fn show_error(message:&str){
        let text:Vec<u16>=message.encode_utf16().chain(Some(0)).collect();
        let caption:Vec<u16>="Updainium self-update".encode_utf16().chain(Some(0)).collect();
        unsafe{MessageBoxW(std::ptr::null_mut(),text.as_ptr(),caption.as_ptr(),MB_OK|MB_ICONERROR);}
    }
    #[cfg(test)]
    mod tests{
        use super::*;
        #[test]
        fn process_identity_distinguishes_reused_pid_and_running_parent(){
            let created=creation_time(unsafe{GetCurrentProcess()}).unwrap();
            let mut plan=Plan{schema:2,repository:String::new(),parent_pid:std::process::id(),parent_created:Some(created),old:Default::default(),new:Default::default()};
            assert!(!process_exited(&plan,0).unwrap());
            plan.parent_created=Some(created.saturating_add(1));assert!(process_exited(&plan,0).unwrap());
            plan.schema=1;plan.parent_created=None;assert!(!process_exited(&plan,0).unwrap());
        }
        #[test]
        fn schema_four_requires_exact_parent_authorization(){
            let root=std::env::temp_dir().join(format!("updainium-authorize-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();
            let plan=Plan{schema:4,repository:String::new(),parent_pid:12,parent_created:Some(34),old:Default::default(),new:Default::default()};
            assert!(!authorized(&root,&plan).unwrap());
            let mut receipt=Ready{schema:1,plan_revision:plan_revision(&plan).unwrap(),pid:13,created:34};
            publish_evidence(&root,"authorized.json",&receipt,false).unwrap();
            assert!(!authorized(&root,&plan).unwrap());
            receipt.pid=12;receipt.created=35;
            publish_evidence(&root,"authorized.json",&receipt,true).unwrap();
            assert!(!authorized(&root,&plan).unwrap());
            receipt.created=34;
            publish_evidence(&root,"authorized.json",&receipt,true).unwrap();
            assert!(authorized(&root,&plan).unwrap());
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn unapproved_partial_helper_is_retired_without_touching_original_package(){
            let root=std::env::temp_dir().join(format!("updainium-unapproved-helper-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();let txn=root.join(TXN);fs::create_dir(&txn).unwrap();
            let repo="https://github.com/lgg/Updainium";
            for folder in [&root,&txn.join("old"),&txn.join("new")]{
                if folder!=&root{fs::create_dir(folder).unwrap();}
                fs::write(folder.join("updainium.portable"),serde_json::to_vec(&serde_json::json!({"schema":1,"sourceUrl":repo})).unwrap()).unwrap();
                for name in ["updainium.exe","updainium-cli.exe"]{
                    let bytes=if folder.ends_with("new"){b"new".as_slice()}else{b"old".as_slice()};
                    fs::write(folder.join(name),bytes).unwrap();
                }
            }
            let created=creation_time(unsafe{GetCurrentProcess()}).unwrap();
            let plan=Plan{schema:4,repository:repo.into(),parent_pid:std::process::id(),parent_created:Some(created.saturating_add(1)),old:hashes(&root).unwrap(),new:hashes(&txn.join("new")).unwrap()};
            fs::write(txn.join("plan.json"),serde_json::to_vec(&plan).unwrap()).unwrap();
            fs::write(txn.join("helper.exe"),b"incomplete").unwrap();
            fs::create_dir(root.join("app-data")).unwrap();fs::write(root.join("app-data").join("settings.json"),b"keep").unwrap();
            recover_startup_at(&root).unwrap();
            assert!(!txn.exists());assert_eq!(hashes(&root).unwrap(),plan.old);
            let retired=fs::read_dir(&root).unwrap().filter_map(Result::ok).find(|e|e.file_name().to_string_lossy().starts_with(&format!("{TXN}-unapproved-"))).unwrap().path();
            assert_eq!(fs::read(retired.join("helper.exe")).unwrap(),b"incomplete");
            assert_eq!(fs::read(root.join("app-data").join("settings.json")).unwrap(),b"keep");
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn schema_three_requires_matching_confirmed_receipt(){
            let root=std::env::temp_dir().join(format!("updainium-confirmation-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();
            let plan=Plan{schema:3,repository:String::new(),parent_pid:1,parent_created:Some(1),old:Default::default(),new:Default::default()};
            let ready=Ready{schema:1,plan_revision:plan_revision(&plan).unwrap(),pid:2,created:3};
            fs::write(root.join("ready.json"),serde_json::to_vec(&ready).unwrap()).unwrap();
            assert!(readiness(&root,&plan).unwrap().is_some());
            assert!(confirmation(&root,&plan).unwrap().is_none());
            let wrong=Ready{schema:1,plan_revision:plan_revision(&plan).unwrap(),pid:4,created:3};
            fs::write(root.join("confirmed.json"),serde_json::to_vec(&wrong).unwrap()).unwrap();
            assert!(confirmation(&root,&plan).is_err());
            fs::write(root.join("confirmed.json"),serde_json::to_vec(&ready).unwrap()).unwrap();
            assert!(confirmation(&root,&plan).unwrap().as_ref()==Some(&ready));
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn replacement_exit_without_readiness_retains_transaction(){
            let root=std::env::temp_dir().join(format!("updainium-readiness-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();
            fs::write(root.join("old-package"),b"recovery").unwrap();
            let plan=Plan{schema:2,repository:String::new(),parent_pid:std::process::id(),parent_created:None,old:Default::default(),new:Default::default()};
            let system=std::env::var_os("SystemRoot").expect("Windows system directory");
            let mut child=Command::new(std::path::PathBuf::from(system).join("System32").join("cmd.exe")).args(["/d","/c","exit","7"]).spawn().unwrap();
            assert!(await_replacement(&root,&plan,&mut child,Duration::from_secs(10)).is_err());
            assert_eq!(child.wait().unwrap().code(),Some(7));
            assert_eq!(fs::read(root.join("old-package")).unwrap(),b"recovery");
            fs::write(root.join("ready.json"),b"{}").unwrap();
            assert!(readiness(&root,&plan).is_err());
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn replacement_fixture_child(){
            let Some(root)=std::env::var_os("UPDAINIUM_TEST_READY_ROOT")else{return;};
            let root=std::path::PathBuf::from(root);
            let mode=std::env::var("UPDAINIUM_TEST_READY_MODE").unwrap();
            let plan:Plan=bounded_json(&root.join("plan.json"),8192).unwrap();
            let receipt=Ready{schema:1,plan_revision:plan_revision(&plan).unwrap(),pid:if mode=="wrong-pid"{plan.parent_pid}else{std::process::id()},created:creation_time(unsafe{GetCurrentProcess()}).unwrap()};
            publish_evidence(&root,"ready.json",&receipt,false).unwrap();
            if mode=="early-exit"{return;}
            let deadline=Instant::now()+Duration::from_secs(12);
            while Instant::now()<deadline&&!root.join("stop-fixture").exists(){std::thread::sleep(Duration::from_millis(40));}
            fs::write(root.join("fixture-exited"),b"done").unwrap();
        }
        #[test]
        fn real_child_receipt_requires_stable_exact_process(){
            struct Fixture{root:std::path::PathBuf,child:std::process::Child}
            impl Drop for Fixture{
                fn drop(&mut self){
                    let _=fs::write(self.root.join("stop-fixture"),b"stop");
                    // Only terminate the disposable test harness child.
                    if self.child.try_wait().ok().flatten().is_none(){let _=self.child.kill();}
                    let _=self.child.wait();let _=fs::remove_dir_all(&self.root);
                }
            }
            for mode in ["success","early-exit","wrong-pid"]{
                let root=std::env::temp_dir().join(format!("updainium-live-ready-{}-{}-{mode}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
                fs::create_dir(&root).unwrap();
                fs::write(root.join("old-package"),b"keep").unwrap();
                let plan=Plan{schema:4,repository:String::new(),parent_pid:std::process::id(),parent_created:Some(creation_time(unsafe{GetCurrentProcess()}).unwrap()),old:Default::default(),new:Default::default()};
                fs::write(root.join("plan.json"),serde_json::to_vec(&plan).unwrap()).unwrap();
                let name=format!("{}::replacement_fixture_child",module_path!().split_once("::").unwrap().1);
                let child=Command::new(std::env::current_exe().unwrap()).args(["--exact",&name,"--nocapture"])
                    .env("UPDAINIUM_TEST_READY_ROOT",&root).env("UPDAINIUM_TEST_READY_MODE",mode).spawn().unwrap();
                let mut fixture=Fixture{root,child};
                let budget=if mode=="wrong-pid"{Duration::from_secs(4)}else{Duration::from_secs(10)};
                let result=await_replacement(&fixture.root,&plan,&mut fixture.child,budget);
                if mode=="success"{
                    assert!(result.is_ok(),"{result:?}");
                    let confirmed=confirmation(&fixture.root,&plan).unwrap().unwrap();
                    assert_eq!(confirmed.pid,fixture.child.id());
                }else{
                    assert!(result.is_err(),"{mode} must not confirm readiness");
                    assert!(confirmation(&fixture.root,&plan).unwrap().is_none());
                }
                assert_eq!(fs::read(fixture.root.join("old-package")).unwrap(),b"keep");
                fs::write(fixture.root.join("stop-fixture"),b"stop").unwrap();
                assert!(fixture.child.wait().unwrap().success());
                assert!(readiness(&fixture.root,&plan).unwrap().is_some(),"child fixture must actually publish its receipt");
            }
        }
        #[test]
        fn helper_transaction_replaces_or_recovers_after_real_child_exit(){
            // The test uses the same durable transaction and helper routine as
            // production; only the replacement executable is a test harness.
            let repo=format!("https://github.com/{}",option_env!("UPDAINIUM_BUILD_REPOSITORY").expect("build repository for native integration"));
            for mode in ["veto","parent-alive","launch-failed","early-exit","success"]{
                let root=std::env::temp_dir().join(format!("updainium-helper-{}-{}-{mode}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
                fs::create_dir(&root).unwrap();let txn=root.join(TXN);fs::create_dir(&txn).unwrap();
                let data=root.join("app-data");fs::create_dir(&data).unwrap();
                let settings=b"{\"version\":1,\"sources\":[]}";fs::write(data.join("settings.json"),settings).unwrap();
                let marker=serde_json::to_vec(&serde_json::json!({"schema":1,"sourceUrl":repo})).unwrap();
                for folder in [&root,&txn.join("old"),&txn.join("new")]{
                    if folder!=&root{fs::create_dir(folder).unwrap();}
                    fs::write(folder.join("updainium.portable"),&marker).unwrap();
                    for name in ["updainium.exe","updainium-cli.exe"]{
                        fs::write(folder.join(name),format!("{}-{name}",if folder.ends_with("new"){"new"}else{"old"})).unwrap();
                    }
                }
                fs::copy(root.join("updainium.exe"),txn.join("helper.exe")).unwrap();
                let created=creation_time(unsafe{GetCurrentProcess()}).unwrap();
                let plan=Plan{schema:4,repository:repo.clone(),parent_pid:std::process::id(),parent_created:Some(if mode=="parent-alive"{created}else{created.saturating_add(1)}),old:hashes(&root).unwrap(),new:hashes(&txn.join("new")).unwrap()};
                fs::write(txn.join("plan.json"),serde_json::to_vec(&plan).unwrap()).unwrap();
                if mode!="veto"{publish_evidence(&txn,"authorized.json",&Ready{schema:1,plan_revision:plan_revision(&plan).unwrap(),pid:plan.parent_pid,created:plan.parent_created.unwrap()},false).unwrap();}
                let result=helper_at(&root,&txn,&txn.join("helper.exe"),0,Duration::from_secs(10),|_|{
                    assert_eq!(hashes(&root).unwrap(),plan.new);
                    assert!(!matches!(mode,"veto"|"parent-alive"));
                    if mode=="launch-failed"{return Err(std::io::Error::other("fixture launch failure"));}
                    let name=format!("{}::replacement_fixture_child",module_path!().split_once("::").unwrap().1);
                    Command::new(std::env::current_exe().unwrap()).args(["--exact",&name,"--nocapture"]).env("UPDAINIUM_TEST_READY_ROOT",&txn).env("UPDAINIUM_TEST_READY_MODE",mode).spawn()
                });
                if mode=="success"{
                    assert!(result.is_ok(),"{result:?}");
                    assert!(confirmation(&txn,&plan).unwrap().is_some());
                    assert_eq!(hashes(&root).unwrap(),plan.new);
                    fs::write(txn.join("stop-fixture"),b"stop").unwrap();
                    let deadline=Instant::now()+Duration::from_secs(3);
                    while !txn.join("fixture-exited").exists()&&Instant::now()<deadline{std::thread::sleep(Duration::from_millis(40));}
                    assert!(txn.join("fixture-exited").exists());
                }else{
                    assert!(result.is_err(),"{mode}");
                    assert_eq!(hashes(&root).unwrap(),plan.old);
                    assert!(confirmation(&txn,&plan).unwrap().is_none());
                }
                assert_eq!(fs::read(data.join("settings.json")).unwrap(),settings);
                assert_eq!(hashes(&txn.join("old")).unwrap(),plan.old);
                fs::remove_dir_all(root).unwrap();
            }
        }
        #[test]
        fn rollback_restores_exact_package_and_preserves_user_data(){
            let root=std::env::temp_dir().join(format!("updainium-rollback-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();let txn=root.join(TXN);fs::create_dir(&txn).unwrap();let old=txn.join("old");fs::create_dir(&old).unwrap();
            let data=root.join("app-data");fs::create_dir(&data).unwrap();fs::write(data.join("settings.json"),b"keep").unwrap();
            for name in FILES{fs::write(old.join(name),format!("old-{name}")).unwrap();fs::write(root.join(name),format!("new-{name}")).unwrap();}
            let plan=Plan{schema:2,repository:String::new(),parent_pid:1,parent_created:Some(1),old:hashes(&old).unwrap(),new:hashes(&root).unwrap()};
            fs::write(root.join(FILES[1]),b"changed").unwrap();
            assert!(restore_previous_files(&root,&txn,&plan).is_err());
            assert_eq!(package_digest(&root.join(FILES[0])).unwrap(),plan.new[0]);
            fs::write(root.join(FILES[1]),format!("new-{}",FILES[1])).unwrap();
            restore_previous_files(&root,&txn,&plan).unwrap();
            assert_eq!(hashes(&root).unwrap(),plan.old);
            assert_eq!(fs::read(data.join("settings.json")).unwrap(),b"keep");
            fs::remove_dir_all(root).unwrap();
        }
        #[test]
        fn atomic_replacement_does_not_change_other_files(){
            let root=std::env::temp_dir().join(format!("updainium-replace-{}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
            fs::create_dir(&root).unwrap();let txn=root.join("txn");fs::create_dir(&txn).unwrap();
            let from=txn.join("new.exe");let to=root.join("old.exe");let data=root.join("app-data");
            fs::write(txn.join("replace-old.exe"),b"unrelated").unwrap();
            fs::write(&from,b"new").unwrap();fs::write(&to,b"old").unwrap();fs::write(&data,b"user").unwrap();
            let new=package_digest(&from).unwrap();let old=package_digest(&to).unwrap();
            assert!(replace_file(&from,&to,&txn,"old.exe",&"a".repeat(64),&old).is_err());
            assert!(replace_file(&from,&to,&txn,"old.exe",&new,&"a".repeat(64)).is_err());
            assert_eq!(fs::read(&to).unwrap(),b"old");
            replace_file(&from,&to,&txn,"old.exe",&new,&old).unwrap();
            assert_eq!(fs::read(to).unwrap(),b"new");assert_eq!(fs::read(data).unwrap(),b"user");assert_eq!(fs::read(txn.join("replace-old.exe")).unwrap(),b"unrelated");fs::remove_dir_all(root).unwrap();
        }
    }
}
#[cfg(windows)]
pub use windows::{recover_startup,helper,show_error};
#[cfg(windows)]
pub(crate) use windows::PreparedExit;
#[cfg(not(windows))]
pub(crate) struct PreparedExit;
#[cfg(not(windows))]
impl PreparedExit{pub(crate) fn launch(self)->Result<(),String>{Err("Unsupported self-update platform.".into())}}

#[tauri::command]
pub(crate) async fn confirm_self_update_ready(app:tauri::AppHandle)->Result<(),String>{
    #[cfg(windows)]{
        use tauri::Manager;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app)?;
            windows::acknowledge_ready(&config)
        }).await.map_err(|_|"Self-update readiness worker failed.".to_owned())?
    }
    #[cfg(not(windows))]{let _=app;Ok(())}
}

fn release_version(tag:&str)->Option<[u32;3]>{
    let clean=tag.strip_prefix('v').unwrap_or(tag);
    let parts=clean.split('.').map(|part|{
        if part.is_empty()||!part.bytes().all(|byte|byte.is_ascii_digit())||part.len()>1&&part.starts_with('0'){return None;}
        part.parse::<u32>().ok()
    }).collect::<Option<Vec<_>>>()?;
    parts.try_into().ok()
}

#[cfg(any(windows,test))]
fn portable_release_name(name:&str,version:[u32;3],arch:&str)->bool{
    matches!(arch,"x64"|"arm64") && (name==format!("Updainium_{arch}_portable.zip") ||
        name==format!("Updainium_{}.{}.{}_{arch}_portable.zip",version[0],version[1],version[2]))
}

#[cfg(any(windows,test))]
fn exact_published_asset(response:&serde_json::Value,tag:&str,name:&str,url:&str,sha256:&str)->bool{
    if release_version(tag).is_none()||sha256.len()!=64||!sha256.bytes().all(|byte|byte.is_ascii_hexdigit())||
       response["tag_name"].as_str()!=Some(tag)||response["draft"].as_bool()!=Some(false)||response["prerelease"].as_bool()!=Some(false){return false;}
    let Some(assets)=response["assets"].as_array() else{return false;};
    if assets.len()>1000{return false;}
    let mut matching=assets.iter().filter(|asset|asset["name"].as_str()==Some(name)||asset["browser_download_url"].as_str()==Some(url));
    let Some(asset)=matching.next() else{return false;};
    matching.next().is_none()&&asset["name"].as_str()==Some(name)&&asset["browser_download_url"].as_str()==Some(url)&&
        asset["digest"].as_str().is_some_and(|digest|digest.eq_ignore_ascii_case(&format!("sha256:{sha256}")))
}

#[cfg(any(windows,test))]
fn reviewed_self_update_row(row:&serde_json::Value,tag:&str,url:&str,name:&str,digest:&str)->Result<(),String>{
    if row["releaseCheckSucceeded"].as_bool()!=Some(true)||!row["privateProvider"].is_null()||
       !row["packageIdentity"].is_null()||!row["appIdentifier"].is_null()||
       !matches!(row.get("trackingOnly"),None|Some(serde_json::Value::Null)|Some(serde_json::Value::Bool(false)))||
       row["releaseTag"].as_str().or_else(||row["version"].as_str())!=Some(tag){
        return Err("Self-update requires a confirmed public managed release.".into());
    }
    let expected=crate::normalize_expected_sha256(Some(digest.to_owned()))?.ok_or("Missing self-update digest.")?;
    crate::require_reviewed_release(row,tag,url,name,Some(&expected),None)
}

#[tauri::command]
pub async fn start_portable_self_update(app:tauri::AppHandle,source_url:String,tag:String,asset_name:String,path:String,sha256:String)->Result<(),String>{
    #[cfg(windows)]
    {
        use tauri::Manager;
        let info=crate::portable::portable_self_info().await?.ok_or("The running application is not a recognized portable distribution.")?;
        if !supported_repository(&source_url)||!info.source_url.eq_ignore_ascii_case(&source_url){return Err("Release source does not match the running distribution.".into());}
        let version=release_version(&tag).ok_or("Automatic replacement requires a stable release version.")?;
        if version<=release_version(env!("CARGO_PKG_VERSION")).ok_or("Invalid running version.")?{return Err("Self-update must be newer than the running package.".into());}
        let arch=match std::env::consts::ARCH{"x86_64"=>"x64","aarch64"=>"arm64",_=>return Err("Unsupported portable architecture.".into())};
        if !portable_release_name(&asset_name,version,arch){return Err("The selected asset does not match the running portable architecture.".into());}
        let repo=source_url.strip_prefix("https://github.com/").ok_or("Invalid release source.")?;
        let api=format!("https://api.github.com/repos/{repo}/releases/tags/{tag}");
        let cache=app.state::<crate::provider_http::PageCache>();let tokens=app.state::<crate::github::ApiTokenState>();
        let response=crate::provider_http::fetch_page(&cache,&tokens,vec![api],crate::provider_http::Mode::PublicTracking,None).await?.payload;
        let expected_url=format!("{source_url}/releases/download/{tag}/{asset_name}");
        if !exact_published_asset(&response,&tag,&asset_name,&expected_url,&sha256){
            return Err("The exact stable release asset and its published SHA-256 could not be verified.".into());
        }
        let cache_dir=app.path().app_cache_dir().map_err(|e|e.to_string())?;
        let config=app.path().app_config_dir().map_err(|e|e.to_string())?;
        let root=std::path::PathBuf::from(info.directory);
        let app_worker=app.clone();
        let prepared=tauri::async_runtime::spawn_blocking(move||{
            let _admission=crate::admit_gui_mutation(&app_worker)?;
            let transfers=app_worker.state::<crate::DownloadsState>();
            let _transfer=transfers.transfer.try_lock().map_err(|_|"Installer cache is busy.")?;
            crate::package_managers::require_native_idle(&config)?;
            let directory=std::fs::canonicalize(cache_dir).map_err(|e|e.to_string())?;
            crate::check_regular_file(Path::new(&path))?;
            let archive=std::fs::canonicalize(path).map_err(|e|e.to_string())?;
            if archive.parent()!=Some(directory.as_path())||!archive.is_file(){return Err("Self-update archive must be in the local installer cache.".into());}
            let name=archive.file_name().and_then(|v|v.to_str()).ok_or("Invalid self-update cache name.")?;
            let id=crate::load_download_meta(&directory,name).and_then(|m|m.source_id).ok_or("Self-update cache source binding is missing.")?;
            let row=crate::tracked_authority::source(&config,&id)?;
            let saved_root=row["portableDirectory"].as_str().ok_or("Self-update catalog path is missing.")?;
            if std::fs::canonicalize(saved_root).map_err(|e|e.to_string())?!=std::fs::canonicalize(&root).map_err(|e|e.to_string())?||
               row["url"].as_str()!=Some(source_url.as_str()){return Err("Self-update catalog selection changed.".into());}
            reviewed_self_update_row(&row,&tag,&expected_url,&asset_name,&sha256)?;
            let digest=sha256.to_ascii_lowercase();
            if crate::verified_cache_name(&expected_url,&asset_name,&digest,Some(&id))?!=name{return Err("Self-update cached asset does not match the reviewed release.".into());}
            crate::require_cached_asset_binding(&directory,name,&id,&expected_url,&asset_name,Some(&digest),&digest)?;
            if crate::tracked_authority::source(&config,&id)?!=row{return Err("Self-update catalog selection changed during preparation.".into());}
            windows::prepare(&root,&archive,&digest,&source_url,version,arch)
        }).await.map_err(|e|e.to_string())??;
        crate::request_gui_exit_with(&app,Some(prepared))
    }
    #[cfg(not(windows))]
    {let _=(app,source_url,tag,asset_name,path,sha256);Err("Automatic replacement is only supported for identified Windows portable builds.".into())}
}
#[cfg(test)]
#[test]
fn self_update_only_accepts_stable_triplets(){
    assert_eq!(release_version("v1.8.0"),Some([1,8,0]));assert_eq!(release_version("v1.8.0-beta.1"),None);assert_eq!(release_version("1.8"),None);
}

#[cfg(test)]
#[test]
fn self_update_requires_one_exact_published_asset(){
    use serde_json::json;
    let tag="v2.0.1";let name="Updainium_2.0.1_x64_portable.zip";
    let url="https://github.com/owner/repo/releases/download/v2.0.1/Updainium_2.0.1_x64_portable.zip";
    let sha="a".repeat(64);
    let asset=json!({"name":name,"browser_download_url":url,"digest":format!("sha256:{sha}")});
    let good=json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[asset.clone()]});
    assert!(exact_published_asset(&good,tag,name,url,&sha));
    for bad in [json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[asset.clone(),asset.clone()]}),
        json!({"tag_name":tag,"draft":false,"prerelease":true,"assets":[asset.clone()]}),
        json!({"tag_name":tag,"draft":false,"assets":[asset.clone()]}),
        json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{"name":name,"browser_download_url":url.to_ascii_lowercase(),"digest":format!("sha256:{sha}")}]})]{
        assert!(!exact_published_asset(&bad,tag,name,url,&sha));
    }
    for bad in ["+2.0.1","v02.0.1","v2.0.01","v2.0.1-rc.1","2.0.1.0"]{assert!(release_version(bad).is_none());}
}

#[cfg(test)]
#[test]
fn self_update_respects_current_catalog_policy_and_verification(){
    use serde_json::json;
    let tag="v2.0.1";let name="Updainium_2.0.1_x64_portable.zip";
    let url="https://github.com/owner/repo/releases/download/v2.0.1/Updainium_2.0.1_x64_portable.zip";
    let digest="a".repeat(64);
    let row=json!({"version":tag,"releaseTag":tag,"releaseCheckSucceeded":true,"assetUrl":url,"assetName":name,"sha256":digest});
    assert!(reviewed_self_update_row(&row,tag,url,name,&digest).is_ok());
    for patch in [json!({"pinnedVersion":"v2.0.0"}),json!({"skippedVersions":[tag]}),json!({"hashVerified":false}),json!({"verificationStatus":"failed"}),json!({"releaseCheckSucceeded":null}),json!({"trackingOnly":true}),json!({"privateProvider":"github"}),json!({"appIdentifier":"Other.App"}),json!({"releaseTag":"v2.0.2"})]{
        let mut denied=row.clone();denied.as_object_mut().unwrap().extend(patch.as_object().unwrap().clone());
        assert!(reviewed_self_update_row(&denied,tag,url,name,&digest).is_err());
    }
}

#[test]
fn portable_release_name_accepts_stable_and_exact_legacy_architecture(){
    let v=[2,0,1];
    for name in ["Updainium_x64_portable.zip","Updainium_2.0.1_x64_portable.zip"]{assert!(portable_release_name(name,v,"x64"));}
    for name in ["Updainium_arm64_portable.zip","Updainium_2.0.2_x64_portable.zip","updainium_x64_portable.zip","../Updainium_x64_portable.zip"]{assert!(!portable_release_name(name,v,"x64"));}
    assert!(portable_release_name("Updainium_arm64_portable.zip",v,"arm64"));
    assert!(!portable_release_name("Updainium_x86_portable.zip",v,"x86"));
}
