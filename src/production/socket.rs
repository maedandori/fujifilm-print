use super::{Config,log};
use serde_json::{json,Value};
use std::{io::ErrorKind,net::TcpStream,sync::{Arc,mpsc,atomic::{AtomicBool,AtomicU8,Ordering}},thread,time::{Duration,Instant}};
use tungstenite::{Message,client::IntoClientRequest,http::HeaderValue,stream::MaybeTlsStream};

pub const JOB:u8=1;
pub const CONFIG:u8=2;
pub const PDF:u8=4;
pub const UPDATE:u8=8;
pub const ALL:u8=JOB|CONFIG|PDF|UPDATE;
pub struct Connection{
 pub wake:mpsc::Receiver<()>,
 pending:Arc<AtomicU8>,
 ready:Arc<AtomicBool>,
}
impl Connection{
 pub fn ready(&self)->bool{self.ready.load(Ordering::Acquire)}
 pub fn take(&self)->u8{self.pending.swap(0,Ordering::AcqRel)}
}
fn signal(pending:&AtomicU8,tx:&mpsc::SyncSender<()>,flags:u8){
 pending.fetch_or(flags,Ordering::AcqRel);
 let _=tx.try_send(());
}
fn set_timeout(stream:&mut MaybeTlsStream<TcpStream>)->std::io::Result<()>{
 let timeout=Some(Duration::from_secs(1));
 let tcp=match stream{
  MaybeTlsStream::Plain(tcp)=>tcp,
  MaybeTlsStream::NativeTls(tls)=>tls.get_mut(),
  _=>return Err(std::io::Error::new(ErrorKind::Unsupported,"Unsupported WebSocket stream"))
 };
 tcp.set_read_timeout(timeout)?;
 tcp.set_write_timeout(Some(Duration::from_secs(5)))
}
#[derive(Default)]
struct Protocol{
 negotiated:bool,
 awaiting:Option<Instant>,
 last_sent:Option<Instant>,
 confirmed:bool,
}
impl Protocol{
 fn heartbeat_due(&self,now:Instant)->bool{
  self.negotiated&&self.awaiting.is_none()&&self.last_sent.map_or(true,|t|now.duration_since(t)>=Duration::from_secs(60))
 }
 fn sent(&mut self,now:Instant){self.awaiting=Some(now);self.last_sent=Some(now)}
 fn ack(&mut self)->bool{
  if self.negotiated&&self.awaiting.take().is_some(){self.confirmed=true;true}else{false}
 }
 fn timed_out(&self,now:Instant)->bool{self.awaiting.is_some_and(|t|now.duration_since(t)>=Duration::from_secs(15))}
}
fn hint(v:&Value)->u8{
 match v["type"].as_str(){
  Some("job-available")=>JOB,Some("config-changed")=>CONFIG,
  Some("pdf-tool-changed")=>PDF,Some("update-changed")=>UPDATE,_=>0
 }
}
fn heartbeat(c:&Config,id:&str)->Value{
 let (name,valid,paper,windows_status)=super::status::printer_status(c);
 json!({"type":"heartbeat","payload":{
  "agentId":id,"machineName":std::env::var("COMPUTERNAME").unwrap_or_else(|_|"Windows".into()),
  "printerName":name,"printerDisplayName":c.printer_display_name,"agentPlatform":"rust",
  "agentVersion":option_env!("FUJIFILM_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION")),
  "printerValid":valid,"paperStatus":paper,"windowsStatus":windows_status
 }})
}
pub fn start(c:&Config,agent_id:String)->Connection{
 let (tx,wake)=mpsc::sync_channel(1);
 let pending=Arc::new(AtomicU8::new(0));let signals=Arc::clone(&pending);
 let ready=Arc::new(AtomicBool::new(false));let state=Arc::clone(&ready);
 let url=c.api_base_url.trim_end_matches('/').to_string();
 let token=c.agent_token.clone();let initial=c.clone();
 thread::spawn(move||{
  let endpoint=if url.starts_with("https://"){url.replacen("https://","wss://",1)}
               else{url.replacen("http://","ws://",1)};
  let target=format!("{endpoint}/api/print-agent/socket");
  let mut delay=5;
  loop{
   let started=Instant::now();
   let result=(||->Result<(),String>{
    let mut request=target.as_str().into_client_request().map_err(|_|"Invalid socket URL")?;
    request.headers_mut().insert("Authorization",HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_|"Invalid token header")?);
    request.headers_mut().insert("X-Print-Agent-Id",HeaderValue::from_str(&agent_id).map_err(|_|"Invalid agent header")?);
    request.headers_mut().insert("X-Print-Protocol",HeaderValue::from_static("2"));
    let (mut socket,_)=tungstenite::connect(request).map_err(|_|"WebSocket connection failed")?;
    set_timeout(socket.get_mut()).map_err(|_|"WebSocket timeout configuration failed")?;
    let mut protocol=Protocol::default();
    let mut last_ping=Instant::now();
    signal(&signals,&tx,ALL);
    loop{
     let now=Instant::now();
     if protocol.timed_out(now){return Err("Heartbeat acknowledgement timeout".into())}
     if protocol.heartbeat_due(now){
      let config=Config::load(&Config::base_dir().join("config.ini")).unwrap_or_else(|_|initial.clone());
      socket.send(Message::Text(heartbeat(&config,&agent_id).to_string().into())).map_err(|_|"Heartbeat send failed")?;
      protocol.sent(Instant::now());
     }
     if !protocol.negotiated&&last_ping.elapsed()>=Duration::from_secs(60){
      socket.send(Message::Text("ping".into())).map_err(|_|"Ping failed")?;
      last_ping=Instant::now();
     }
     match socket.read(){
      Ok(message)=>{
       if message.is_close(){return Ok(())}
       if message.is_ping(){socket.flush().map_err(|_|"Pong failed")?;continue}
       if let Ok(s)=message.to_text(){
        if let Ok(v)=serde_json::from_str::<Value>(s){
         match v["type"].as_str(){
          Some("protocol") if v["version"].as_u64()==Some(2)=>protocol.negotiated=true,
          Some("heartbeat-ack")=>{
           if protocol.ack()&&!state.swap(true,Ordering::AcqRel){
            log("WebSocket v2 heartbeat acknowledged; reduced HTTP polling");
            signal(&signals,&tx,ALL);
           }
          },
          Some("heartbeat-error")=>return Err("Worker rejected heartbeat".into()),
          _=>{
           let flags=hint(&v);
           if flags!=0&&(flags==JOB||protocol.confirmed){signal(&signals,&tx,flags)}
          }
         }
        }
       }
      },
      Err(tungstenite::Error::Io(ref e)) if matches!(e.kind(),ErrorKind::WouldBlock|ErrorKind::TimedOut)=>{},
      Err(_)=>return Err("WebSocket read failed".into()),
     }
    }
   })();
   state.store(false,Ordering::Release);signal(&signals,&tx,ALL);
   if let Err(e)=result{log(&format!("WebSocket fallback: {e}"))}
   if started.elapsed()>=Duration::from_secs(120){delay=5}
   thread::sleep(Duration::from_secs(delay));
   delay=(delay*2).min(60);
  }
 });
 Connection{wake,pending,ready}
}

#[cfg(test)]
mod tests{
 use super::*;
 #[test]fn acknowledgement_required(){
  let mut p=Protocol::default();let now=Instant::now();
  assert!(!p.heartbeat_due(now));assert!(!p.ack());
  p.negotiated=true;assert!(p.heartbeat_due(now));assert!(!p.confirmed);
  p.sent(now);assert!(!p.heartbeat_due(now));assert!(p.timed_out(now+Duration::from_secs(15)));
  assert!(p.ack());assert!(p.confirmed);assert!(!p.ack());
  assert!(p.heartbeat_due(now+Duration::from_secs(60)));
 }
 #[test]fn hints_are_bounded_and_coalesced(){
  let (tx,rx)=mpsc::sync_channel(1);let flags=AtomicU8::new(0);
  signal(&flags,&tx,JOB);signal(&flags,&tx,JOB);signal(&flags,&tx,CONFIG);
  assert!(rx.try_recv().is_ok());assert!(rx.try_recv().is_err());
  assert_eq!(flags.swap(0,Ordering::AcqRel),JOB|CONFIG);
  assert_eq!(hint(&json!({"type":"unknown"})),0);
  assert_eq!(hint(&json!({"type":"job-available"})),JOB);
 }
}
