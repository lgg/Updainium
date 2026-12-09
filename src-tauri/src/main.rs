#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--internal-extract-zip")) {
        if let Err(error) = updainium_lib::archive::extract_from_environment() {
            eprintln!("{error}");
            std::process::exit(1);
        }
        return;
    }
    updainium_lib::run()
}
