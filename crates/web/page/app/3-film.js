// 動画と音
// ── 動画（大きく動いている間だけ相手が切り替える）。1 枚ずつ開き、描いたら知らせる。溜めない
let vd = null,
  vk = -1,
  vn = 0,
  vlast = 0,
  vbad = [0, 0],
  vok = 0,
  line = Promise.resolve();
const CODEC = ['avc1.640033', 'hev1.1.6.L153.B0'],
  vcfg = (k) => ({ codec: CODEC[k], optimizeForLatency: true });
let ack = (n) => {
  const o = new Uint8Array(5);
  o[0] = 0x10;
  new DataView(o.buffer).setUint32(1, n, true);
  send(o);
};
const can = (async () => {
  let c = 39;
  const q = new URLSearchParams(location.search).get('can');
  if (q) return +q | 32;
  if (self.VideoDecoder)
    for (const k of [0, 1])
      try {
        if (
          (
            await VideoDecoder.isConfigSupported({
              ...vcfg(k),
              codedWidth: 1920,
              codedHeight: 1200,
            })
          ).supported
        )
          c |= 8 << k;
      } catch {}
  return c;
})();
// 続けて開けなければ、その種類をあきらめて、できることを伝え直す
async function filmbad(k) {
  filmend();
  if (vn > vok + 60) vbad[k] = 0;
  vok = vn;
  if (++vbad[k] >= 3) tellcan();
  if (live) send(u8(0x1f));
}
// ── 音。ブラウザは、人が触れるまで鳴らせない。前に「入」にしていたら、最初に触れたときに始める
let snd = localStorage.getItem('snd') === '1',
  ac = null,
  ad = null,
  due = 0,
  heard = 0;
const ASC = new Uint8Array([0x11, 0x90]);
function hush() {
  try {
    ad && ad.state !== 'closed' && ad.close();
  } catch {}
  ad = null;
  due = 0;
}
function ring() {
  if (!snd || !live) return;
  ac ||= new AudioContext({ sampleRate: 48000, latencyHint: 'interactive' });
  if (ac.state !== 'running') ac.resume().then(tellcan, () => 0);
  tellcan();
}
function hear(v, hz) {
  const n = v[0].length,
    b = ac.createBuffer(2, n, hz);
  for (const c of [0, 1]) b.copyToChannel(v[c], c);
  if (v[0].some((x) => Math.abs(x) > 0.01)) heard++;
  const t = ac.currentTime;
  if (due < t + 0.005) due = t + 0.04;
  else if (due > t + 0.25) return;
  const s = ac.createBufferSource();
  s.buffer = b;
  s.connect(ac.destination);
  s.start(due);
  due += n / hz;
}
// 自作の縮め方の音（crates/net/src/wave.rs と同じ物差し）
const RULER = [7];
while (RULER.at(-1) < 30000) RULER.push(RULER.at(-1) + Math.trunc(RULER.at(-1) / 10) + 1);
function wave(d) {
  if (!snd || !ac || ac.state !== 'running' || d.length !== 968) return;
  const w = new DataView(d.buffer, d.byteOffset),
    v = [0, 1].map((c) => {
      let at = w.getInt16(c * 4, true),
        k = Math.min(d[c * 4 + 2], RULER.length - 1);
      const o = new Float32Array(960);
      for (let i = 0; i < 960; i++) {
        const n = (d[8 + i] >> (c * 4)) & 15,
          s = RULER[k];
        let e = s >> 3;
        if (n & 1) e += s >> 2;
        if (n & 2) e += s >> 1;
        if (n & 4) e += s;
        at = Math.max(-32768, Math.min(32767, at + (n & 8 ? -e : e)));
        k = Math.max(0, Math.min(RULER.length - 1, k + (n & 4 ? ((n & 3) + 1) * 2 : -1)));
        o[i] = at / 32768;
      }
      return o;
    });
  hear(v, 48000);
}
function sound(d) {
  if (!snd || !ac || ac.state !== 'running' || !self.AudioDecoder) return;
  if (!ad || ad.state !== 'configured') {
    hush();
    const k = (ad = new AudioDecoder({
      output(f) {
        const n = f.numberOfFrames,
          hz = f.sampleRate,
          v = [0, 1].map((c) => {
            const p = new Float32Array(n);
            f.copyTo(p, { planeIndex: Math.min(c, f.numberOfChannels - 1), format: 'f32-planar' });
            return p;
          });
        f.close();
        hear(v, hz);
      },
      error() {
        if (k === ad) hush();
      },
    }));
    ad.configure({ codec: 'mp4a.40.2', sampleRate: 48000, numberOfChannels: 2, description: ASC });
  }
  try {
    ad.decode(new EncodedAudioChunk({ type: 'key', timestamp: 0, data: d }));
  } catch {
    hush();
  }
} // 0.04 秒だけ溜めて揺れをならす。0.25 秒より溜まったら捨てて追いつく
async function tellcan() {
  let c = await can;
  for (const i of [0, 1]) if (vbad[i] >= 3) c &= ~(8 << i);
  if (snd && ac && ac.state === 'running') c |= self.AudioDecoder ? 192 : 128;
  if (live) send(u8(0x1e, c));
}
document.addEventListener(
  'pointerdown',
  () => {
    if (snd && live && (!ac || ac.state !== 'running')) {
      ring();
      ac.addEventListener('statechange', tellcan, { once: true });
    }
  },
  true,
);
