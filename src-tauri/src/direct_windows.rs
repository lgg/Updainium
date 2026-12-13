//! Direct uninstall registry identity and typed native executable invocation.
use std::{path::{Path,PathBuf,Component,Prefix},fs,process::Command,os::windows::{process::CommandExt,fs::MetadataExt}};
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND,ERROR_PATH_NOT_FOUND,ERROR_SUCCESS,LocalFree},
    System::{Registry::{RegOpenKeyExW,RegQueryValueExW,RegCloseKey,HKEY,HKEY_LOCAL_MACHINE,HKEY_CURRENT_USER,KEY_QUERY_VALUE,KEY_WOW64_32KEY,KEY_WOW64_64KEY,REG_SZ,REG_DWORD},Threading::{GetCurrentProcess,IsWow64Process}},
    UI::Shell::CommandLineToArgvW,
};
#[derive(Debug,PartialEq,Eq)]
struct Entry{version:String,scope:&'static str,view:u32,command:Option<String>,msi:bool}
struct Key(HKEY);
impl Drop for Key{fn drop(&mut self){unsafe{RegCloseKey(self.0);}}}
fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
fn string_value(key:&Key,name:&str,limit:usize)->Result<Option<String>,String>{
    let name=wide(name);
    let mut buffer=vec![0u16;limit+1];let mut bytes=(buffer.len()*2) as u32;let mut kind=0;
    let status=unsafe{RegQueryValueExW(key.0,name.as_ptr(),std::ptr::null(),&mut kind,buffer.as_mut_ptr().cast(),&mut bytes)};
    if status==ERROR_FILE_NOT_FOUND{return Ok(None);}
    if status!=ERROR_SUCCESS||kind!=REG_SZ||bytes as usize>buffer.len()*2||bytes%2!=0{return Err("Native registry string is unreadable, oversized or unsupported.".into());}
    let words=&buffer[..bytes as usize/2];
    let end=words.iter().position(|v|*v==0).unwrap_or(words.len());
    if end>limit||words[end..].iter().any(|v|*v!=0){return Err("Invalid native registry string.".into());}
    let value=String::from_utf16(&words[..end]).map_err(|_|"Invalid native registry string.")?;
    if value.chars().any(char::is_control){return Err("Native registry string contains control characters.".into());}
    Ok(Some(value))
}
fn registry_flag(key:&Key,field:&str)->Result<bool,String>{
    let name=wide(field);let mut value=0u32;let mut bytes=4;let mut kind=0;
    let status=unsafe{RegQueryValueExW(key.0,name.as_ptr(),std::ptr::null(),&mut kind,(&mut value as *mut u32).cast(),&mut bytes)};
    if status==ERROR_FILE_NOT_FOUND{return Ok(false);}
    if status!=ERROR_SUCCESS||kind!=REG_DWORD||bytes!=4||value>1{return Err(format!("Invalid {field} registry flag."));}
    Ok(value==1)
}
fn read_entry(identifier:&str,uninstall:bool)->Result<Option<Entry>,String>{
    crate::validate_identifier(identifier)?;
    let mut wow=0;
    if cfg!(target_pointer_width="32")&&unsafe{IsWow64Process(GetCurrentProcess(),&mut wow)}==0{return Err("Could not establish native registry views.".into());}
    let mut roots=vec![(HKEY_LOCAL_MACHINE,KEY_WOW64_32KEY,"machine"),(HKEY_CURRENT_USER,0,"user")];
    if cfg!(target_pointer_width="64")||wow!=0{roots.push((HKEY_LOCAL_MACHINE,KEY_WOW64_64KEY,"machine"));}
    let path=wide(&format!(r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\{identifier}"));
    let mut matched=None;
    for (root,view,scope) in roots{
        let mut key=std::ptr::null_mut();
        let status=unsafe{RegOpenKeyExW(root,path.as_ptr(),0,KEY_QUERY_VALUE|view,&mut key)};
        if status==ERROR_FILE_NOT_FOUND||status==ERROR_PATH_NOT_FOUND{continue;}
        if status!=ERROR_SUCCESS{return Err(format!("Native registry lookup failed ({status}); presence unknown."));}
        let key=Key(key);
        if matched.is_some(){return Err("Multiple uninstall registry entries match this identifier.".into());}
        let version=string_value(&key,"DisplayVersion",1024)?.unwrap_or_default();
        let command=if uninstall{string_value(&key,"UninstallString",32766)?}else{None};
        if uninstall&&(registry_flag(&key,"SystemComponent")?||registry_flag(&key,"NoRemove")?||string_value(&key,"DisplayName",1024)?.is_none_or(|v|v.trim().is_empty())){return Err("Hidden or protected native uninstall entry; use the OS interface.".into());}
        let msi=uninstall&&registry_flag(&key,"WindowsInstaller")?;
        matched=Some(Entry{version,scope,view,command,msi});
    }
    Ok(matched)
}
pub(crate) fn version(id:&str,scope:Option<&str>)->Result<Option<String>,String>{
    if scope.is_some_and(|v|!matches!(v,"user"|"machine")){return Err("Invalid Windows installation scope.".into());}
    match read_entry(id,false)?{
        Some(entry) if scope.is_some_and(|v|v!=entry.scope)=>Err("Installation scope differs from the selected package scope.".into()),
        Some(entry)=>observed_version(entry.version),
        None=>Ok(None),
    }
}
fn observed_version(value:String)->Result<Option<String>,String>{
    if value.trim().is_empty(){return Err("The application registry entry exists but reports no installed version. Review the installation before updating.".into());}
    Ok(Some(value))
}
fn split_command(raw:&str)->Result<Vec<String>,String>{
    if raw.trim()!=raw||raw.is_empty()||raw.len()>32766||raw.chars().any(char::is_control){return Err("Invalid native uninstall command.".into());}
    let text=wide(raw);let mut count=0;
    let argv=unsafe{CommandLineToArgvW(text.as_ptr(),&mut count)};
    if argv.is_null(){return Err("Could not parse native uninstall command.".into());}
    struct Args(*mut *mut u16);
    impl Drop for Args{fn drop(&mut self){unsafe{LocalFree(self.0.cast());}}}
    let argv=Args(argv);
    if !(1..=128).contains(&count){return Err("Unsupported uninstall argument count.".into());}
    let mut result=Vec::new();
    for i in 0..count as usize{
        let arg=unsafe{*argv.0.add(i)};if arg.is_null(){return Err("Invalid native uninstall argument.".into());}
        let mut len=0;while len<=32766&&unsafe{*arg.add(len)}!=0{len+=1;}
        if len>32766{return Err("Uninstall argument exceeds size limit.".into());}
        result.push(String::from_utf16(unsafe{std::slice::from_raw_parts(arg,len)}).map_err(|_|"Invalid uninstall argument.")?);
    }
    Ok(result)
}
fn product_code(s:&str)->bool{
    if s.len()!=38||!s.starts_with('{')||!s.ends_with('}'){return false;}
    let parts=s[1..37].split('-').collect::<Vec<_>>();
    parts.iter().map(|p|p.len()).eq([8,4,4,4,12])&&parts.iter().all(|p|p.bytes().all(|b|b.is_ascii_hexdigit()))
}
fn msi_product(id:&str,args:&[String])->Result<(),String>{
    if !product_code(id){return Err("MSI uninstall identifier is not an exact product code.".into());}
    let (switch,code)=match args{
        [combined] if combined.len()>2&&combined.is_char_boundary(2)=>combined.split_at(2),
        [switch,code]=>(switch.as_str(),code.as_str()),
        _=>return Err("Unsupported MSI uninstall command; use native settings.".into()),
    };
    if !(switch.eq_ignore_ascii_case("/x")||switch.eq_ignore_ascii_case("/i"))||!code.eq_ignore_ascii_case(id){return Err("MSI uninstall product code does not match the reviewed registry identity.".into());}
    Ok(())
}
fn local_exe(path:&Path)->Result<PathBuf,String>{
    if !path.is_absolute()||!matches!(path.components().next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(_)))||
       path.components().any(|c|matches!(c,Component::CurDir|Component::ParentDir))||path.extension().and_then(|v|v.to_str()).is_none_or(|v|!v.eq_ignore_ascii_case("exe")){return Err("Uninstall requires an absolute local executable.".into());}
    crate::storage::fixed_drive(path)?;
    for ancestor in path.ancestors(){
        let m=fs::symlink_metadata(ancestor).map_err(|e|e.to_string())?;
        if m.file_attributes()&0x400!=0||m.file_type().is_symlink()||ancestor!=path&&!m.is_dir(){return Err("Linked or mounted uninstaller path is unsupported.".into());}
    }
    crate::check_regular_file(path)?;
    let canonical=fs::canonicalize(path).map_err(|e|e.to_string())?;
    let dos=canonical.to_str().and_then(|v|v.strip_prefix(r"\\?\")).ok_or("Canonical local uninstaller unavailable.")?;
    if !dos.eq_ignore_ascii_case(&path.to_str().ok_or("Invalid uninstaller path.")?.replace('/',"\\")){return Err("Uninstaller path alias is unsupported.".into());}
    Ok(PathBuf::from(dos))
}
fn plan(id:&str,entry:&Entry)->Result<(PathBuf,Vec<String>),String>{
    let command=entry.command.as_deref().ok_or("No supported uninstall command is registered.")?;
    let args=split_command(command)?;
    let executable=Path::new(&args[0]);
    let name=executable.file_name().and_then(|v|v.to_str()).ok_or("Invalid uninstall executable.")?.to_ascii_lowercase();
    if entry.msi{
        if !matches!(name.as_str(),"msiexec"|"msiexec.exe"){return Err("Unrecognized MSI uninstall executable.".into());}
        msi_product(id,&args[1..])?;
        let system=std::env::var_os("SystemRoot").map(PathBuf::from).ok_or("Windows directory unavailable.")?;
        return Ok((local_exe(&system.join("System32").join("msiexec.exe"))?,vec!["/x".into(),id.into(),"/norestart".into()]));
    }
    if matches!(name.as_str(),"cmd.exe"|"powershell.exe"|"pwsh.exe"|"wscript.exe"|"cscript.exe"|"mshta.exe"|"rundll32.exe"|"regsvr32.exe"|"msiexec.exe"|"explorer.exe"|"bash.exe"|"sh.exe"){return Err("Shell-based or indirect uninstall commands require native settings.".into());}
    Ok((local_exe(executable)?,args[1..].to_vec()))
}
pub(crate) fn uninstall_plan(id:&str,expected_version:&str)->Result<(Command,bool,String),String>{
    let entry=read_entry(id,true)?.ok_or("No exact native uninstall entry found.")?;
    crate::tracked_authority::require_reviewed_version(&entry.version,expected_version)?;
    let (executable,args)=plan(id,&entry)?;
    let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
    let binary=crate::download_control::reviewed_digest(&executable,None,Some(512*1024*1024),||{
        if std::time::Instant::now()>=deadline{Err("Native uninstaller review timed out.".into())}else{Ok(())}
    })?;
    if read_entry(id,true)?.as_ref()!=Some(&entry){return Err("Native uninstall entry changed; review again.".into());}
    binary.recheck(&executable)?;
    let fingerprint=crate::tracked_authority::review_fingerprint(&serde_json::json!([
        "windows",id,entry.version,entry.scope,entry.view,entry.command,entry.msi,executable,args,binary.digest
    ]))?;
    let mut command=Command::new(executable);
    command.args(args).creation_flags(0x08000000);
    Ok((command,entry.msi,fingerprint))
}
#[cfg(test)]mod tests{use super::*;
 #[test]fn missing_display_version_is_unknown_not_absent(){
    assert!(observed_version(String::new()).is_err());
    assert!(observed_version(" ".into()).is_err());
    assert_eq!(observed_version("4.0.0.9".into()).unwrap(),Some("4.0.0.9".into()));
 }
 #[test]fn msi_uninstall_requires_exact_product_identity(){
    let id="{12345678-1234-1234-1234-123456789ABC}";
    assert!(msi_product(id,&[format!("/I{id}")]).is_ok());
    assert!(msi_product(id,&["/x".into(),id.into()]).is_ok());
    assert!(msi_product(id,&["/x".into(),"{00000000-0000-0000-0000-000000000000}".into()]).is_err());
    assert!(msi_product(id,&[format!("/x{id}"),"/quiet".into()]).is_err());
 }
 #[test]fn read_only_registry_probe_and_msi_plan(){
    let unknown=format!("UpdainiumTestMissing-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
    assert_eq!(version(&unknown,None).unwrap(),None);
    let id="{12345678-1234-1234-1234-123456789ABC}";
    let entry=Entry{version:"1".into(),scope:"user",view:0,command:Some(format!("msiexec /I{id}")),msi:true};
    let (path,args)=plan(id,&entry).unwrap();
    assert!(path.file_name().unwrap().to_string_lossy().eq_ignore_ascii_case("msiexec.exe"));
    assert_eq!(args,vec!["/x",id,"/norestart"]);
    let entry=Entry{command:Some("cmd.exe /c anything".into()),msi:false,..entry};
    assert!(plan(id,&entry).is_err());
 }
 #[test]fn native_arguments_are_not_shell_commands(){
    assert_eq!(split_command(r#""C:\App Files\uninstall.exe" "value & other""#).unwrap(),vec![r"C:\App Files\uninstall.exe","value & other"]);
    assert!(split_command(" cmd.exe /c other").is_err());
 }
}
