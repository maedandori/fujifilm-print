//! Age-based cleanup of Agent-generated PDFs only. No recursive scanning.
//! Only the exact print-UUID.pdf namespace is owned by this exporter.
use std::{fs,io::Read,path::{Path,PathBuf},time::{Duration,SystemTime}};
pub const RETENTION:Duration=Duration::from_secs(7*86400);
pub fn pdf_dir(c:&super::Config)->Result<PathBuf,String>{
 if c.pdf_output_path.trim().is_empty(){Ok(std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(super::Config::base_dir).join("Documents").join("Machine-Control-PDF"))}
 else {let p=PathBuf::from(&c.pdf_output_path);if !p.is_absolute(){return Err("PdfOutputPath must be absolute".into())}Ok(p)}
}
fn plain(m:&fs::Metadata)->bool{
 if m.file_type().is_symlink(){return false}
 #[cfg(windows)]{use std::os::windows::fs::MetadataExt;if m.file_attributes()&0x400!=0{return false}}
 true
}
fn owned_pdf(name:&str)->bool{
 let Some(s)=name.strip_prefix("print-").and_then(|s|s.strip_suffix(".pdf"))else{return false};
 s.len()==36&&uuid::Uuid::parse_str(s).is_ok_and(|id|id.get_version_num()==4&&id.hyphenated().to_string()==s)
}
fn safe_folder(p:&Path)->bool{
 // Skip junctions/symlinks, including ancestor redirects.
 p.ancestors().filter(|a|!a.as_os_str().is_empty()).all(|a|fs::symlink_metadata(a).is_ok_and(|m|plain(&m)&&m.is_dir()))
}
pub fn clean_pdfs(folder:&Path,now:SystemTime)->(usize,u64){
 if !safe_folder(folder){return (0,0)}
 let Ok(entries)=fs::read_dir(folder)else{return (0,0)};
 let mut count=0;let mut bytes=0u64;
 for e in entries.flatten(){
  if !e.file_name().to_str().is_some_and(owned_pdf){continue}
  let path=e.path();
  let Ok(m)=fs::symlink_metadata(&path)else{continue};
  if !plain(&m)||!m.is_file()||!m.modified().ok().and_then(|t|now.duration_since(t).ok()).is_some_and(|d|d>=RETENTION){continue}
  // On Windows allow DELETE but no other readers/writers while validating
  // and removing. A viewer/spooler with a live incompatible handle is skipped.
  let mut opts=fs::OpenOptions::new();opts.read(true);
  #[cfg(windows)]{use std::os::windows::fs::OpenOptionsExt;opts.share_mode(4);}
  let Ok(mut f)=opts.open(&path)else{continue};
  let Ok(opened)=f.metadata()else{continue};
  if !opened.modified().ok().and_then(|t|now.duration_since(t).ok()).is_some_and(|d|d>=RETENTION){continue}
  let mut sig=[0;5];if f.read_exact(&mut sig).is_err()||&sig!=b"%PDF-"{continue}
  if fs::remove_file(&path).is_ok(){count+=1;bytes=bytes.saturating_add(opened.len());}
 }
 (count,bytes)
}
#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn only_generated_old_pdf_removed(){
  let dir=std::env::temp_dir().join(format!("print-clean-test-{}",uuid::Uuid::new_v4()));fs::create_dir(&dir).unwrap();
  let old=dir.join(format!("print-{}.pdf",uuid::Uuid::new_v4()));fs::write(&old,b"%PDF-1.7").unwrap();
  let invalid=dir.join(format!("print-{}.pdf",uuid::Uuid::new_v4()));fs::write(&invalid,b"not pdf").unwrap();
  for n in ["manual.pdf","template.xlsx","print-report.pdf","agent-id.txt","print-00000000-0000-0000-0000-000000000000.pdf"]{fs::write(dir.join(n),b"%PDF-1.7").unwrap()}
  let now=SystemTime::now();assert_eq!(clean_pdfs(&dir,now),(0,0));
  let later=now+RETENTION+Duration::from_secs(60);
  assert_eq!(clean_pdfs(&dir,later),(1,8));assert!(!old.exists());assert!(invalid.exists());assert!(dir.join("manual.pdf").exists());assert!(dir.join("template.xlsx").exists());assert!(dir.join("agent-id.txt").exists());
  fs::remove_dir_all(dir).unwrap();
 }
 #[cfg(windows)]
 #[test]fn open_pdf_is_skipped(){
  use std::os::windows::fs::OpenOptionsExt;
  let dir=std::env::temp_dir().join(format!("print-clean-lock-{}",uuid::Uuid::new_v4()));fs::create_dir(&dir).unwrap();
  let p=dir.join(format!("print-{}.pdf",uuid::Uuid::new_v4()));fs::write(&p,b"%PDF-1.7").unwrap();
  let f=fs::OpenOptions::new().read(true).share_mode(0).open(&p).unwrap();
  let later=SystemTime::now()+RETENTION+Duration::from_secs(60);
  assert_eq!(clean_pdfs(&dir,later),(0,0));drop(f);assert_eq!(clean_pdfs(&dir,later),(1,8));fs::remove_dir_all(dir).unwrap();
 }
}
