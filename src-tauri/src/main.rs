#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
#[path="binary_identity.rs"]
mod binary_identity;
#[cfg(windows)]
binary_identity::embed_identity!("gui");

fn main() {
    #[cfg(windows)]
    std::hint::black_box(&BINARY_IDENTITY);
    if std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-managed-startup")){
        let args=std::env::args_os().skip(2).collect::<Vec<_>>();
        let result=if args.len()==1{args[0].to_str().ok_or("Invalid startup identity.".to_owned()).and_then(updainium_lib::launch_managed_startup)}else{Err("Invalid startup arguments.".into())};
        if let Err(error)=result{eprintln!("{error}");std::process::exit(1);}
        return;
    }
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--internal-extract-zip")) {
        if let Err(error) = updainium_lib::archive::extract_from_environment() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(windows)]
    {
        if std::env::args_os().nth(1).as_deref()==Some(std::ffi::OsStr::new("--internal-self-update")){
            if let Err(error)=updainium_lib::self_update::helper(){updainium_lib::self_update::show_error(&error);std::process::exit(1);}
            return;
        }
        if let Err(error)=updainium_lib::self_update::recover_startup(){updainium_lib::self_update::show_error(&error);std::process::exit(1);}
    }
    updainium_lib::run()
}
