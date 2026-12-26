use std::{io::{Read,Write,ErrorKind::*},net::*,sync::{Arc,atomic::{AtomicBool,Ordering::*}},time::{Duration,Instant},thread};
const N:usize=30<<20;
// 送る側: 別の係が同じ線の clone で読んでいる。送り終えたら mode のやり方で係を止めて閉じる
fn send(s:TcpStream,mode:&str){let mut r=s.try_clone().unwrap();let mut w=s;let done=Arc::new(AtomicBool::new(false));let d=done.clone();let k=w.try_clone().unwrap();
 match mode{"timeout"=>r.set_read_timeout(Some(Duration::from_millis(100))).unwrap(),"nonblock"=>w.set_nonblocking(true).unwrap(),_=>()}
 let nb=mode=="nonblock";
 let h=thread::spawn(move||{let mut b=[0;4096];loop{match r.read(&mut b){Ok(0)=>return "EOF".into(),Ok(_)=>(),Err(e) if matches!(e.kind(),TimedOut|WouldBlock)=>{if d.load(SeqCst){return "done".to_string()} if nb{thread::sleep(Duration::from_millis(5))}},Err(e)=>return format!("{e:?}")}}});
 let b=vec![7u8;32768];let mut n=0;while n<N{let mut o=0;while o<b.len(){match w.write(&b[o..]){Ok(x)=>o+=x,Err(e) if nb&&e.kind()==WouldBlock=>thread::sleep(Duration::from_millis(1)),Err(e)=>{println!("  write {n} {e:?}");return}}}n+=o;}
 match mode{"both"=>{let _=w.shutdown(Shutdown::Both);},"read"=>{let _=w.shutdown(Shutdown::Read);},"write"=>{let _=w.shutdown(Shutdown::Write);},_=>done.store(true,SeqCst)}
 drop(w);let x=h.join().unwrap();drop(k);if x!="done"&&x!="EOF"{println!("  read {x}")}}
fn main(){for mode in ["timeout","nonblock","read","write","both"]{let mut ok=0;let mut bad=vec![];for _ in 0..10{let l=TcpListener::bind("127.0.0.1:0").unwrap();let a=l.local_addr().unwrap();let m=mode.to_string();let h=thread::spawn(move||{let(s,_)=l.accept().unwrap();send(s,&m)});let mut c=TcpStream::connect(a).unwrap();c.set_read_timeout(Some(Duration::from_secs(4))).unwrap();let t=Instant::now();let mut n=0;let mut b=vec![0;65536];let e=loop{match c.read(&mut b){Ok(0)=>break "EOF".to_string(),Ok(x)=>n+=x,Err(e)=>break format!("{:?}",e.kind())}};if n==N&&e=="EOF"{ok+=1}else{bad.push(format!("{}:{e}:{:?}",n as i64-N as i64,t.elapsed()))}drop(c);let _=h.join();}println!("{mode} {ok}/10 {bad:?}");}}
