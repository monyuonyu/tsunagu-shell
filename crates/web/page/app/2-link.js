// つなぐ・つなぎ直す（WebSocket の上の、暗号の線）
// ── つなぐ
class Pipe {
  constructor() {
    this.q = [];
    this.n = 0;
    this.w = null;
    this.dead = false;
  }
  push(b) {
    this.q.push(b);
    this.n += b.length;
    this.go();
  }
  end() {
    this.dead = true;
    this.go();
  }
  go() {
    const w = this.w;
    if (!w) return;
    if (this.n >= w.n) {
      this.w = null;
      const o = new Uint8Array(w.n);
      let i = 0;
      while (i < w.n) {
        const b = this.q[0],
          k = Math.min(b.length, w.n - i);
        o.set(b.subarray(0, k), i);
        i += k;
        if (k === b.length) this.q.shift();
        else this.q[0] = b.subarray(k);
      }
      this.n -= w.n;
      w.y(o);
    } else if (this.dead) {
      this.w = null;
      w.x(Error('切れました'));
    }
  }
  take(n) {
    return new Promise((y, x) => {
      this.w = { n, y, x };
      this.go();
    });
  }
}
function send(d) {
  if (!live || ws.readyState !== 1) return;
  put(d);
  const n = W.seal();
  if (n > 0) {
    const b = got(n);
    for (let i = 0; i < b.length; i += 60000) ws.send(b.subarray(i, i + 60000));
  }
}
const u8 = (...a) => new Uint8Array(a),
  lo = (v) => v & 255,
  hi = (v) => (v >> 8) & 255;
// 線が切れても、「はい」が押されるまで自分でつなぎ直す
let shown = '';
const retry = () => {
  if (keep) {
    const [h, c] = keep;
    keep = null;
    connect(h, c);
  }
};
const num = (f) => {
  const n = String(new DataView(f.buffer).getUint32(0) % 1000000).padStart(6, '0');
  return n.slice(0, 3) + ' ' + n.slice(3);
};
// code は登録のコード（相手の指紋 32 と合言葉 32）。相手の画面で「はい」が押され、本物の会話が始まってから初めて保存する
// 携帯の画面を消すと線は切れる。戻ってきたら自分でつなぎ直す。見ている最中に切れたときは、30 秒以上続いていたら 1 度だけ（2 つの窓で取り合わないため）
// 自分でつなぎ直すときは、間をあけながら 6 回まで（電波が戻るまで待つ）。rx＝最後に何か届いた時刻
// 相手が黙っていると、ブラウザは閉じ終わるのを長く待つ。こちらでは、その場で切れたことにする
const kill = (s) => {
  try {
    s.close();
  } catch {}
  s.onclose && s.onclose();
};
let back = null,
  quit = false,
  since = 0,
  tries = 0,
  rx = 0,
  auto = false,
  agt = 0;
const GAP = [700, 1500, 3000, 5000, 8000, 12000],
  again = () => {
    clearTimeout(agt);
    if (back && !document.hidden) {
      const h = back;
      back = null;
      auto = true;
      connect(h);
    }
  };
addEventListener('online', again);
setInterval(() => {
  if (live && ws && ws.readyState === 1 && Date.now() - rx > 16000) kill(ws);
}, 3000); // 相手は変化が無くても 5 秒ごとに送ってくる。来なければ、相手か途中が落ちている
// 隠れたまま 1 分たったら、線を閉じて相手も休ませる（戻れば自分でつなぐ）。音を聴いている間と、ファイルの受け渡し中は続ける
let hidt = 0;
document.addEventListener('visibilitychange', () => {
  clearTimeout(hidt);
  rx = Date.now();
  const f = () => {
    if (!document.hidden || !live) return;
    if (busy || (snd && ac && ac.state === 'running')) hidt = setTimeout(f, 60000);
    else ws.close();
  };
  if (document.hidden) hidt = setTimeout(f, 60000);
});
// つなげなかった理由。外からの扉のしるしが切れていたら、開き直して指紋を確かめてもらう
async function whynot(t) {
  if (!navigator.onLine) return 'ネットにつながっていません';
  try {
    const r = await fetch('manifest.json', { redirect: 'manual', cache: 'no-store' });
    if (r.type === 'opaqueredirect') {
      setTimeout(() => location.reload(), 1200);
      return '時間がたったので、もう一度指紋を確かめます…';
    }
  } catch {
    return 'サーバーに届きません。電波を確かめてください';
  }
  return t;
}
// 相手まで線を引き、鍵で互いに本物と確かめる。key は相手の鍵（使ったら消す）。ck は、待っている間に別の相手を開いていたら投げる
async function dial(path, key, ck, why) {
  const u = new URL('ws/' + path, location.href);
  u.protocol = 'wss:';
  u.hash = u.search = '';
  const pipe = new Pipe(),
    s = (ws = new WebSocket(u)),
    t = setTimeout(() => kill(s), 14000);
  s.binaryType = 'arraybuffer';
  try {
    await new Promise((y, x) => {
      s.onopen = y;
      s.onclose = s.onerror = () => x(Error());
    });
  } catch {
    clearTimeout(t);
    ck();
    throw Object.assign(Error(await whynot(why.far)), { far: true }); // つなぎ直してよい断られ方
  }
  s.onmessage = (e) => pipe.push(new Uint8Array(e.data));
  s.onclose = s.onerror = () => pipe.end();
  ck();
  put(key);
  key.fill(0);
  const refused = () => {
      throw Error(why.no);
    },
    fake = '相手が本物と確かめられないので、やめました';
  let n = W.start();
  if (n < 0) throw Error('始められません');
  s.send(got(n));
  const r1 = await pipe.take(W.sizes(0)).catch(refused);
  ck();
  put(r1);
  n = W.step();
  if (n <= 0) throw Error(fake);
  s.send(got(n));
  const r2 = await pipe.take(W.sizes(1)).catch(refused);
  ck();
  put(r2);
  if (W.step() !== 0) throw Error(fake);
  clearTimeout(t);
  return pipe;
}
// 次の 1 通を受け取り、暗号を開ける
async function letter(pipe, ck) {
  const h = await pipe.take(4),
    l = new DataView(h.buffer).getUint32(0, true);
  if (l > W.sizes(2)) throw Error('届いた物がおかしいので切りました');
  const e = await pipe.take(l + 16);
  ck();
  put(e);
  const n = W.open();
  if (n < 0) throw Error('途中で書きかえられた疑いがあるので切りました');
  return got(n);
}
let until = 0,
  wait = 0,
  keep = null;
async function connect(host, code) {
  const self = auto;
  auto = false;
  if (!self) tries = 0;
  // 自分でつなぎ直すときは、見ていた画面を覚えておく（1 回でつながらなくても忘れない）
  if (!self) want1 = null;
  else if (scrs > 1) want1 = scrn;
  scrs = 0;
  $('#scr').hidden = true;
  back = null;
  clearTimeout(agt);
  clearTimeout(wait);
  quit = false;
  const my = ++gen,
    ck = () => {
      if (my !== gen) throw Error('');
    },
    reg = !!code;
  try {
    ws && ws.close();
  } catch {}
  live = false;
  $('#list').inert = true;
  say((code && shown) || 'つないでいます…');
  let up = false,
    seen1 = false;
  try {
    const p = code || (await kv('get', 'p:' + host));
    if (!p) throw Error('この端末はまだ登録されていません');
    const id = await me();
    ck();
    const pipe = await dial(encodeURIComponent(host), code ? code.slice() : await open(p), ck, {
      far: '相手の機械に届きません。電源を確かめてください',
      no: '断られました。登録し直すか、端末の時計を確かめてください',
    });
    if (reg)
      say(
        (shown =
          'この端末の番号は ' +
          num(id) +
          ' です。相手の画面にも同じ番号が出ていたら「はい」を押してください。この画面は閉じても構いません（閉じたら、押したあとでもう一度リンクを開いてください）'),
      );
    for (;;) {
      const m = await letter(pipe, ck);
      rx = Date.now();
      if (m[0] === 4)
        throw Error(
          '相手の画面で「いいえ」が押されました。登録するときは、新しいコードを出してください',
        );
      if (code) {
        const r = code.slice();
        if (W.fresh() !== 32) throw Error('登録できません');
        r.set(got(32), 32);
        await kv('put', 'p:' + host, await wrap(r));
        r.fill(0);
        code.fill(0);
        code = null;
      }
      if (m[0] === 3) {
        live = true;
        up = false;
        $('#list').inert = false;
        $('#view').hidden = true;
        $('#home').hidden = false;
        say(new TextDecoder().decode(m.subarray(1)));
        continue;
      }
      if (m[0] === 2 || m[0] === 10 || m[0] === 11)
        send(new Uint8Array([0x20, ...m.subarray(1, 5)]));
      if (!up) {
        live = up = true;
        busy = false;
        if (game) requestAnimationFrame(pads);
        ar = null;
        stage.style.cursor = '';
        $('#ar').hidden = true;
        asked = '';
        then = null;
        theirs = false;
        drop1('途中で切れました');
        since = Date.now();
        tries = 0;
        seen1 = true;
        $('#list').inert = true;
        keepview = self ? { w: cv.width, h: cv.height, z, px, py, until: Date.now() + 5000 } : null;
        $('#home').hidden = true;
        $('#view').hidden = false;
        say('');
      }
      line = line
        .then(() => my === gen && draw(m))
        .catch((e) => {
          console.error(e);
          my === gen && ws.close();
        });
    }
  } catch (e) {
    if (my === gen) {
      mods(true);
      try {
        ws && ws.close();
      } catch {}
      live = false;
      drop1('途中で切れました');
      ac && ac.suspend().catch(() => 0);
      $('#view').hidden = true;
      $('#home').hidden = false;
      $('#list').inert = false;
      document.title = 'つなぐ';
      const more = reg && !up && code && Date.now() < until && shown;
      say(
        quit
          ? ''
          : more
            ? shown
            : reg && !up && e.message === '切れました'
              ? '登録されませんでした（時間切れです）。新しいコードを出してください'
              : e.message,
      );
      if (more && !e.message.includes('いいえ')) {
        keep = [host, code];
        wait = setTimeout(retry, document.hidden ? 1500 : 2500);
      } else if (reg && e.message.includes('いいえ')) say(e.message);
      list().catch(() => 0);
      const cut1 = e.message === '切れました';
      if (
        (!reg || seen1) &&
        !quit &&
        tries < GAP.length &&
        (seen1
          ? cut1 && (document.hidden || Date.now() - since > 30000)
          : self && (e.far || cut1)) &&
        !e.message.includes('指紋')
      ) {
        back = host;
        say('つなぎ直します…' + (tries > 1 ? '（' + tries + ' 回目）' : ''));
        agt = setTimeout(again, GAP[tries++]);
      } else {
        if (game) gameset(false);
        fullset(false);
      }
    }
  }
  return up;
}
// 矢印: 相手が場所と形を別に送って来るとき。マウスなら、この端末の矢印の形を同じにする（手元で動くので遅れない）。指のときは絵の上に重ねる
let ar = null;
function arrow(m) {
  const v = new DataView(m.buffer, m.byteOffset);
  if (m[0] === 8) {
    if (ar) {
      ar.x = v.getInt16(1, true);
      ar.y = v.getInt16(3, true);
      ar.on = m[5] === 1;
      spot();
    }
    return;
  }
  const [hx, hy, w, h] = [1, 3, 5, 7].map((i) => v.getUint16(i, true)),
    c = $('#ar');
  if (!w || !h || w > 256 || h > 256 || m.length !== 9 + w * h * 4) return;
  c.width = w;
  c.height = h;
  c.getContext('2d').putImageData(new ImageData(new Uint8ClampedArray(m.slice(9)), w, h), 0, 0);
  ar = { x: 0, y: 0, on: false, ...ar, hx, hy };
  let u = '';
  if (w <= 128 && h <= 128)
    u = `url(${c.toDataURL()}) ${Math.min(hx, w - 1)} ${Math.min(hy, h - 1)},default`;
  stage.style.cursor = u || 'default';
  spot();
}
function spot() {
  const c = $('#ar');
  c.hidden = !ar || !ar.on || !touch;
  if (!c.hidden) {
    const k = Math.max(z, 0.5);
    c.style.transform = `translate(${px + ar.x * z - ar.hx * k}px,${py + ar.y * z - ar.hy * k}px) scale(${k})`;
  }
}
