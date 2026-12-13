use std::io::Write;
use tauri_plugin_dialog::DialogExt;

pub fn notices()->&'static str{include_str!(concat!(env!("OUT_DIR"),"/distribution-notices.txt"))}

#[tauri::command]
pub async fn export_distribution_notices(app:tauri::AppHandle)->Result<bool,String>{
    let admission=crate::admit_gui_mutation(&app)?;
    tauri::async_runtime::spawn_blocking(move||{
        let _admission=admission;
        let Some(file)=app.dialog().file().set_file_name("Updainium-licenses.txt").add_filter("Text",&["txt"]).blocking_save_file()else{return Ok(false);};
        let path=file.into_path().map_err(|e|e.to_string())?;
        let mut output=std::fs::OpenOptions::new().write(true).create_new(true).open(path).map_err(|e|e.to_string())?;
        output.write_all(notices().as_bytes()).and_then(|_|output.sync_all()).map_err(|e|e.to_string())?;
        Ok(true)
    }).await.map_err(|e|e.to_string())?
}
