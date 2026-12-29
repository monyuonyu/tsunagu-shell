//! ブラウザの中で動く芯。JS とは 1 つの受け渡し場所（buf）だけでやり取りする
#![cfg(target_arch = "wasm32")] // ふつうの OS では open などの名前がぶつかる
use std::cell::RefCell;
use tsunagu_core::proto::*;
#[link(wasm_import_module = "js")]
extern "C" {
    fn random(p: *mut u8, n: usize) -> i32;
    fn now() -> f64;
}
struct Js;
impl Rng for Js {
    fn fill(&mut self, b: &mut [u8]) -> Option<()> {
        (unsafe { random(b.as_mut_ptr(), b.len()) } == 1).then_some(())
    }
}
enum St {
    None,
    Start(Client),
    Wait(ClientWait),
    Talk(Session),
}
struct A {
    b: Vec<u8>,
    me: Option<Id>,
    st: St,
}
thread_local! { static A_: RefCell<A> = const { RefCell::new(A { b: Vec::new(), me: None, st: St::None }) } }
fn with<R>(f: impl FnOnce(&mut A) -> R) -> R {
    A_.with(|a| f(&mut a.borrow_mut()))
}
fn put(a: &mut A, v: Vec<u8>) -> i32 {
    a.b = v;
    a.b.len() as i32
}
/// n バイトの受け渡し場所を用意して、場所を返す
#[no_mangle]
pub extern "C" fn buf(n: usize) -> *mut u8 {
    with(|a| {
        a.b = vec![0; n];
        a.b.as_mut_ptr()
    })
}
#[no_mangle]
pub extern "C" fn at() -> *const u8 {
    with(|a| a.b.as_ptr())
}
/// buf に自分の種 64。自分の指紋 32 を返す
#[no_mangle]
pub extern "C" fn load() -> i32 {
    with(|a| {
        let Ok(s) = <&[u8; 64]>::try_from(&a.b[..]) else {
            return -1;
        };
        let id = Id::load(s);
        tsunagu_core::wipe(&mut a.b);
        let f = id.fp().to_vec();
        a.me = Some(id);
        put(a, f)
    })
}
/// buf に相手の指紋 32 ‖ 合言葉 32。最初の 1 通を返す
#[no_mangle]
pub extern "C" fn start() -> i32 {
    with(|a| {
        if a.b.len() != 64 {
            return -1;
        }
        let p = Peer {
            fp: a.b[..32].try_into().unwrap(),
            psk: a.b[32..].try_into().unwrap(),
        };
        tsunagu_core::wipe(&mut a.b);
        match Client::start(&p, unsafe { now() } as u64, &mut Js) {
            Some((c, m)) => {
                a.st = St::Start(c);
                put(a, m)
            }
            None => -1,
        }
    })
}
/// 握手で届いた 1 通を入れる。次に送る物（0 なら握手は終わり）。負ならだめ
#[no_mangle]
pub extern "C" fn step() -> i32 {
    with(|a| {
        let d = std::mem::take(&mut a.b);
        match std::mem::replace(&mut a.st, St::None) {
            St::Start(c) => {
                let Some(me) = &a.me else { return -1 };
                match c.reply(me, &d, &mut Js) {
                    Ok((w, m)) => {
                        a.st = St::Wait(w);
                        put(a, m)
                    }
                    Err(e) => -2 - e as i32,
                }
            }
            St::Wait(w) => match w.done(&d) {
                Ok(s) => {
                    a.st = St::Talk(s);
                    0
                }
                Err(e) => -2 - e as i32,
            },
            _ => -1,
        }
    })
}
#[no_mangle]
pub extern "C" fn seal() -> i32 {
    with(|a| {
        let d = std::mem::take(&mut a.b);
        let St::Talk(s) = &mut a.st else { return -1 };
        match s.seal(&d) {
            Ok(v) => put(a, v),
            Err(_) => -1,
        }
    })
}
/// 長さ 4 を除いた 1 通を開ける
#[no_mangle]
pub extern "C" fn open() -> i32 {
    with(|a| {
        let mut d = std::mem::take(&mut a.b);
        let St::Talk(s) = &mut a.st else { return -1 };
        match s.open(&mut d) {
            Ok(()) => put(a, d),
            Err(_) => {
                a.st = St::None;
                -1
            }
        }
    })
}
/// この会話から作った新しい合言葉 32（登録のときに、コードの合言葉と取り替える）
#[no_mangle]
pub extern "C" fn fresh() -> i32 {
    with(|a| {
        let St::Talk(s) = &a.st else { return -1 };
        let v = s.fresh.0.to_vec();
        put(a, v)
    })
}
/// 自分の「渡してよい鍵」64
#[no_mangle]
pub extern "C" fn card() -> i32 {
    with(|a| {
        let Some(me) = &a.me else { return -1 };
        let c = me.card().to_vec();
        put(a, c)
    })
}
/// buf に相手の「渡してよい鍵」64。登録（指紋 32 ‖ 合言葉 32）を返す
#[no_mangle]
pub extern "C" fn pair() -> i32 {
    with(|a| {
        let (Some(me), Ok(c)) = (&a.me, <&[u8; 64]>::try_from(&a.b[..])) else {
            return -1;
        };
        let Some(p) = me.with(c) else { return -1 };
        let v = [p.fp, p.psk].concat();
        put(a, v)
    })
}
#[no_mangle]
pub extern "C" fn sizes(k: i32) -> i32 {
    [REPLY, OK, MAX][k.clamp(0, 2) as usize] as i32
}
