//! クリップボード（机の係に頼む）
use super::*;

pub fn clip_text(t: &str) -> u8 {
    if put(Clip::Text(t.into())) {
        2
    } else {
        0
    }
}
pub(crate) fn put(c: Clip) -> bool {
    let (s, r) = channel();
    say(Do::Put(c, s));
    r.recv_timeout(Duration::from_secs(6)).unwrap_or(false)
}
pub fn clip_files(v: &[std::path::PathBuf]) -> bool {
    put(Clip::Files(v.to_vec()))
}
/// PNG を、そのまま画像として
pub fn clip_image(p: &[u8]) -> bool {
    tsunagu_net::png::decode(p).is_some() && put(Clip::Image(p.to_vec()))
}
pub fn clip_take(fresh: bool) -> Got {
    let (s, r) = channel();
    say(Do::Take(fresh, s));
    r.recv_timeout(Duration::from_secs(9)).unwrap_or(Got::No)
}

pub(crate) fn got(c: Clip) -> Got {
    match c {
        Clip::Text(t) => Got::Text(t),
        Clip::Files(v) => Got::Files(v),
        Clip::Image(p) => Got::Image(p),
        Clip::Other => Got::Other,
        Clip::None => Got::No,
    }
}
