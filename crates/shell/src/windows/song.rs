//! Windows で音を鳴らす（winmm の waveOut を直接）。どれだけ溜めるかは net の wave::Pool が決める
use std::{
    collections::VecDeque,
    ffi::c_void,
    ptr::null_mut,
    sync::{
        atomic::{AtomicU32, Ordering::*},
        mpsc::{sync_channel, SyncSender, TrySendError},
        Arc,
    },
};
type P = *mut c_void;
#[repr(C, packed)]
struct Form {
    tag: u16,
    ch: u16,
    rate: u32,
    per: u32,
    unit: u16,
    bits: u16,
    more: u16,
}
#[repr(C)]
struct Part {
    d: *const i16,
    len: u32,
    got: u32,
    user: usize,
    fl: u32,
    loops: u32,
    next: P,
    x: usize,
}
#[link(name = "winmm")]
extern "system" {
    fn waveOutOpen(o: *mut P, id: u32, f: *const Form, cb: usize, user: usize, fl: u32) -> u32;
    fn waveOutPrepareHeader(o: P, h: *mut Part, n: u32) -> u32;
    fn waveOutUnprepareHeader(o: P, h: *mut Part, n: u32) -> u32;
    fn waveOutWrite(o: P, h: *mut Part, n: u32) -> u32;
    fn waveOutReset(o: P) -> u32;
    fn waveOutClose(o: P) -> u32;
}
const N: u32 = size_of::<Part>() as u32;
struct Out {
    o: P,
    q: VecDeque<(*mut Part, Box<[i16]>)>,
    done: Arc<AtomicU32>,
}
unsafe impl Send for Out {}
impl Out {
    /// 鳴らし終えた分を片づける
    fn reap(&mut self) {
        while let Some((h, _)) = self.q.front() {
            let h = *h;
            unsafe {
                if (&raw const (*h).fl).read_volatile() & 1 == 0 {
                    return;
                }
                waveOutUnprepareHeader(self.o, h, N);
                drop(Box::from_raw(h));
            }
            self.q.pop_front();
            self.done.fetch_add(1, SeqCst);
        }
    }
    fn put(&mut self, v: Vec<i16>) -> bool {
        let v = v.into_boxed_slice();
        let h = Box::into_raw(Box::new(Part {
            d: v.as_ptr(),
            len: v.len() as u32 * 2,
            got: 0,
            user: 0,
            fl: 0,
            loops: 0,
            next: null_mut(),
            x: 0,
        }));
        unsafe {
            if waveOutPrepareHeader(self.o, h, N) != 0 {
                drop(Box::from_raw(h));
                return false;
            }
            if waveOutWrite(self.o, h, N) != 0 {
                waveOutUnprepareHeader(self.o, h, N);
                drop(Box::from_raw(h));
                return false;
            }
        }
        self.q.push_back((h, v));
        true
    }
}
impl Drop for Out {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.o);
            while let Some((h, _v)) = self.q.pop_front() {
                if waveOutUnprepareHeader(self.o, h, N) == 0 {
                    drop(Box::from_raw(h))
                } else {
                    std::mem::forget(_v)
                }
            }
            waveOutClose(self.o);
        }
    }
}
pub struct Player(SyncSender<Vec<i16>>, [Arc<AtomicU32>; 3]);
impl Player {
    pub fn new() -> Option<Player> {
        let mut o = null_mut();
        let f = Form {
            tag: 1,
            ch: 2,
            rate: 48000,
            per: 192_000,
            unit: 4,
            bits: 16,
            more: 0,
        };
        if unsafe { waveOutOpen(&mut o, u32::MAX, &f, 0, 0, 0) } != 0 {
            return None;
        }
        let quiet = std::env::var_os("TSH_SOUND_TO").is_some_and(|v| v == "quiet");
        let n: [Arc<AtomicU32>; 3] = Default::default();
        let mut o = Out {
            o,
            q: VecDeque::new(),
            done: n[0].clone(),
        };
        let (gap, lost) = (n[1].clone(), n[2].clone());
        let (tx, rx) = sync_channel::<Vec<i16>>(32);
        let (mut pool, mut was) = (
            tsunagu_net::wave::Pool::default(),
            std::time::Instant::now(),
        );
        std::thread::spawn(move || {
            for mut v in rx {
                o.reap();
                let held: usize = o.q.iter().map(|x| x.1.len() / 2).sum();
                let Some(rest) = pool.come(
                    held,
                    v.len() / 2,
                    std::mem::replace(&mut was, std::time::Instant::now())
                        .elapsed()
                        .as_millis()
                        > 500,
                ) else {
                    lost.fetch_add(1, SeqCst);
                    continue;
                };
                if quiet {
                    v.fill(0)
                }
                if held == 0 {
                    gap.fetch_add(1, SeqCst);
                }
                if rest > 0 && !o.put(vec![0; rest * 2]) || !o.put(v) {
                    return;
                }
            }
        });
        Some(Player(tx, n))
    } // quiet は試験用（本物の口に、無音を流す）
    /// 鳴らす。係がいなくなっていたら偽
    pub fn play(&self, v: Vec<i16>) -> bool {
        !matches!(self.0.try_send(v), Err(TrySendError::Disconnected(_)))
    }
    /// 数（0 鳴らし終えた・1 途切れた・2 捨てた）
    pub fn count(&self, i: usize) -> u32 {
        self.1[i.min(2)].load(SeqCst)
    }
}
