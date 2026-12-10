use crate::{installed_printers,pick_file,production::Config,startup,startup_checked,test_connection};
use serde::{Serialize,Deserialize};
use std::sync::atomic::{AtomicBool,Ordering};
use tauri::Manager;

type Reply<T> = Result<T,String>;
const VERSION:&str=match option_env!("FUJIFILM_BUILD_VERSION"){Some(v)=>v,None=>env!("CARGO_PKG_VERSION")};

#[derive(Serialize)]
struct Initial { config: Config, startup: bool, version: &'static str, load_error:Option<String> }
#[derive(Deserialize,Serialize)]
struct Progress { percent:u8,stage:String,message:String }
#[derive(Default)]
struct UpdateState(AtomicBool);
struct ReleaseLock<'a>(&'a AtomicBool);
impl Drop for ReleaseLock<'_>{fn drop(&mut self){self.0.store(false,Ordering::Release)}}

#[tauri::command]
fn load_settings()->Initial{
    let path=Config::base_dir().join("config.ini");
    let (config,load_error)=if !path.exists(){(Config::default(),None)}else{
        match Config::load(&path){Ok(c)=>(c,None),Err(e)=>(Config::default(),Some(e))}
    };
    Initial{config,startup:startup_checked(),version:VERSION,load_error}
}

#[tauri::command]
async fn list_printers()->Reply<Vec<String>>{
    tauri::async_runtime::spawn_blocking(installed_printers).await.map_err(|e|e.to_string())
}

#[tauri::command]
fn browse_path(kind:String)->Reply<Option<String>>{
    if !matches!(kind.as_str(),"xlsx"|"folder"|"exe"){return Err("Loại đường dẫn không hỗ trợ".into())}
    Ok(pick_file(&kind))
}

fn validate_settings(c:&Config)->Reply<()>{
    c.check()?;
    if [&c.api_base_url,&c.agent_token,&c.printer_name,&c.printer_display_name,&c.template_path,&c.pdf_output_path,&c.pdf_printer_exe]
        .into_iter().any(|s|s.contains(['\r','\n','\0'])){return Err("Dữ liệu có ký tự không hợp lệ".into())}
    if !c.template_path.to_ascii_lowercase().ends_with(".xlsx"){return Err("Mẫu phải là file .xlsx".into())}
    if !c.pdf_output_path.is_empty()&&!std::path::Path::new(&c.pdf_output_path).is_absolute(){return Err("Thư mục PDF phải là đường dẫn tuyệt đối".into())}
    if matches!(c.print_mode.as_str(),"pdfprint"|"printer")&&!c.pdf_printer_exe.to_ascii_lowercase().ends_with(".exe"){return Err("Bộ in PDF cần file .exe".into())}
    Ok(())
}

#[tauri::command]
fn store_settings(config:Config,launch_at_login:bool)->Reply<()>{
    validate_settings(&config)?;
    config.save(&Config::base_dir().join("config.ini"))?;
    startup(launch_at_login).map_err(|e|format!("Đã lưu config.ini, nhưng không lưu được cài đặt Windows: {e}"))
}

#[tauri::command]
async fn check_connection(url:String,token:String)->Reply<String>{
    tauri::async_runtime::spawn_blocking(move ||test_connection(&url,&token)).await.map_err(|e|e.to_string())?
}

#[tauri::command]
fn update_progress()->Option<Progress>{
    let text=std::fs::read_to_string(Config::base_dir().join("rust-update-progress.json")).ok()?;
    serde_json::from_str(&text).ok()
}

#[tauri::command]
async fn start_update(state:tauri::State<'_,UpdateState>)->Reply<&'static str>{
    if state.0.swap(true,Ordering::AcqRel){return Ok("busy")}
    let _lock=ReleaseLock(&state.0);
    tauri::async_runtime::spawn_blocking(||{
        use std::{os::windows::process::CommandExt,process::{Command,Stdio}};
        let base=Config::base_dir();
        let pid=std::fs::read_to_string(base.join("rust-settings-tray.pid")).ok()
            .and_then(|s|s.trim().parse::<u32>().ok()).filter(|n|*n>0)
            .ok_or("Hãy mở Print Agent trên khay hệ thống trước khi cập nhật.")?;
        let code=Command::new(base.join("Print-Agent.exe"))
            .arg("--manual-settings-update").arg("--tray-pid").arg(pid.to_string())
            .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
            .status().map_err(|e|format!("Không mở được trình cập nhật: {e}"))?;
        match code.code(){
            Some(0)=>Ok("up-to-date"),
            Some(10)=>Ok("staged"),
            Some(11)=>Ok("busy"),
            _=>Err(update_progress().filter(|p|p.stage=="error").map(|p|p.message).unwrap_or_else(||"Kiểm tra cập nhật thất bại.".into())),
        }
    }).await.map_err(|e|e.to_string())?
}

#[tauri::command]
fn close_settings(window:tauri::WebviewWindow)->Reply<()>{
    if window.label()!="settings"{return Err("Cửa sổ không hợp lệ".into())}
    window.close().map_err(|e|e.to_string())
}

#[tauri::command]
fn settings_ready(){
    if std::env::args_os().any(|arg|arg=="--tauri-smoke-test"){std::process::exit(0)}
}

pub fn run()->tauri::Result<()>{
    tauri::Builder::default().manage(UpdateState::default())
        .invoke_handler(tauri::generate_handler![load_settings,list_printers,browse_path,store_settings,check_connection,update_progress,start_update,close_settings,settings_ready])
        .run(tauri::generate_context!())
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]
    fn settings_config_keeps_legacy_ini_compatible(){
        let c=Config{printer_name:"複合機".into(),print_mode:"printer".into(),auto_update_enabled:false,..Config::default()};
        validate_settings(&c).unwrap();
        let path=std::env::temp_dir().join(format!("print-tauri-{}.ini",uuid::Uuid::new_v4()));
        c.save(&path).unwrap();
        let restored=Config::load(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(restored.printer_name,c.printer_name);
        assert_eq!(restored.print_mode,c.print_mode);
        assert!(!restored.auto_update_enabled);
        assert!(validate_settings(&Config{agent_token:"x\nPrinterName=override".into(),..c}).is_err());
    }
}
