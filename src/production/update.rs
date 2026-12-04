#[cfg(windows)]
pub mod app {
    use std::{fs, io::Read, path::{Path,PathBuf},process::{Command,Stdio},thread,time::Duration};
    use serde_json::Value;
    use sha2::{Digest,Sha256};

    const REPO: &str="https://api.github.com/repos/maedandori/fujifilm-print/releases/latest";
    const FILES: [&str;2] = ["Print-Agent.exe", "Print-Settings.exe"];
    fn log(s:&str){let path=std::env::current_exe().unwrap().parent().unwrap().join("rust-update.log");
        use std::io::Write;if let Ok(mut f)=fs::OpenOptions::new().create(true).append(true).open(path){let _=writeln!(f,"{s}");}}
    // Trang Settings đọc trạng thái tại thư mục ứng dụng. Phần trăm tải là byte thực nhận.
    fn progress(percent:u8,stage:&str,message:&str){
        let Ok(dir)=executable_dir() else{return};
        let status=serde_json::json!({"percent":percent.min(100),"stage":stage,"message":message});
        let tmp=dir.join("rust-update-progress.json.tmp");
        let dest=dir.join("rust-update-progress.json");
        if fs::write(&tmp,status.to_string()).is_ok(){
            // Windows không rename đè file có sẵn.
            if dest.exists(){let _=fs::remove_file(&dest);}
            let _=fs::rename(&tmp,&dest);
        }
    }
    fn parse_version(s:&str)->Option<Vec<u64>>{
        let v=s.strip_prefix("fp").or_else(||s.strip_prefix("rust-v")).unwrap_or(s);
        let parts=v.split('.').map(|s|s.parse::<u64>().ok()).collect::<Option<Vec<_>>>()?;
        (parts.len()==3).then_some(parts)
    }
    fn executable_dir()->Result<PathBuf,String>{Ok(std::env::current_exe().map_err(|e|e.to_string())?.parent().ok_or("Thiếu thư mục EXE")?.to_path_buf())}
    fn fetch(url:&str,max:usize,show_download:bool)->Result<Vec<u8>,String>{
        if !url.starts_with("https://github.com/maedandori/fujifilm-print/releases/download/")&&!url.starts_with("https://api.github.com/repos/maedandori/fujifilm-print/releases/"){
            return Err("URL cập nhật không thuộc repo Rust".into())
        }
        let request=ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).build()
            .get(url).set("User-Agent","Fujifilm-Rust-Updater").set("Accept","application/octet-stream");
        let res=request.call().map_err(|e|e.to_string())?;
        read_response(res,max,show_download)
    }
    fn read_response(res:ureq::Response,max:usize,show_download:bool)->Result<Vec<u8>,String>{
        let expected=res.header("Content-Length").and_then(|v|v.parse::<usize>().ok()).filter(|v|*v>0);
        let mut input=res.into_reader();let mut data=Vec::new();let mut block=[0u8;65536];
        let mut last_pct=0u8;
        loop {
            let n=input.read(&mut block).map_err(|e|e.to_string())?;
            if n==0{break}
            if data.len().saturating_add(n)>max{return Err("Gói cập nhật quá lớn".into())}
            data.extend_from_slice(&block[..n]);
            if show_download {
                if let Some(total)=expected {
                    let pct=(15+((data.len().min(total) as u64*55)/(total as u64)) as u8).min(70);
                    if pct>last_pct {
                        last_pct=pct;
                        progress(pct,"downloading",&format!("Đang tải gói cập nhật: {} / {} KB",data.len()/1024,total/1024));
                    }
                } else {
                    progress(15,"downloading",&format!("Đang tải gói cập nhật: {} KB (máy chủ chưa cung cấp tổng dung lượng)",data.len()/1024));
                }
            }
        }
        Ok(data)
    }
    // The private GitHub token remains on Machine-Control. Only AgentToken
    // is sent to the configured Worker, never to GitHub or a redirect.
    struct ProxyRelease {
        base:String, token:String, version:String, sha256:String, size:usize
    }
    fn proxy_base(raw:&str)->Result<String,String>{
        let u=url::Url::parse(raw.trim()).map_err(|_|"ApiBaseUrl không hợp lệ")?;
        let local=matches!(u.host_str(),Some("localhost"|"127.0.0.1"|"[::1]"));
        if !(u.scheme()=="https"||(u.scheme()=="http"&&local))||u.host_str().is_none()||
            !u.username().is_empty()||u.password().is_some()||u.query().is_some()||u.fragment().is_some(){
            return Err("ApiBaseUrl phải dùng HTTPS và không chứa thông tin đăng nhập".into())
        }
        Ok(u.as_str().trim_end_matches('/').to_owned())
    }
    fn parse_proxy_manifest(v:&Value)->Result<(String,String,usize),String>{
        let version=v["version"].as_str().ok_or("Thiếu version Rust")?;
        if version.split('.').count()!=3||!version.split('.').all(|p|!p.is_empty()&&p.bytes().all(|b|b.is_ascii_digit()))||parse_version(version).is_none(){
            return Err("Version Rust không hợp lệ".into())
        }
        let hash=v["sha256"].as_str().ok_or("Thiếu SHA256 Rust")?;
        if hash.len()!=64||!hash.bytes().all(|b|b.is_ascii_hexdigit()){return Err("SHA256 Rust không hợp lệ".into())}
        let size=v["size"].as_u64().filter(|n|(1024..=120*1024*1024).contains(n)).ok_or("Kích thước gói Rust không hợp lệ")? as usize;
        Ok((version.into(),hash.to_ascii_lowercase(),size))
    }
    fn proxy_request(base:&str,token:&str,path:&str)->ureq::Request{
        ureq::AgentBuilder::new().timeout(Duration::from_secs(120)).redirects(0).build()
            .get(&format!("{base}/api/print-agent/rust-update/{path}"))
            .set("Authorization",&format!("Bearer {token}"))
            .set("User-Agent","Fujifilm-Rust-Updater")
    }
    fn proxy_manifest(dir:&Path)->Result<Option<ProxyRelease>,String>{
        let config_path=dir.join("config.ini");
        if !config_path.is_file(){return Ok(None)}
        let config=crate::production::Config::load(&config_path)?;
        if config.api_base_url.trim().is_empty()||config.agent_token.is_empty(){return Ok(None)}
        let base=proxy_base(&config.api_base_url)?;
        let res=match proxy_request(&base,&config.agent_token,"latest").call(){
            Ok(r) if r.status()==200=>r,
            Err(ureq::Error::Status(404,_))=>return Ok(None), // old Worker; public repo only
            _=>return Err("Không đọc được bản Rust từ Machine-Control (kiểm tra token/quyền repo)".into()),
        };
        let body=read_response(res,8192,false)?;
        let value:Value=serde_json::from_slice(&body).map_err(|_|"Manifest Rust từ Worker không hợp lệ")?;
        let (version,sha256,size)=parse_proxy_manifest(&value)?;
        Ok(Some(ProxyRelease{base,token:config.agent_token,version,sha256,size}))
    }
    fn proxy_package(r:&ProxyRelease)->Result<Vec<u8>,String>{
        let path=format!("package?version={}",r.version);
        let res=proxy_request(&r.base,&r.token,&path).call().map_err(|_|"Không tải được gói Rust từ Machine-Control")?;
        if res.status()!=200{return Err("Worker trả trạng thái tải không hợp lệ".into())}
        let bytes=read_response(res,r.size,true)?;
        if bytes.len()!=r.size||format!("{:x}",Sha256::digest(&bytes))!=r.sha256{
            return Err("Kích thước hoặc SHA256 gói Rust không khớp".into())
        }
        Ok(bytes)
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        #[test] fn proxy_rejects_credentials_and_unsafe_transport(){
            assert!(proxy_base("https://worker.example").is_ok());
            assert!(proxy_base("http://127.0.0.1:8000").is_ok());
            for bad in ["http://worker.example","https://name:pass@worker.example","https://worker.example/?token=x","https://worker.example/#x"]{assert!(proxy_base(bad).is_err())}
        }
        #[test] fn concurrent_update_locks_fail_closed_and_recover(){
            let dir=std::env::temp_dir().join(format!("fujifilm-lock-test-{}",uuid::Uuid::new_v4()));
            fs::create_dir(&dir).unwrap();
            let p=update_locks(&dir).unwrap();
            assert!(update_locks(&dir).is_err());
            let i=exclusive_lock(&dir,"rust-update-install.lock").unwrap();
            drop(p);
            assert!(update_locks(&dir).is_err());
            drop(i);
            assert!(update_locks(&dir).is_ok());
            fs::remove_dir_all(dir).unwrap();
        }
        #[test] fn proxy_manifest_is_rust_version_and_bounded(){
            let mut v=serde_json::json!({"version":"0.5.95","sha256":"a".repeat(64),"size":2048});
            assert!(parse_proxy_manifest(&v).is_ok());
            v["version"]=serde_json::json!("rust-v0.5.95");assert!(parse_proxy_manifest(&v).is_err());
            v["version"]=serde_json::json!("0.5.95");v["size"]=serde_json::json!(999999999);assert!(parse_proxy_manifest(&v).is_err());
        }
    }
    fn process_running(image:&str)->bool{
        let filter=format!("IMAGENAME eq {image}");
        let result=Command::new("tasklist.exe").args(["/FI",&filter,"/FO","CSV","/NH"]).creation_flags(0x08000000).stdin(Stdio::null()).output();
        result.ok().is_some_and(|o|String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&image.to_ascii_lowercase()))
    }
    fn parent_running(pid:u32)->bool{
        let filter=format!("PID eq {pid}");
        Command::new("tasklist.exe").args(["/FI",&filter,"/FO","CSV","/NH"]).creation_flags(0x08000000).stdin(Stdio::null()).output()
          .ok().is_some_and(|o|String::from_utf8_lossy(&o.stdout).contains(&format!(",\"{pid}\",")))
    }
    // Keep lock files, not stale PID/flag state: Windows releases the
    // exclusive handle even when its process crashes. Never unlink the files.
    fn exclusive_lock(dir:&Path,name:&str)->Result<fs::File,String>{
        use std::os::windows::fs::OpenOptionsExt;
        fs::OpenOptions::new().read(true).write(true).create(true).share_mode(0)
            .open(dir.join(name)).map_err(|_|"Rust update lock unavailable".to_string())
    }
    fn update_locks(dir:&Path)->Result<fs::File,String>{
        let prepare=exclusive_lock(dir,"rust-update-prepare.lock")?;
        let installer=exclusive_lock(dir,"rust-update-install.lock")?;
        drop(installer);
        Ok(prepare)
    }
    pub fn check(tray_pid:u32)->Result<bool,String>{
        // Chỉ yêu cầu dừng Core nếu đã xác minh có bản cập nhật mới.
        let dir=executable_dir()?;
        let _prepare=match update_locks(&dir){Ok(lock)=>lock,Err(_)=>return Ok(false)};
        if tray_pid==0||!parent_running(tray_pid){return Err("Print Agent tray is not running".into())}
        progress(5,"checking","Đang kiểm tra phiên bản Rust mới nhất...");
        let current=parse_version(option_env!("FUJIFILM_BUILD_VERSION").unwrap_or("0.0.0")).ok_or("Phiên bản hiện tại sai")?;
        let (tag,bytes)=if let Some(release)=proxy_manifest(&dir)?{
            let tag=format!("rust-v{}",release.version);
            let latest=parse_version(&release.version).ok_or("Version Rust không hợp lệ")?;
            if latest<=current{
                progress(100,"up-to-date",&format!("Đã là phiên bản mới nhất: {tag}"));
                return Ok(false)
            }
            progress(15,"downloading","Đang tải gói Rust qua Machine-Control...");
            let bytes=proxy_package(&release)?;
            progress(75,"verifying","Đã xác minh SHA-256 gói Rust");
            (tag,bytes)
        }else{
        let raw=ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).build()
            .get(REPO).set("User-Agent","Fujifilm-Rust-Updater")
            .call().map_err(|e|e.to_string())?
            .into_string().map_err(|e|e.to_string())?;
        let meta:Value=serde_json::from_str(&raw).map_err(|e|e.to_string())?;
        let tag=meta["tag_name"].as_str().ok_or("Thiếu version GitHub Release")?;
        let latest=parse_version(tag).ok_or("Phiên bản release Rust không hợp lệ")?;
        if latest<=current {
            progress(100,"up-to-date",&format!("Đã là phiên bản mới nhất: {tag}"));
            log(&format!("Cap nhat: dang la ban moi nhat ({}); chi cap nhat khi phat hien ban cao hon",tag));
            return Ok(false)
        }
        progress(10,"found",&format!("Đã tìm thấy {tag}; chuẩn bị tải gói cập nhật"));
        log(&format!("Tim thay phien ban moi {tag}; bat dau tai va xac minh SHA-256"));
        let assets=meta["assets"].as_array().ok_or("GitHub Release chưa có assets")?;
        let get_asset=|name:&str|->Result<String,String>{
            let asset=assets.iter().find(|a|a["name"]==name).ok_or(format!("Release thiếu {name}"))?;
            let url=asset["browser_download_url"].as_str().ok_or(format!("URL {name} không hợp lệ"))?;
            if !url.starts_with(&format!("https://github.com/maedandori/fujifilm-print/releases/download/{tag}/")) {
                return Err("Link asset sai repo hoặc sai tag".into())
            }
            Ok(url.to_string())
        };
        let sum_url=get_asset("fujifilm-rust-update.sha256")?;
        let zip_url=get_asset("fujifilm-rust-update.zip")?;
        let hash_text=String::from_utf8(fetch(&sum_url,1024,false)?).map_err(|e|e.to_string())?;
        let expected=hash_text.split_whitespace().next().ok_or("Thiếu SHA256")?;
        if expected.len()!=64||!expected.bytes().all(|b|b.is_ascii_hexdigit()){return Err("SHA256 không hợp lệ".into())}
        progress(15,"downloading","Đang tải gói cập nhật...");
        let bytes=fetch(&zip_url,120*1024*1024,true)?;
        progress(75,"verifying","Đã tải xong; đang xác minh SHA-256...");
        if format!("{:x}",Sha256::digest(&bytes))!=expected.to_ascii_lowercase(){return Err("SHA256 gói cập nhật không khớp".into())}
            (tag.to_owned(),bytes)
        };
        // Không ghi file chương trình trước khi xác minh toàn bộ.
        progress(85,"preparing","Đang giải nén và chuẩn bị hai EXE...");
        let folder=std::env::temp_dir().join(format!("fujifilm-rust-{}",uuid::Uuid::new_v4()));
        fs::create_dir_all(&folder).map_err(|e|e.to_string())?;
        let result=(||->Result<(),String>{
            let mut archive=zip::ZipArchive::new(std::io::Cursor::new(&bytes)).map_err(|e|e.to_string())?;
            if archive.len()!=FILES.len(){return Err("Số file trong ZIP không hợp lệ".into())}
            for i in 0..archive.len(){
                let mut entry=archive.by_index(i).map_err(|e|e.to_string())?;
                let name=entry.name().replace('\\',"/");
                if !FILES.contains(&name.as_str())||entry.size()>60*1024*1024{return Err(format!("File không hợp lệ trong ZIP: {name}"))}
                let out=folder.join(&name);
                if let Some(parent)=out.parent(){fs::create_dir_all(parent).map_err(|e|e.to_string())?;}
                let mut f=fs::File::create(out).map_err(|e|e.to_string())?;
                std::io::copy(&mut entry,&mut f).map_err(|e|e.to_string())?;
            }
            for file in FILES{if !folder.join(file).is_file(){return Err(format!("Thiếu file {file}"))}}
            let script=folder.join("install-rust-update.ps1");
            // Windows PowerShell 5.1: UTF-8 BOM de khong loi chuoi Unicode trong installer.
            let mut psbytes=vec![0xEF,0xBB,0xBF];
            psbytes.extend_from_slice(include_str!("../../scripts/install-rust-update.ps1").as_bytes());
            fs::write(&script,psbytes).map_err(|e|format!("Không thể tạo installer: {e}"))?;
            // The installer owns the drain only after full package validation.
            // A malformed archive or failed staging must never stop the print Core.
            // Tiến trình updater thoát trước khi PowerShell thay EXE.
            progress(90,"installing","Sẵn sàng cài đặt; nếu Settings đang mở, hãy đóng cửa sổ để hoàn tất");
            log(&format!("Da xac minh ZIP va SHA-256 ban {tag}; installer se cho job hien tai hoan tat"));
            let mut child=Command::new("powershell.exe").args(["-NoProfile","-NonInteractive","-ExecutionPolicy","Bypass","-WindowStyle","Hidden","-File"])
                .arg(script).arg("-Stage").arg(&folder).arg("-Target").arg(&dir)
                .arg("-TrayPid").arg(tray_pid.to_string()).arg("-UpdaterPid").arg(std::process::id().to_string())
                .creation_flags(0x08000000).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
                .spawn().map_err(|e|e.to_string())?;
            // The installer must hold its exclusive lock before we release
            // preparation. It cannot drain until our process has exited AND
            // we have committed the unique staging directory handoff.
            let ready=folder.join("installer-ready");
            let commit=folder.join("installer-commit");
            let mut accepted=false;
            for _ in 0..100 {
                if ready.is_file(){accepted=true;break}
                if child.try_wait().map_err(|e|e.to_string())?.is_some(){break}
                thread::sleep(Duration::from_millis(100));
            }
            if !accepted || fs::write(&commit,b"ready").is_err(){
                let _=child.kill();let _=child.wait();
                return Err("Rust installer lock handoff failed".into())
            }
            log(&format!("Đã kiểm tra SHA-256. Chuẩn bị cập nhật Rust từ {:?} lên {tag}",current));
            Ok(())
        })();
        if result.is_err(){let _=fs::remove_dir_all(folder);}
        result.map(|_|true)
    }
    use std::os::windows::process::CommandExt;
    pub fn main(){
        let args:Vec<String>=std::env::args().collect();
        let mut pid=0u32;
        if let Some(i)=args.iter().position(|x|x=="--tray-pid"){pid=args.get(i+1).and_then(|x|x.parse().ok()).unwrap_or(0);}
        let watch=args.iter().any(|x|x=="--watch");
        loop{
            if watch && pid!=0&&!parent_running(pid){break}
            match check(pid){
                Ok(true)=>break,Ok(false)=>(),
                Err(e)=>{
                    progress(0,"error",&format!("Cập nhật thất bại: {e}"));
                    log(&format!("Kiểm tra update lỗi: {e}"));
                }
            }
            if !watch{break}
            // Kiem tra moi 5 phut, khong can bam thu cong. Neu co ban moi thi cap nhat ngay khi ranh.
            for _ in 0..30{thread::sleep(Duration::from_secs(10));if pid!=0&&!parent_running(pid){return}}
        }
    }
}

