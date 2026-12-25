pub mod status;
pub mod socket;
pub mod engine;
pub mod housekeeping;
pub mod native_pdf_layout;
pub mod native_pdf;
use serde::{Deserialize,Serialize};
use std::{collections::BTreeMap,fs,path::{Path,PathBuf}};

#[derive(Debug,Clone)]
pub struct Config {
 pub api_base_url:String,pub agent_token:String,pub printer_name:String,pub printer_display_name:String,
 pub template_path:String,pub pdf_output_path:String,pub pdf_printer_exe:String,pub print_mode:String,
 pub poll_seconds:u64,pub max_pdf_pages:usize,pub auto_update_enabled:bool,
 pub pdf_engine:String,pub pdf_template_path:String,pub pdf_mapping_path:String
}
impl Default for Config {fn default()->Self {Self{api_base_url:String::new(),agent_token:String::new(),printer_name:String::new(),printer_display_name:String::new(),
 template_path:"template.xlsx".into(),pdf_output_path:String::new(),pdf_printer_exe:"SumatraPDF.exe".into(),print_mode:"pdfprint".into(),
 poll_seconds:3,max_pdf_pages:96,auto_update_enabled:true,
 pdf_engine:"excel".into(),pdf_template_path:String::new(),pdf_mapping_path:String::new()}}}
impl Config {
 pub fn load(path:&Path)->Result<Self,String> {
  let s=fs::read_to_string(path).map_err(|e|format!("Không đọc được config.ini: {e}"))?;
  let mut map=BTreeMap::new();
  for line in s.lines(){let line=line.trim();if line.is_empty()||line.starts_with([';','#','[']){continue}
   if let Some((k,v))=line.split_once('='){map.insert(k.trim().to_ascii_lowercase(),v.trim().to_string());}}
  let get=|k:&str|map.get(&k.to_ascii_lowercase()).cloned();
  let mut c=Self::default();
  c.api_base_url=get("ApiBaseUrl").unwrap_or_default();c.agent_token=get("AgentToken").unwrap_or_default();
  c.printer_name=get("PrinterName").unwrap_or_default();c.printer_display_name=get("PrinterDisplayName").unwrap_or_default();
  c.template_path=get("TemplatePath").unwrap_or(c.template_path);c.pdf_output_path=get("PdfOutputPath").unwrap_or_default();
  c.pdf_printer_exe=get("PdfPrinterExe").unwrap_or(c.pdf_printer_exe);c.print_mode=get("PrintMode").unwrap_or(c.print_mode);
  c.poll_seconds=get("PollSeconds").unwrap_or("3".into()).parse().map_err(|_|"PollSeconds không hợp lệ")?;
  c.max_pdf_pages=get("MaxPdfPages").unwrap_or("96".into()).parse().map_err(|_|"MaxPdfPages không hợp lệ")?;
  c.auto_update_enabled=get("AutoUpdateEnabled").as_deref()!=Some("0");
  c.pdf_engine=get("PdfEngine").unwrap_or(c.pdf_engine);
  c.pdf_template_path=get("PdfTemplatePath").unwrap_or_default();c.pdf_mapping_path=get("PdfMappingPath").unwrap_or_default();
  c.check()?;Ok(c)
 }
 pub fn check(&self)->Result<(),String>{
  if !(2..=300).contains(&self.poll_seconds){return Err("PollSeconds phải trong 2..300".into())}
  if !(1..=100).contains(&self.max_pdf_pages){return Err("MaxPdfPages phải trong 1..100".into())}
  if !matches!(self.print_mode.as_str(),"pdf"|"pdfprint"|"printer"){return Err("PrintMode không hợp lệ".into())}
  if !matches!(self.pdf_engine.as_str(),"excel"|"native"){return Err("PDF生成方式が無効です (excel/native)".into())}
  if self.pdf_engine=="excel"&&self.template_path.is_empty(){return Err("TemplatePath trống".into())}
  if self.pdf_engine=="native"&&(self.pdf_template_path.is_empty()||self.pdf_mapping_path.is_empty()){return Err("PDF原紙とマッピングが必要です".into())}
  if self.pdf_template_path.contains(['\r','\n'])||self.pdf_mapping_path.contains(['\r','\n']){return Err("PDF設定に改行は使用できません".into())}
  Ok(())
 }
 pub fn save(&self,path:&Path)->Result<(),String>{
  self.check()?;
  let content=format!("[PrintAgent]\nApiBaseUrl={}\nAgentToken={}\nPrinterName={}\nPrinterDisplayName={}\nTemplatePath={}\nPollSeconds={}\nMaxPdfPages={}\nPrintMode={}\nPdfOutputPath={}\nPdfPrinterExe={}\nAutoUpdateEnabled={}\nPdfEngine={}\nPdfTemplatePath={}\nPdfMappingPath={}\n",self.api_base_url,self.agent_token,self.printer_name,self.printer_display_name,self.template_path,self.poll_seconds,self.max_pdf_pages,self.print_mode,self.pdf_output_path,self.pdf_printer_exe,if self.auto_update_enabled{"1"}else{"0"},self.pdf_engine,self.pdf_template_path,self.pdf_mapping_path);
  if content.contains('\r'){return Err("Dữ liệu có ký tự xuống dòng không hợp lệ".into())}
  let tmp=path.with_extension("ini.tmp");fs::write(&tmp,content).map_err(|e|e.to_string())?;
  if path.exists(){let bak=path.with_extension("ini.bak");fs::copy(path,bak).map_err(|e|e.to_string())?;}
  // Windows không cho rename ghi đè file có sẵn: thực hiện thay thế bằng backup, rollback khi lỗi.
  if path.exists(){fs::remove_file(path).map_err(|e|format!("Không thể thay config.ini: {e}"))?;}
  match fs::rename(&tmp,path){Ok(())=>Ok(()),Err(e)=>{
   let backup=path.with_extension("ini.bak");if !path.exists()&&backup.exists(){let _=fs::copy(backup,path);}
   Err(format!("Không thay được config.ini: {e}"))
  }}
 }
 pub fn base_dir()->PathBuf{std::env::current_exe().ok().and_then(|p|p.parent().map(Path::to_path_buf)).unwrap_or_else(||PathBuf::from("."))}
 pub fn path(&self,s:&str)->PathBuf{let p=PathBuf::from(s);if p.is_absolute(){p}else{Self::base_dir().join(p)}}
 pub fn snapshot(&self)->serde_json::Value{serde_json::json!({"PrinterName":self.printer_name,"PrinterDisplayName":self.printer_display_name,"TemplatePath":self.template_path,"PrintMode":if self.print_mode=="printer"{"pdfprint"}else{&self.print_mode},"PdfOutputPath":self.pdf_output_path,"PdfPrinterExe":self.pdf_printer_exe,"PollSeconds":self.poll_seconds,"MaxPdfPages":self.max_pdf_pages,"AutoUpdateEnabled":self.auto_update_enabled})}
}
#[derive(Debug,Clone,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Card {#[serde(default)]pub name:String,#[serde(default)]pub color:String,#[serde(default)]pub quantity:String,#[serde(default)]pub is_final:bool}
#[derive(Debug,Clone,Deserialize,Serialize)]
#[serde(rename_all="camelCase")]
pub struct Job {
 pub job_id:String,#[serde(default="one")]pub copies:usize,#[serde(default)]pub cards:Vec<Card>,
 #[serde(default="one")]pub start_number:usize,#[serde(default)]pub cells:BTreeMap<String,Option<String>>
}
fn one()->usize{1}
impl Job{
 pub fn parse(s:&str)->Result<Self,String>{let j:Self=serde_json::from_str(s).map_err(|e|e.to_string())?;j.check()?;Ok(j)}
 pub fn check(&self)->Result<(),String>{
  if self.job_id.trim().is_empty()||self.job_id.len()>128||!(1..=100).contains(&self.copies)||self.cards.len()>800||self.cells.len()>100||!(1..=1000000).contains(&self.start_number){return Err("JobId, copies, cards, cells hoặc startNumber không hợp lệ".into())}
  for (k,v) in &self.cells{let addr=k.rsplit('!').next().unwrap_or(k).trim_start_matches('$').replace('$',"");if addr.is_empty()||addr.len()>12||!addr.chars().all(|c|c.is_ascii_alphanumeric())||v.as_ref().is_some_and(|s|s.len()>1000){return Err(format!("Ô không hợp lệ: {k}"));}}
  Ok(())
 }
 pub fn part(&self,offset:usize,count:usize,copy:usize)->Self{let mut j=self.clone();j.job_id=format!("{}_part_{}_copy_{}",self.job_id,offset/count.max(1)+1,copy+1);j.copies=1;
 // Numbering is supplied separately by the full-job planner, not reset
 // by each PDF chunk. Keep the original startNumber in the local payload.
 j.cards=self.cards.iter().skip(offset).take(count).cloned().collect();
 // Move only the marker to the highest label in the entire print job.
 let has_final=self.cards.iter().any(|card|card.is_final);
 let final_number=self.start_number.saturating_add(self.cards.len().saturating_mul(self.copies)).saturating_sub(1);
 for (card,number) in j.cards.iter_mut().zip(self.label_numbers_for_part(offset,count,copy)){
  card.is_final=has_final&&number==final_number;
 }
 j}
 // Traverse the printed stack by slot, then by physical sheet. Compact
 // numbering excludes empty cells on the final partial sheet of each copy.
 pub fn label_numbers_for_part(&self,offset:usize,count:usize,copy:usize)->Vec<usize>{
  let n=self.cards.len();
  let full=n/8;
  let tail=n%8;
  (offset..offset.saturating_add(count).min(n)).map(|index|{
   let slot=index%8;
   let page=index/8;
   let per_slot=full+usize::from(slot<tail);
   self.start_number+self.copies*(slot*full+slot.min(tail))+copy*per_slot+page
  }).collect()
 }
}
pub fn agent_id()->Result<String,String>{let p=Config::base_dir().join("agent-id.txt");if p.exists(){let s=fs::read_to_string(&p).map_err(|e|e.to_string())?;let t=s.trim();if uuid::Uuid::parse_str(t).is_ok(){return Ok(t.into())}return Err("agent-id.txt không hợp lệ; không tự thay mã thiết bị".into())}let id=uuid::Uuid::new_v4().to_string();fs::write(&p,&id).map_err(|e|e.to_string())?;Ok(id)}
const AGENT_LOG_LIMIT:u64=1024*1024;
const AGENT_LOG_BACKUPS:usize=3;
fn log_backup(path:&Path,n:usize)->PathBuf{
 let mut name=path.as_os_str().to_os_string();name.push(format!(".{n}"));PathBuf::from(name)
}
#[cfg(windows)]
fn acquire_log_lock(path:&Path)->std::io::Result<fs::File>{
 use std::os::windows::fs::OpenOptionsExt;
 use std::time::Duration;
 let mut last=None;
 for _ in 0..10{
  match fs::OpenOptions::new().read(true).write(true).create(true).share_mode(0).open(path){
   Ok(file)=>return Ok(file),
   Err(e) if e.raw_os_error()==Some(32)||e.raw_os_error()==Some(33)=>{last=Some(e);std::thread::sleep(Duration::from_millis(5));},
   Err(e)=>return Err(e)
  }
 }
 Err(last.unwrap_or_else(||std::io::Error::new(std::io::ErrorKind::WouldBlock,"Log lock busy")))
}
fn remove_log_if_exists(path:&Path)->std::io::Result<()>{
 match fs::remove_file(path){Ok(())=>Ok(()),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(e)=>Err(e)}
}
fn move_log_if_exists(from:&Path,to:&Path)->std::io::Result<()>{
 match fs::symlink_metadata(from){Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>fs::rename(from,to),Ok(_)=>Err(std::io::Error::new(std::io::ErrorKind::InvalidData,"Log backup is not a file")),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>Ok(()),Err(e)=>Err(e)}
}
pub(crate) fn append_agent_log(path:&Path,line:&str,limit:u64,backups:usize)->std::io::Result<()>{
 use std::io::Write;
 // Core, tray, Settings and socket threads may log concurrently. On Windows
 // hold an exclusive file handle for the entire metadata/rotation/append
 // transaction. Never delete the lock file; Windows releases a crashed owner.
 #[cfg(windows)]
 let _lock={
  let mut name=path.as_os_str().to_os_string();name.push(".lock");
  acquire_log_lock(Path::new(&name))?
 };
 #[cfg(not(windows))]
 let _lock={
  static LOCK:std::sync::Mutex<()>=std::sync::Mutex::new(());
  LOCK.lock().map_err(|_|std::io::Error::new(std::io::ErrorKind::Other,"Log lock poisoned"))?
 };
 if limit<64||backups==0{return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput,"Invalid rotation limits"))}
 // Expire only the exact numbered archives, not the active log.
 for n in 1..=backups{
  let p=log_backup(path,n);
  if fs::symlink_metadata(&p).is_ok_and(|m|m.is_file()&&!m.file_type().is_symlink()&&m.modified().ok().and_then(|t|std::time::SystemTime::now().duration_since(t).ok()).is_some_and(|d|d>=std::time::Duration::from_secs(7*86400))){let _=fs::remove_file(p);}
 }
 // Bound individual messages without breaking UTF-8.
 let bounded=if line.len() as u64>limit{
  let suffix=" ... [truncated]\n";
  let mut end=limit as usize-suffix.len();
  while !line.is_char_boundary(end){end-=1;}
  format!("{}{}", &line[..end],suffix)
 }else{line.to_owned()};
 let size=match fs::symlink_metadata(path){Ok(m) if m.is_file()&&!m.file_type().is_symlink()=>m.len(),Ok(_)=>return Err(std::io::Error::new(std::io::ErrorKind::InvalidData,"Not a regular log")),Err(e) if e.kind()==std::io::ErrorKind::NotFound=>0,Err(e)=>return Err(e)};
 if size>0&&size.saturating_add(bounded.len() as u64)>limit{
  // Rename only exact owned log names. If a viewer locks a file, do not
  // append past the limit or delete the current log to force rotation.
  remove_log_if_exists(&log_backup(path,backups))?;
  for n in (1..backups).rev(){move_log_if_exists(&log_backup(path,n),&log_backup(path,n+1))?;}
  move_log_if_exists(path,&log_backup(path,1))?;
 }
 let mut f=fs::OpenOptions::new().create(true).append(true).open(path)?;
 f.write_all(bounded.as_bytes())
}
pub fn log(message:&str){
 use chrono::{FixedOffset,Utc};
 // Ghi thời gian Nhật Bản (UTC+09:00) nhất quán, kể cả khi máy Windows đổi múi giờ.
 let jst=FixedOffset::east_opt(9*3600).expect("JST offset hợp lệ");
 let timestamp=Utc::now().with_timezone(&jst).format("%Y-%m-%d %H:%M:%S%.3f JST").to_string();
 let line=format!("[{timestamp}] {message}\n");
 let p=Config::base_dir().join("print-agent-rust.log");
 if let Err(e)=append_agent_log(&p,&line,AGENT_LOG_LIMIT,AGENT_LOG_BACKUPS){eprintln!("Print Agent log unavailable: {e}");}
 println!("[{timestamp}] {message}");
}
#[cfg(test)]mod tests{
use super::*;
#[test]fn parse_source_sample(){let j=Job::parse(include_str!("../../sample-job.json")).unwrap();assert!(j.cards.len()>0);}
#[test]fn default_settings(){assert!(Config::default().check().is_ok());}
#[test]fn ten_sheets_number_every_slot_in_cut_stack_order(){
 let mut job=Job::parse(include_str!("../../sample-job.json")).unwrap();
 job.cards=vec![job.cards[0].clone();80];
 job.cards.last_mut().unwrap().is_final=true;
 assert_eq!(job.label_numbers_for_part(0,8,0),vec![1,11,21,31,41,51,61,71]);
 assert_eq!(job.label_numbers_for_part(8,8,0),vec![2,12,22,32,42,52,62,72]);
 assert_eq!(job.label_numbers_for_part(72,8,0),vec![10,20,30,40,50,60,70,80]);
 let all=job.label_numbers_for_part(0,80,0);
 let split:Vec<_>=(0..80).step_by(24).flat_map(|o|job.label_numbers_for_part(o,24,0)).collect();
 assert_eq!(all,split);
 assert!(job.part(72,24,0).cards.last().unwrap().is_final);
 let mut sorted=all;sorted.sort_unstable();assert_eq!(sorted,(1..=80).collect::<Vec<_>>());
}
#[test]fn cut_stack_numbering_partial_pages_copies_and_start_number(){
 let mut job=Job::parse(include_str!("../../sample-job.json")).unwrap();
 job.cards=vec![job.cards[0].clone();9];job.copies=2;job.start_number=5;
 assert_eq!(job.label_numbers_for_part(0,8,0),vec![5,9,11,13,15,17,19,21]);
 assert_eq!(job.label_numbers_for_part(8,8,0),vec![6]);
 assert_eq!(job.label_numbers_for_part(0,8,1),vec![7,10,12,14,16,18,20,22]);
 assert_eq!(job.label_numbers_for_part(8,8,1),vec![8]);
 for n in 0..=80{
  job.cards=vec![Card{name:String::new(),color:String::new(),quantity:String::new(),is_final:false};n];
  for copies in [1,2,3]{
   job.copies=copies;
   let mut all:Vec<_>=(0..copies).flat_map(|c|job.label_numbers_for_part(0,n,c)).collect();
   all.sort_unstable();assert_eq!(all,(5..5+n*copies).collect::<Vec<_>>());
  }
 }
}
#[test]fn final_marker_follows_highest_label_across_chunks_and_copies(){
 let mut job=Job::parse(include_str!("../../sample-job.json")).unwrap();
 for n in [0,1,8,9,14,50,80]{
  for copies in [1,2,3]{
   for start in [1,5]{
    for chunk_size in [8,24,768]{
     for has_final in [false,true]{
      job.cards=vec![Card{name:String::new(),color:String::new(),quantity:"17".into(),is_final:false};n];
      job.copies=copies;job.start_number=start;
      if let Some(last)=job.cards.last_mut(){last.is_final=has_final;last.quantity="3".into();}
      let mut marked=Vec::new();
      for copy in 0..copies{
       for offset in (0..n).step_by(chunk_size){
        let part=job.part(offset,chunk_size,copy);
        for (card,number) in part.cards.iter().zip(job.label_numbers_for_part(offset,chunk_size,copy)){
         if card.is_final{marked.push(number);}
        }
       }
      }
      let expected=if has_final&&n>0{vec![start+n*copies-1]}else{vec![]};
      assert_eq!(marked,expected);
      if let Some(last)=job.cards.last(){assert_eq!(last.is_final,has_final);assert_eq!(last.quantity,"3");}
     }
    }
   }
  }
 }
 job.cards=vec![Card{name:String::new(),color:String::new(),quantity:"17".into(),is_final:false};50];
 job.cards[49].is_final=true;job.cards[49].quantity="3".into();job.copies=1;job.start_number=1;
 let part=job.part(0,50,0);
 let numbers=job.label_numbers_for_part(0,50,0);
 assert_eq!(numbers[47],50);assert!(part.cards[47].is_final);assert_eq!(part.cards[47].quantity,"17");
 assert_eq!(numbers[49],14);assert!(!part.cards[49].is_final);assert_eq!(part.cards[49].quantity,"3");
}
#[test]fn pdf_script_uses_explicit_global_numbers_and_final_marker(){
 let script=include_str!("../../scripts/export-excel-pdf.ps1");
 assert!(script.contains("$job.labelNumbers"));
 assert!(script.contains("if($Card.isFinal){$number+='(完)'}"));
 assert!(script.contains("$number=Get-SheetLabelNumber $labelNumber $card"));
 let engine=include_str!("engine.rs");
 assert!(engine.contains("j.label_numbers_for_part(offset,per,copy)"));
}
#[test]fn agent_log_rotates_and_retains_three_backups(){
 let dir=std::env::temp_dir().join(format!("print-log-test-{}",uuid::Uuid::new_v4()));
 fs::create_dir(&dir).unwrap();
 let path=dir.join("print-agent-rust.log");
 fs::write(dir.join("config.ini"),"preserved").unwrap();
 for i in 0..10{
  let line=format!("{i:02} {}\n","x".repeat(60));
  append_agent_log(&path,&line,64,3).unwrap();
 }
 assert!(fs::read_to_string(&path).unwrap().starts_with("09 "));
 for n in 1..=3{
  let p=log_backup(&path,n);
  assert!(fs::metadata(&p).unwrap().len()<=64);
  assert!(fs::read_to_string(p).unwrap().starts_with(&format!("{:02} ",9-n)));
 }
 assert!(!log_backup(&path,4).exists());
 assert_eq!(fs::read_to_string(dir.join("config.ini")).unwrap(),"preserved");
 fs::remove_dir_all(dir).unwrap();
}
#[test]fn expired_archives_removed_without_touching_unrelated_files(){
 let dir=std::env::temp_dir().join(format!("print-log-expiry-{}",uuid::Uuid::new_v4()));
 fs::create_dir(&dir).unwrap();let path=dir.join("rust-update.log");
 let archive=log_backup(&path,1);fs::write(&archive,"old").unwrap();
 fs::File::options().write(true).open(&archive).unwrap().set_modified(std::time::SystemTime::now()-std::time::Duration::from_secs(8*86400)).unwrap();
 fs::write(dir.join("manual.log"),"keep").unwrap();
 append_agent_log(&path,"latest\n",64,3).unwrap();
 assert!(!archive.exists());assert!(dir.join("manual.log").exists());assert_eq!(fs::read_to_string(&path).unwrap(),"latest\n");
 fs::remove_dir_all(dir).unwrap();
}
#[test]fn agent_log_limits_large_utf8_entries(){
 let dir=std::env::temp_dir().join(format!("print-log-utf8-{}",uuid::Uuid::new_v4()));
 fs::create_dir(&dir).unwrap();
 let path=dir.join("print-agent-rust.log");
 append_agent_log(&path,&"日本語".repeat(100),64,3).unwrap();
 let text=fs::read_to_string(&path).unwrap();
 assert!(text.len()<=64);
 assert!(text.ends_with("[truncated]\n"));
 fs::remove_dir_all(dir).unwrap();
}
#[test]fn agent_log_existing_file_is_preserved_at_first_rotation(){
 let dir=std::env::temp_dir().join(format!("print-log-existing-{}",uuid::Uuid::new_v4()));
 fs::create_dir(&dir).unwrap();
 let path=dir.join("print-agent-rust.log");
 let old="a".repeat(80);
 fs::write(&path,&old).unwrap();
 append_agent_log(&path,"new\n",64,3).unwrap();
 assert_eq!(fs::read_to_string(&path).unwrap(),"new\n");
 assert_eq!(fs::read_to_string(log_backup(&path,1)).unwrap(),old);
 fs::remove_dir_all(dir).unwrap();
}
}


#[cfg(test)]
#[test]
fn native_config_backward_compatible_and_local_only(){
 let d=std::env::temp_dir().join(format!("fp-native-config-{}",uuid::Uuid::new_v4()));fs::create_dir(&d).unwrap();
 let p=d.join("config.ini");
 fs::write(&p,"[PrintAgent]\nAgentToken=test-only\nTemplatePath=existing.xlsx\n").unwrap();
 let mut c=Config::load(&p).unwrap();
 assert_eq!(c.pdf_engine,"excel");assert_eq!(c.agent_token,"test-only");
 let old_snapshot=c.snapshot();
 c.pdf_engine="native".into();c.pdf_template_path="原紙.pdf".into();c.pdf_mapping_path="原紙.json".into();
 c.save(&p).unwrap();let new=Config::load(&p).unwrap();
 assert_eq!(new.pdf_engine,"native");assert_eq!(new.pdf_template_path,"原紙.pdf");assert_eq!(new.pdf_mapping_path,"原紙.json");
 assert_eq!(new.agent_token,"test-only");assert_eq!(new.template_path,"existing.xlsx");
 assert_eq!(new.snapshot(),old_snapshot); // Existing Worker contract unchanged.
 fs::remove_dir_all(d).unwrap();
}
