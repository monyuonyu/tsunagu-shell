// 届いた絵を描く・画面を選ぶ
// 相手の画面が何枚かあるとき: 選ぶ列を出す。自分でつなぎ直したときは、見ていた画面に戻す
let scrs = 0,
  scrn = 0,
  want1 = null;
function screens(m) {
  if (m.length < 3 || m.length !== 3 + m[2] * 9) return;
  scrn = m[1];
  scrs = m[2];
  const s = $('#scr'),
    l = [...Array(Math.min(scrs, 9)).keys(), 255];
  s.hidden = scrs < 2;
  s.replaceChildren(
    ...(scrs < 2 ? [] : l).map((k) => {
      const b = document.createElement('button');
      b.dataset.s = k;
      b.textContent = k === 255 ? '全部' : scrs > 4 ? k + 1 : '画面 ' + (k + 1);
      b.setAttribute('aria-label', k === 255 ? '全部の画面' : '画面 ' + (k + 1));
      flip(b, k === scrn);
      return b;
    }),
  );
  if (want1 !== null && want1 !== scrn && (want1 === 255 || want1 < scrs)) send(u8(0x22, want1));
  want1 = null;
}
function pick1(k) {
  if (k === scrn) return;
  send(u8(0x22, k));
  z = min;
  place();
}
async function draw(m) {
  if (m[0] === 14) return screens(m);
  if (m[0] > 4 && m[0] < 8) return clip(m);
  if (m[0] === 8 || m[0] === 9) return arrow(m);
  const v = new DataView(m.buffer);
  if (m[0] === 1) {
    const W1 = v.getUint16(1, true),
      H1 = v.getUint16(3, true),
      // つなぎ直しでは、はじめに主の画面の大きさが来て、そのあと見ていた画面に替わることがある
      same = keepview && keepview.w === W1 && keepview.h === H1 && Date.now() < keepview.until;
    cv.width = W1;
    cv.height = H1;
    document.title = new TextDecoder().decode(m.subarray(5));
    if (same) {
      ({ z, px, py } = keepview);
      keepview = null;
      place();
    } else {
      cu = [W1 / 2, H1 / 2];
      fit();
    }
    filmend();
    hush();
    if (snd && ac) ring();
    else tellcan();
    if ($('[data-a=q]').classList.contains('on')) send(u8(0x16, 92));
    return;
  }
  if (m[0] === 12) return sound(m.subarray(1));
  if (m[0] === 13) return wave(m.subarray(1));
  if (m[0] === 11) return film(m, v.getUint32(1, true));
  if (m[0] !== 2 && m[0] !== 10) return;
  const a = [];
  let i = 5;
  const mvs = [];
  if (m[0] === 10) {
    for (let k = m[i++]; k--; i += 10)
      mvs.push([0, 2, 4, 6, 8].map((j) => v.getUint16(i + j, true)));
  }
  while (i < m.length) {
    const [x, y, w, h] = [0, 2, 4, 6].map((k) => v.getUint16(i + k, true)),
      n = v.getUint32(i + 8, true);
    i += 12;
    a.push([
      x,
      y,
      w,
      h,
      createImageBitmap(new Blob([m.subarray(i, i + n)], { type: 'image/jpeg' })),
    ]);
    i += n;
  }
  if (vd && vd.state === 'configured' && (a.length || mvs.length)) {
    try {
      await vd.flush();
    } catch {}
    filmend();
  }
  const done = await Promise.all(a.map((t) => t[4]));
  for (const [x, f, t, w, h] of mvs) g.drawImage(cv, x, f, w, h, x, t, w, h);
  for (const [k, [x, y, w, h]] of a.entries()) {
    const c = done[k];
    g.drawImage(c, x, y, w, h);
    c.close();
  }
  const o = new Uint8Array(5);
  o[0] = 0x10;
  o.set(m.subarray(1, 5), 1);
  send(o);
}
