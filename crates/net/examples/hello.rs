//! つながるかだけを見る: hello 番地:番号 コード（標準入力）。握手して、画面の大きさと名前だけ出す（絵は捨てる）
use std::{io::Read, net::TcpStream, time::Instant};
use tsunagu_net::{
    connect,
    core::proto::{Rng, MAX},
    read, Id, Os, Peer,
};
fn main() {
    let mut c = String::new();
    std::io::stdin().read_to_string(&mut c).unwrap();
    let (mut o, mut a, mut n) = (Vec::new(), 0u32, 0);
    for x in c.trim().bytes() {
        let v = match x {
            b'A'..=b'Z' => x - 65,
            b'a'..=b'z' => x - 71,
            b'0'..=b'9' => x + 4,
            b'-' => 62,
            b'_' => 63,
            _ => panic!("コードが変"),
        };
        a = a << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            o.push((a >> n) as u8);
            a &= (1 << n) - 1
        }
    }
    let p = Peer {
        fp: o[..32].try_into().unwrap(),
        psk: o[32..64].try_into().unwrap(),
    };
    let id = Id::load(&Os.get().unwrap());
    let f = id.fp();
    let n = u32::from_be_bytes(f[..4].try_into().unwrap()) % 1_000_000;
    println!("こちらの番号 {:03} {:03}", n / 1000, n % 1000);
    let t = Instant::now();
    let mut s = TcpStream::connect(std::env::args().nth(1).unwrap()).expect("届かない");
    let mut se = connect(&mut s, &id, &p).expect("断られた");
    let m = read(&mut s, &mut se.rx, MAX).expect("切れた");
    println!(
        "つながった {}x{} {} {}ミリ秒",
        u16::from_le_bytes([m[1], m[2]]),
        u16::from_le_bytes([m[3], m[4]]),
        String::from_utf8_lossy(&m[5..]),
        t.elapsed().as_millis()
    )
}
