//! Local SCM inventory. Query-only access; never return service command lines,
//! credentials, trigger data, process IDs, or attempt service mutation.
use super::*;

#[cfg(any(windows,test))]
fn configured(start:Option<u32>,delayed:Option<bool>)->&'static str{
    match start{
        Some(0)=>"boot",
        Some(1)=>"system",
        Some(2)=>match delayed{Some(true)=>"automatic-delayed",Some(false)=>"automatic",None=>"automatic-delay-unknown"},
        Some(3)=>"manual",
        Some(4)=>"disabled",
        _=>"unknown",
    }
}
#[cfg(any(windows,test))]
fn runtime(state:u32)->&'static str{
    match state{1=>"stopped",2=>"start-pending",3=>"stop-pending",4=>"running",5=>"continue-pending",6=>"pause-pending",7=>"paused",_=>"unknown"}
}
#[cfg(any(windows,test))]
fn trigger(count:Option<u32>)->&'static str{match count{Some(0)=>"native",Some(_)=>"native-trigger",None=>"unknown"}}

#[cfg(windows)]
mod native{
    use super::*;
    use std::{mem::{size_of,align_of},ptr, slice};
    use windows_sys::Win32::{Foundation::{GetLastError,ERROR_MORE_DATA},System::Services::*};
    const ENUM_BYTES:usize=256*1024;
    const CONFIG_BYTES:usize=8*1024;
    struct Handle(SC_HANDLE);
    impl Drop for Handle{fn drop(&mut self){unsafe{CloseServiceHandle(self.0);}}}
    fn checked(handle:SC_HANDLE)->Option<Handle>{if handle.is_null(){None}else{Some(Handle(handle))}}
    // usize alignment covers SCM structures on both supported architectures.
    fn aligned(bytes:usize)->Vec<usize>{vec![0;bytes.div_ceil(size_of::<usize>())]}
    pub(super) fn name_in_buffer(buffer:&[usize],p:*const u16)->Option<String>{
        let base=buffer.as_ptr() as usize;
        let size=std::mem::size_of_val(buffer);
        let offset=(p as usize).checked_sub(base)?;
        if offset>=size||offset%align_of::<u16>()!=0{return None;}
        // The API owns the pointers only until the next enumeration call.
        let count=((size-offset)/size_of::<u16>()).min(1025);
        let data=unsafe{slice::from_raw_parts(buffer.as_ptr().cast::<u8>().add(offset).cast::<u16>(),count)};
        let end=data.iter().position(|v|*v==0)?;
        String::from_utf16(&data[..end]).ok().filter(|s|clean(s))
    }
    fn config_start(service:&Handle)->Option<u32>{
        let mut buffer=aligned(CONFIG_BYTES);let mut needed=0;
        let ok=unsafe{QueryServiceConfigW(service.0,buffer.as_mut_ptr().cast::<QUERY_SERVICE_CONFIGW>(),CONFIG_BYTES as u32,&mut needed)};
        if ok==0{return None;}
        // Only the scalar start type is retained, not path or account fields.
        Some(unsafe{(*buffer.as_ptr().cast::<QUERY_SERVICE_CONFIGW>()).dwStartType})
    }
    fn config2_scalar(service:&Handle,level:u32)->Option<u32>{
        let mut buffer=aligned(CONFIG_BYTES);let mut needed=0;
        let ok=unsafe{QueryServiceConfig2W(service.0,level,buffer.as_mut_ptr().cast::<u8>(),CONFIG_BYTES as u32,&mut needed)};
        if ok==0{return None;}
        // DELAYED_AUTO_START_INFO, TRIGGER_INFO and LAUNCH_PROTECTED_INFO all
        // begin with the documented 32-bit scalar; do not traverse trigger pointers.
        Some(unsafe{ptr::read_unaligned(buffer.as_ptr().cast::<u32>())})
    }
    pub(super) fn scan(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
        ctx.check()?;
        let scm=checked(unsafe{OpenSCManagerW(ptr::null(),ptr::null(),SC_MANAGER_CONNECT|SC_MANAGER_ENUMERATE_SERVICE)}).ok_or("Local service inventory access is unavailable.")?;
        let mut entries=Vec::new();let mut complete=true;let mut resume=0u32;
        let mut seen=std::collections::HashSet::new();
        // Native paging is bounded even when the SCM database changes mid-scan.
        for _ in 0..64{
            if ctx.check().is_err(){return Ok((entries,false));}
            let previous=resume;
            let mut buffer=aligned(ENUM_BYTES);let mut needed=0u32;let mut returned=0u32;
            let ok=unsafe{EnumServicesStatusExW(scm.0,SC_ENUM_PROCESS_INFO,SERVICE_WIN32,SERVICE_STATE_ALL,buffer.as_mut_ptr().cast::<u8>(),ENUM_BYTES as u32,&mut needed,&mut returned,&mut resume,ptr::null())};
            if ok==0&&unsafe{GetLastError()}!=ERROR_MORE_DATA{return if entries.is_empty(){Err("Native SCM enumeration failed.".into())}else{Ok((entries,false))};}
            if returned as usize>ENUM_BYTES/size_of::<ENUM_SERVICE_STATUS_PROCESSW>(){return Err("Invalid SCM enumeration length.".into());}
            let rows=unsafe{slice::from_raw_parts(buffer.as_ptr().cast::<ENUM_SERVICE_STATUS_PROCESSW>(),returned as usize)};
            for native in rows{
                if ctx.check().is_err()||entries.len()>=MAX_ROWS{return Ok((entries,false));}
                let Some(id)=name_in_buffer(&buffer,native.lpServiceName)else{complete=false;continue;};
                if !seen.insert(id.to_lowercase()){complete=false;continue;}
                let name=name_in_buffer(&buffer,native.lpDisplayName).unwrap_or_else(||{complete=false;id.clone()});
                let wide:Vec<u16>=id.encode_utf16().chain(Some(0)).collect();
                let service=checked(unsafe{OpenServiceW(scm.0,wide.as_ptr(),SERVICE_QUERY_CONFIG)});
                let start=service.as_ref().and_then(config_start);
                let delayed=if start==Some(2){service.as_ref().and_then(|h|config2_scalar(h,SERVICE_CONFIG_DELAYED_AUTO_START_INFO)).map(|v|v!=0)}else{None};
                let triggers=service.as_ref().and_then(|h|config2_scalar(h,SERVICE_CONFIG_TRIGGER_INFO));
                let protection=service.as_ref().and_then(|h|config2_scalar(h,SERVICE_CONFIG_LAUNCH_PROTECTED));
                if start.is_none()||start==Some(2)&&delayed.is_none()||triggers.is_none(){complete=false;}
                let limitation=if protection.is_some_and(|p|p!=0){"Protected service; system configuration is read-only."}else if start.is_none(){"Native configuration unavailable or access denied; runtime observation only."}else if triggers.is_none()||start==Some(2)&&delayed.is_none(){"Some native configuration evidence is unavailable; system services remain read-only."}else{"System services are read-only; triggers and configured start type are independent of runtime."};
                entries.push(readonly("windows-services",&id,&name,"system","service",trigger(triggers),configured(start,delayed),runtime(native.ServiceStatusProcess.dwCurrentState),limitation));
            }
            if ok!=0{return Ok((entries,complete));}
            if returned==0||resume==previous{return Ok((entries,false));}
        }
        Ok((entries,false))
    }
}

pub fn scan(ctx:&Context<'_>)->Result<(Vec<Entry>,bool),String>{
    #[cfg(windows)]{native::scan(ctx)}
    #[cfg(not(windows))]{let _=ctx;Err("SCM inventory requires Windows.".into())}
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn start_modes_are_independent_from_runtime_and_triggers(){
        assert_eq!(configured(Some(0),None),"boot");
        assert_eq!(configured(Some(1),None),"system");
        assert_eq!(configured(Some(2),Some(true)),"automatic-delayed");
        assert_eq!(configured(Some(2),Some(false)),"automatic");
        assert_eq!(configured(Some(2),None),"automatic-delay-unknown");
        assert_eq!(configured(Some(3),None),"manual");
        assert_eq!(configured(Some(4),None),"disabled");
        assert_eq!(configured(None,None),"unknown");
        assert_eq!(runtime(1),"stopped");assert_eq!(runtime(4),"running");assert_eq!(runtime(7),"paused");
        assert_eq!(trigger(Some(0)),"native");assert_eq!(trigger(Some(2)),"native-trigger");assert_eq!(trigger(None),"unknown");
    }
    #[cfg(windows)]
    #[test]fn service_names_must_point_into_the_native_buffer(){
        let mut buffer=vec![0usize;16];
        let p=buffer.as_mut_ptr().cast::<u16>();
        unsafe{p.write(65);p.add(1).write(0);}
        assert_eq!(native::name_in_buffer(&buffer,p).as_deref(),Some("A"));
        assert!(native::name_in_buffer(&buffer,std::ptr::null()).is_none());
    }
}
