//! 画面の取り込み（DXGI、だめなら GDI）と、動画の回路へ渡す所
use super::*;

/// 画面の係の具合（回路が使えない理由など。画面の中身は書かない）。最後の 40 行だけ残す
pub(crate) fn tell(m: &str) {
    static L: Mutex<Vec<String>> = Mutex::new(Vec::new());
    if let Ok(mut l) = L.lock() {
        l.push(format!("{} {m}", tsunagu_net::now()));
        let n = l.len().saturating_sub(40);
        l.drain(..n);
        let _ = std::fs::write(
            status_dir()
                .filter(|d| d.is_dir())
                .unwrap_or_else(home)
                .join("gpu.txt"),
            l.join("\r\n"),
        );
    }
}
/// サインインした人の印が読む、様子の置き場（入れる道具が作る。無ければ、記録は画面の係のふだんのフォルダーへ）
pub fn status_dir() -> Option<std::path::PathBuf> {
    Some(std::path::PathBuf::from(std::env::var_os("ProgramData")?).join("tsunagu-status"))
}

/// 画面の取り込み。ふだんは DXGI（変わった所だけを教えてくれて、動画の回路にもそのまま渡せる）。使えない機械・場面と、矢印を自分で描けない端末には GDI
pub struct Screen {
    dc: H,
    bmp: H,
    px: *mut u8,
    w: i32,
    h: i32,
    gpu: Option<Arc<Gpu>>,
    dup: Option<Dup>,
    tried: Option<Instant>,
    buf: Vec<u8>,
    fresh: bool,
    kinds: Option<u8>,
    film: Option<Enc>,
    /// 裏で用意している回路。返るのは、できた物か、だめだった種類と、GPU が失われていたか
    making: Option<Receiver<Result<Enc, (u8, bool)>>>,
    took: (u32, f32, usize, Instant),
    waits: (f32, u32),
    prev: Vec<u8>,
    soft: Option<(C, usize, usize)>,
    shut: bool,
    /// 続けて断られた回数（GPU を用意する・画面の写しを取る）と、最後に記録した文
    miss: (u32, u32),
    noted: String,
    /// この線では、もう使わない動画の種類と、種類ごとにだめだった回数
    dead: u8,
    bad: [u32; 2],
    /// 選んだ画面の名前（crate::called）・いま見せている番号と場所・画面の一覧と、最後に数えた時
    pick: String,
    names: Vec<String>,
    now: u8,
    at: (i32, i32, u32, u32),
    list: Vec<Pane>,
    count: Instant,
    /// GPU を、どの場所の画面のために用意したか
    home: (i32, i32),
    spot: Arc<Spot>,
}
/// つながっている画面。左から並べる（同じ物を映しているだけの画面は 1 枚に数える）
pub(crate) type Mons = Vec<(Pane, String)>;
pub(crate) fn monitors() -> Mons {
    #[repr(C)]
    struct Mo {
        sz: u32,
        all: Rc,
        work: Rc,
        fl: u32,
        name: [u16; 32],
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumDisplayMonitors(
            d: H,
            c: *const Rc,
            f: unsafe extern "system" fn(H, H, *mut Rc, isize) -> i32,
            l: isize,
        ) -> i32;
        fn GetMonitorInfoW(h: H, i: *mut Mo) -> i32;
    }
    unsafe extern "system" fn one(h: H, _: H, _: *mut Rc, v: isize) -> i32 {
        let mut i = Mo {
            sz: size_of::<Mo>() as u32,
            all: Rc::default(),
            work: Rc::default(),
            fl: 0,
            name: [0; 32],
        };
        if GetMonitorInfoW(h, &mut i) != 0 {
            let r = i.all;
            let p = Pane {
                x: r.l,
                y: r.t,
                w: (r.r - r.l).max(0) as u32,
                h: (r.b - r.t).max(0) as u32,
                main: i.fl & 1 == 1,
            };
            let v = &mut *(v as *mut Mons);
            if p.w > 0 && p.h > 0 && !v.iter().any(|q| (q.0.x, q.0.y) == (p.x, p.y)) {
                v.push((
                    p,
                    String::from_utf16_lossy(
                        &i.name[..i.name.iter().position(|c| *c == 0).unwrap_or(32)],
                    ),
                ))
            }
        }
        1
    }
    let mut v: Mons = vec![];
    unsafe {
        EnumDisplayMonitors(0, null_mut(), one, &raw mut v as isize);
        if v.is_empty() {
            let (w, h) = (GetSystemMetrics(0), GetSystemMetrics(1));
            if w > 0 && h > 0 {
                v.push((
                    Pane {
                        x: 0,
                        y: 0,
                        w: w as u32,
                        h: h as u32,
                        main: true,
                    },
                    String::new(),
                ))
            }
        }
    }
    v.sort_by_key(|p| (p.0.x, p.0.y));
    v
}
impl Screen {
    /// 画面が消えていると Windows は絵を更新しない。起こして、見ている間は消さない
    pub fn new(spot: Arc<Spot>) -> Self {
        brisk(true);
        unsafe {
            SetThreadExecutionState(0x8000_0003);
        }
        follow(true);
        go(&[mouse(1, 0, 0, 1), mouse(-1, 0, 0, 1)]);
        let mut s = Screen {
            pick: String::new(),
            names: vec![],
            now: 0,
            at: (0, 0, 0, 0),
            list: vec![],
            count: Instant::now(),
            home: (0, 0),
            spot,
            dc: 0,
            bmp: 0,
            px: null_mut(),
            w: 0,
            h: 0,
            gpu: None,
            dup: None,
            tried: None,
            buf: vec![],
            fresh: false,
            kinds: None,
            film: None,
            making: None,
            took: (0, 0.0, 0, Instant::now()),
            waits: (0.0, 0),
            prev: vec![],
            soft: None,
            shut: false,
            miss: (0, 0),
            noted: String::new(),
            dead: 0,
            bad: [0; 2],
        };
        s.measure();
        s
    }
    /// 画面の一覧と、いま見せている番号
    pub fn screens(&self) -> (u8, Vec<Pane>) {
        (self.now, self.list.clone())
    }
    /// 見せる画面を替える。替えたら真
    pub fn choose(&mut self, k: u8) -> bool {
        self.pick = crate::called(k, &self.names);
        self.measure()
    }
    /// 画面を数え直す。見せる場所が変わったら、取り込みを始めからにして、真
    fn measure(&mut self) -> bool {
        self.count = Instant::now();
        (self.list, self.names) = monitors().into_iter().unzip();
        let (now, at) = place(crate::whose(&self.pick, &self.names), &self.list);
        let moved = at != self.at;
        (self.now, self.at) = (now, at);
        self.spot.put(at);
        if moved {
            self.dup = None;
            self.soft = None;
            self.prev.clear();
            self.free();
            self.tried = None;
            self.shut = false;
            self.miss.1 = 0;
            self.film_stop()
        }
        moved
    }
    fn free(&mut self) {
        unsafe {
            if self.dc != 0 {
                DeleteDC(self.dc);
            }
            if self.bmp != 0 {
                DeleteObject(self.bmp);
            }
        }
        self.dc = 0;
        self.bmp = 0;
        self.px = null_mut();
        self.w = 0
    }
    /// いまの大きさと、前から変わった割合。ms は、変わるのを待つ長さ。鍵がかかっているなど、取れないときは None。DXGI が使えない間（ふたを閉じて液晶が消えているなど）は GDI で取り、前の絵と比べる
    pub fn peek(&mut self, draw: bool, ms: u32) -> Option<(usize, usize, Option<f32>)> {
        follow(false);
        if self.count.elapsed().as_millis() >= 100 && self.measure() {
            return None; // 見せる場所が変わった。呼んだ側も、始めからにしてもらう
        }
        if !draw {
            if let Some(v) = self.dxgi(ms) {
                self.prev.clear();
                return Some(v);
            }
        }
        self.dup = None;
        let t = Instant::now();
        loop {
            let (w, h) = self.gdi(draw)?;
            let part = self.moved(w, h);
            if part > 0.0 || t.elapsed().as_millis() >= ms as u128 {
                return Some((w, h, Some(part)));
            }
            std::thread::sleep(Duration::from_millis(2))
        }
    }
    /// GDI で取った絵が、前の絵からどれだけ変わったか（横 16・縦 16 行ずつのますで数える）
    fn moved(&mut self, w: usize, h: usize) -> f32 {
        let n = w * 4;
        let px = unsafe { std::slice::from_raw_parts(self.px, n * h) };
        if self.prev.len() != px.len() {
            self.prev = px.to_vec();
            return 1.0;
        }
        let seg = n.div_ceil(16);
        let (mut c, mut all) = (0, 0);
        for (a, b) in px.chunks(n * 16).zip(self.prev.chunks_mut(n * 16)) {
            let mut hit = 0u32;
            for (a, b) in a.chunks(n).zip(b.chunks_mut(n)) {
                if a != &*b {
                    for (k, (a, b)) in a.chunks(seg).zip(b.chunks_mut(seg)).enumerate() {
                        if a != &*b {
                            hit |= 1 << k;
                            b.copy_from_slice(a)
                        }
                    }
                }
            }
            c += hit.count_ones();
            all += 16
        }
        c as f32 / all as f32
    }
    /// 画面を見せられないわけ。Windows では、鍵がかかっているとき以外に見せられないことがまず無いので、いつも空
    pub fn why(&self) -> String {
        String::new()
    }
    /// 同じわけは、続けて書かない
    pub(crate) fn say(&mut self, e: String) {
        if e != self.noted {
            tell(&e);
            self.noted = e
        }
    }
    fn dxgi(&mut self, ms: u32) -> Option<(usize, usize, Option<f32>)> {
        let new = self.dup.is_none();
        if new {
            // 断られ続けるほど、間をあけて頼み直す
            let gap = match self.miss.0.max(self.miss.1) {
                0..=4 => 400,
                5..=14 => 3000,
                _ => 10_000,
            };
            let gap = if self.shut { gap.max(3000) } else { gap };
            if self.tried.is_some_and(|t| t.elapsed().as_millis() < gap) {
                return None;
            }
            self.tried = Some(Instant::now());
            self.open_dup()?
        }
        let (g, d) = (self.gpu.as_ref()?, self.dup.as_mut()?);
        if (self.at.2 as usize, self.at.3 as usize) != (d.w, d.h) {
            tell("画面の大きさが合わない");
            self.dup = None;
            return None;
        }
        let t = Instant::now();
        let got = d.wait(g, if new { 60 } else { ms });
        if ms > 0 {
            self.waits.0 += t.elapsed().as_secs_f32();
            self.waits.1 += matches!(got, Ok(None)) as u32
        }
        match got {
            Ok(Some(_)) if new => {
                self.fresh = true;
                Some((d.w, d.h, Some(1.0)))
            }
            Ok(Some(r)) => {
                self.fresh = true;
                let a: i64 = r
                    .iter()
                    .map(|r| (r.r - r.l).max(0) as i64 * (r.b - r.t).max(0) as i64)
                    .sum();
                let part = (a as f32 / (d.w * d.h) as f32).clamp(1e-6, 1.0);
                Some((d.w, d.h, Some(part)))
            }
            Ok(None) if !new => Some((d.w, d.h, Some(0.0))),
            e => {
                tell(&format!("取り込みを作り直す {:?}", e.err()));
                self.dup = None;
                None
            }
        }
    }
    /// いまの場所の画面がつながっている GPU を用意する。前の GPU でだめだった動画の種類も、ここで忘れる
    fn open_gpu(&mut self) -> Option<()> {
        self.film_stop();
        self.soft = None;
        self.home = (self.at.0, self.at.1);
        match Gpu::new(self.home) {
            Ok(g) => {
                self.gpu = Some(Arc::new(g));
                self.miss.0 = 0;
                self.dead = 0;
                self.bad = [0; 2];
                Some(())
            }
            Err(e) => {
                self.gpu = None;
                self.miss.0 += 1;
                self.say(e);
                None
            }
        }
    }
    /// 画面の写しを始める
    fn open_dup(&mut self) -> Option<()> {
        if self.gpu.is_none() {
            self.open_gpu()?
        }
        // 全部を並べて見せるときは、1 枚ずつの写しは使えない。絵は GDI で取り、動画の回路には渡せる
        if self.now == ALL {
            self.shut = true;
            return None;
        }
        let at = (self.at.0, self.at.1);
        let mut d = Dup::new(self.gpu.as_ref()?, at);
        if d.is_err() && self.home != at {
            // 別の GPU につないだ画面なら、GPU から用意し直す
            self.open_gpu()?;
            d = Dup::new(self.gpu.as_ref()?, at)
        }
        match d {
            Ok(d) => {
                self.dup = Some(d);
                self.soft = None;
                self.shut = false;
                self.miss.1 = 0;
                self.say("DXGI で取り込みます".into());
                Some(())
            }
            // 写しを取れない（回した画面・液晶が消えている・ほかの物が使っている）。GPU はそのままで、絵は GDI で取り、動画の回路には渡せる。装置が失われたときだけ、GPU から作り直す
            Err(e) => {
                self.miss.1 += 1;
                self.shut = !lost(&e);
                if lost(&e) {
                    self.gpu = None
                }
                self.say(e);
                None
            }
        }
    }
    /// いまの絵（上から順の BGRX）
    pub fn pixels(&mut self) -> Option<&[u8]> {
        match (&self.gpu, &self.dup) {
            (Some(g), Some(d)) => {
                if std::mem::take(&mut self.fresh) || self.buf.len() != d.w * d.h * 4 {
                    if d.pixels(g, &mut self.buf).is_err() {
                        self.dup = None;
                        return None;
                    }
                }
                Some(&self.buf)
            }
            _ if !self.px.is_null() => Some(unsafe {
                std::slice::from_raw_parts(self.px, self.w as usize * self.h as usize * 4)
            }),
            _ => None,
        }
    }
    /// 使える動画の回路（CAN_…）。続けてだめだった種類は、この線の間は外す
    pub fn films(&mut self) -> u8 {
        if self.gpu.as_ref().is_none_or(|g| g.turns().is_err()) || self.dup.is_none() && !self.shut
        {
            return 0;
        }
        *self.kinds.get_or_insert_with(|| {
            let k = crate::gpu::kinds();
            tell(&format!(
                "動画の回路: {}",
                match k {
                    0 => "ありません（JPEG だけで送ります）",
                    8 => "H.264",
                    16 => "H.265",
                    _ => "H.264・H.265",
                }
            ));
            k
        }) & !self.dead
    }
    /// GPU が失われた（ドライバーの入れ替えなど）。回路のせいではないので数えず、GPU から用意し直す
    fn lose(&mut self) {
        self.film_stop();
        self.soft = None;
        self.dup = None;
        self.gpu = None;
        self.tried = None
    }
    fn fail(&mut self, hevc: bool) {
        let i = hevc as usize;
        self.bad[i] += 1;
        if self.bad[i] >= 2 && self.dead & (8 << i) == 0 {
            self.dead |= 8 << i;
            tell(if hevc {
                "H.265 の回路は、この線ではもう使いません"
            } else {
                "H.264 の回路は、この線ではもう使いません"
            })
        }
    }
    /// 回路の用意（0.4 秒ほど）は裏でする。できるまでは前の物が続く。kinds は、相手も開ける種類。H.265 がだめなら H.264
    pub fn film_start(&mut self, kinds: u8, (ow, oh, fps): (usize, usize, u32), rate: u32) {
        let Some(g) = self.gpu.clone() else { return };
        let (from, (s, r)) = (
            self.dup
                .as_ref()
                .map_or((self.w as usize, self.h as usize), |d| (d.w, d.h)),
            std::sync::mpsc::channel(),
        );
        std::thread::spawn(move || {
            let (mut no, mut gone) = (0, false);
            for hevc in [true, false] {
                let bit = 8 << hevc as u8;
                if kinds & bit == 0 {
                    continue;
                }
                match Enc::new(
                    &g,
                    hevc,
                    from,
                    (ow, oh),
                    fps,
                    rate.clamp(250_000, 40_000_000),
                ) {
                    Ok(e) => {
                        let _ = s.send(Ok(e));
                        return;
                    }
                    Err(e) => {
                        tell(&e);
                        gone |= lost(&e);
                        no |= bit
                    }
                }
            }
            let _ = s.send(Err((no, gone)));
        });
        self.making = Some(r)
    }
    pub fn film_ready(&mut self) -> bool {
        if let Some(m) = &self.making {
            match m.try_recv() {
                Ok(Ok(e)) => {
                    self.making = None;
                    self.film = Some(e)
                }
                Ok(Err((_, true))) => self.lose(),
                Ok(Err((no, false))) => {
                    self.making = None;
                    for hevc in [false, true] {
                        if no & 8 << hevc as u8 != 0 {
                            self.fail(hevc)
                        }
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.making = None,
                _ => (),
            }
        }
        self.film.is_some()
    }
    pub fn film_stop(&mut self) {
        self.film = None;
        self.making = None
    }
    /// 1 枚（中身・H.265 か・前に頼らない絵か）
    pub fn film(&mut self, rate: u32, key: bool) -> Option<(Vec<u8>, bool, bool)> {
        let was = self.making.is_some();
        if !self.film_ready() {
            return None;
        }
        let new = was && self.making.is_none();
        let g = self.gpu.as_ref()?;
        let size = (self.w as usize, self.h as usize);
        let tex = if let Some(d) = &self.dup {
            &d.tex
        } else {
            if self.px.is_null() {
                return None;
            }
            if self.soft.as_ref().is_none_or(|s| (s.1, s.2) != size) {
                self.soft = Some((
                    g.canvas(size.0, size.1).map_err(|e| tell(&e)).ok()?,
                    size.0,
                    size.1,
                ))
            }
            let t = &self.soft.as_ref()?.0;
            g.fill(
                t,
                unsafe { std::slice::from_raw_parts(self.px, size.0 * size.1 * 4) },
                size.0,
            );
            t
        };
        let e = self.film.as_mut()?;
        e.pace(rate);
        let t = Instant::now();
        match e.one(g, tex, key || new) {
            Ok((v, k)) => {
                self.took.0 += 1;
                self.took.1 += t.elapsed().as_secs_f32();
                self.took.2 += v.len();
                if self.took.0 == 300 {
                    tell(&format!("動画 300 枚: 圧縮 {:.1} ms/枚・{} KB/枚・{:.1} 秒・目標 {:.1} Mbps・変化待ち 計 {:.1} 秒・待っても来なかった {} 回", self.took.1 / 0.3, self.took.2 / 300_000, self.took.3.elapsed().as_secs_f32(), rate as f32 / 1e6, self.waits.0, self.waits.1));
                    self.waits = (0.0, 0);
                    self.took = (0, 0.0, 0, Instant::now())
                }
                Some((v, e.hevc, k))
            }
            Err(e) => {
                tell(&e);
                let h = self.film.take().is_some_and(|f| f.hevc);
                if lost(&e) {
                    self.lose()
                } else {
                    self.fail(h)
                }
                None
            }
        }
    }
    fn gdi(&mut self, draw: bool) -> Option<(usize, usize)> {
        unsafe {
            let (x, y, a, b) = (self.at.0, self.at.1, self.at.2 as i32, self.at.3 as i32);
            if a < 1 || b < 1 || a > 16000 || b > 16000 {
                return None;
            }
            let s = GetDC(0);
            if s == 0 {
                return None;
            }
            if (a, b) != (self.w, self.h) || self.px.is_null() {
                self.free();
                let i = Bih {
                    sz: 40,
                    w: a,
                    h: -b,
                    pl: 1,
                    bc: 32,
                    cp: 0,
                    si: 0,
                    x: 0,
                    y: 0,
                    cu: 0,
                    ci: 0,
                    pal: 0,
                };
                let mut p: P = null_mut();
                self.dc = CreateCompatibleDC(s);
                self.bmp = CreateDIBSection(s, &i, 0, &mut p, 0, 0);
                if self.dc == 0 || self.bmp == 0 || p.is_null() {
                    self.free();
                    ReleaseDC(0, s);
                    return None;
                }
                SelectObject(self.dc, self.bmp);
                self.px = p.cast();
                self.w = a;
                self.h = b
            }
            let ok = BitBlt(self.dc, 0, 0, a, b, s, x, y, 0x40cc0020);
            ReleaseDC(0, s);
            if ok == 0 {
                return None;
            }
            let mut c = Ci {
                sz: size_of::<Ci>() as u32,
                fl: 0,
                cur: 0,
                x: 0,
                y: 0,
            };
            if draw && GetCursorInfo(&mut c) != 0 && c.fl & 1 == 1 && c.cur != 0 {
                let mut i: Ii = std::mem::zeroed();
                if GetIconInfo(c.cur, &mut i) != 0 {
                    DrawIconEx(
                        self.dc,
                        c.x - x - i.hx as i32,
                        c.y - y - i.hy as i32,
                        c.cur,
                        0,
                        0,
                        0,
                        0,
                        3,
                    );
                    if i.mask != 0 {
                        DeleteObject(i.mask);
                    }
                    if i.color != 0 {
                        DeleteObject(i.color);
                    }
                }
            }
            GdiFlush();
            Some((a as usize, b as usize))
        }
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        brisk(false);
        self.free();
        unsafe {
            SetThreadExecutionState(0x8000_0000);
        }
    }
}
