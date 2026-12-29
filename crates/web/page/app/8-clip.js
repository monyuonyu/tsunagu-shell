// クリップボードとファイル
// ── クリップボード（文字とファイル）。渡すのは、ボタンを押したとき・Ctrl＋C や Ctrl＋V を打ったとき・ファイルを落としたときだけ
// ブラウザが文字を読ませない・書かせないときは、窓を出して手で写してもらう。相手のファイルは、ブラウザからクリップボードに入れられないので保存する
let asked = '',
  tt = 0,
  then = null,
  theirs = false,
  busy = false;
const LIM = 262144,
  toast = (t, ms = 3500) => {
    const e = $('#toast');
    e.textContent = t;
    e.hidden = false;
    clearTimeout(tt);
    tt = setTimeout(() => (e.hidden = true), ms);
  },
  size = (n) =>
    n < 1024
      ? n + ' B'
      : n < 1048576
        ? (n / 1024).toFixed(0) + ' KB'
        : n < 1073741824
          ? (n / 1048576).toFixed(1) + ' MB'
          : (n / 1073741824).toFixed(2) + ' GB';
function box(t, v, ro, label, f) {
  $('#ct').textContent = t;
  const x = $('#cx');
  x.value = v;
  x.readOnly = ro;
  $('#cy').textContent = label;
  $('#cy').onclick = () => f(x);
  $('#clip').open || $('#clip').showModal();
  ro ? $('#cy').focus() : x.focus();
}
$('#cn').onclick = () => $('#clip').close();
$('#clip').addEventListener('close', () => {
  $('#cx').value = '';
  if (!touch) ($('#term').hidden ? kb : $('#tk')).focus({ preventScroll: true });
});
const num64 = (o, i, n) => new DataView(o.buffer).setBigUint64(i, BigInt(n), true),
  paste = () => {
    key(17, 1);
    tap(86);
    key(17, 0);
  };
// コピー: 相手で選んでいる物をコピーさせて、この端末へ。Ctrl＋C ではなく Ctrl＋Insert を使う（黒い画面で、動いている物を止めないため）。新しくコピーされなければ、前からある物をもらう
const want = (a = 'tap') => {
    asked = a;
    send(u8(0x18));
  },
  copy = () => {
    mods(true);
    asked = 'copy';
    toast('コピーしています…', 4000);
    send(u8(0x18, 1));
    key(17, 1);
    tap(45);
    key(17, 0);
  };
function putclip(t, f) {
  const b = new TextEncoder().encode(t);
  if (!b.length) return toast('送る文字がありません');
  if (b.length > LIM) return toast('長すぎて送れません（約 8 万字まで）');
  const o = new Uint8Array(b.length + 1);
  o[0] = 0x17;
  o.set(b, 1);
  then = f || null;
  theirs = false;
  send(o);
}
// 画像は、必ず画面に描き直した PNG にして渡す（相手が開くのは決まった形だけ。元のファイルに付いていた場所などの情報も落ちる）
async function givepic(b, f) {
  if (busy) return toast('いま別の物を渡しています');
  toast('画像を送っています…', 9000);
  const i = await createImageBitmap(b),
    c = document.createElement('canvas');
  c.width = i.width;
  c.height = i.height;
  c.getContext('2d').drawImage(i, 0, 0);
  i.close();
  const p = new Uint8Array(
      await (await new Promise((y) => c.toBlob(y, 'image/png'))).arrayBuffer(),
    ),
    n = new TextEncoder().encode('画像.png'),
    o = new Uint8Array(9 + n.length),
    s = ws;
  busy = true;
  theirs = false;
  o[0] = 0x19;
  num64(o, 1, p.length);
  o.set(n, 9);
  send(o);
  for (let k = 0; k < p.length; k += 131072) {
    while (s.bufferedAmount > 1048576 && s === ws && live)
      await new Promise((r) => setTimeout(r, 8));
    if (s !== ws || !live) {
      busy = false;
      return;
    }
    const d = p.subarray(k, k + 131072),
      q = new Uint8Array(d.length + 1);
    q[0] = 0x1a;
    q.set(d, 1);
    send(q);
  }
  then = f || null;
  send(u8(0x1b, 1));
}
async function getpic(n, a) {
  if (busy) return;
  busy = true;
  try {
    const v = [];
    for (let k = 0; k < n; k += 1048576) v.push(await part(65535, k));
    const b = new Blob(v, { type: 'image/png' });
    if (b.size !== n) throw Error('途中で変わりました');
    try {
      await navigator.clipboard.write([new ClipboardItem({ 'image/png': b })]);
      toast('画像をこの端末にコピーしました');
    } catch {
      if (a === 'key') toast('相手で画像をコピーしました');
      else {
        const u = URL.createObjectURL(b),
          l = document.createElement('a');
        l.href = u;
        l.download = '画像.png';
        l.click();
        setTimeout(() => URL.revokeObjectURL(u), 60000);
        toast('この端末のクリップボードに入れられないので、画像を保存しました');
      }
    }
  } catch (e) {
    toast(e.message);
  }
  busy = false;
}
async function give(f) {
  let t;
  try {
    const l = navigator.clipboard.read ? await navigator.clipboard.read() : [],
      i = l.find(
        (i) => i.types.some((t) => t.startsWith('image/')) && !i.types.includes('text/plain'),
      );
    if (i) {
      const b = await i.getType(i.types.find((t) => t.startsWith('image/')));
      return givepic(b, f).catch(() => {
        busy = false;
        toast('その画像は開けません');
      });
    }
  } catch {}
  try {
    t = await navigator.clipboard.readText();
  } catch {
    return box('送る文字を、ここに貼り付けてください。', '', false, '送る', (x) => {
      putclip(x.value, f);
      $('#clip').close();
    });
  }
  putclip(t, f);
}
// ファイルを送る。詰まらせないよう、送り出しが追いつくのを待ちながら
async function putfiles(fs, f) {
  if (busy) return toast('いま別のファイルを渡しています');
  const all = fs.reduce((n, x) => n + x.size, 0),
    s = ws;
  if (all > 4294967296) return toast('一度に送れるのは 4 GB までです');
  busy = true;
  theirs = false;
  try {
    let done = 0;
    for (const x of fs) {
      const n = new TextEncoder().encode(x.path1 ? x.path1.slice(-480) : x.name.slice(0, 120)),
        o = new Uint8Array(9 + n.length);
      o[0] = 0x19;
      num64(o, 1, x.size);
      o.set(n, 9);
      send(o);
      for (let i = 0; i < x.size; i += 131072) {
        while (s.bufferedAmount > 1048576 && s === ws && live)
          await new Promise((r) => setTimeout(r, 8));
        if (s !== ws || !live) throw Error('途中で切れました');
        const d = new Uint8Array(await x.slice(i, i + 131072).arrayBuffer()),
          p = new Uint8Array(d.length + 1);
        p[0] = 0x1a;
        p.set(d, 1);
        send(p);
        done += d.length;
        toast(`送っています ${Math.floor((done * 100) / all)}%（${size(all)}）`, 9000);
      }
    }
    then = f || null;
    send(u8(0x1b));
  } catch (e) {
    busy = false;
    toast(
      e.name === 'NotFoundError' || e.name === 'NotReadableError'
        ? '読めないファイルかフォルダーです'
        : e.message,
    );
  }
}
// ファイルをもらう。1 MB ずつ、4 つまで先に頼む
let wait1 = new Map(),
  came1 = 0;
const drop1 = (t) => {
  const l = [...wait1.values()];
  wait1.clear();
  for (const [, x] of l) x(Error(t));
}; // 時間切れは、最後に何か届いてから数える（遅い線でも、進んでいる間は待つ）
function part(i, at) {
  return new Promise((y, x) => {
    const key = i + ':' + at,
      me1 = [y, x];
    if (!wait1.size) came1 = Date.now();
    wait1.set(key, me1);
    const look = () => {
      if (wait1.get(key) !== me1) return;
      const d = 30000 - (Date.now() - came1);
      if (d > 0) setTimeout(look, d);
      else {
        wait1.delete(key);
        x(Error('返事がありません'));
      }
    };
    const o = new Uint8Array(11);
    o[0] = 0x1c;
    o[1] = lo(i);
    o[2] = hi(i);
    num64(o, 3, at);
    send(o);
    setTimeout(look, 30000);
  });
}
async function save(fs) {
  if (busy) return toast('いま別のファイルを渡しています');
  busy = true;
  const all = fs.reduce((n, f) => n + f.n, 0);
  let done = 0;
  try {
    for (const [i, f] of fs.entries()) {
      const a = [],
        M = 1048576;
      for (let at = 0; at < f.n; at += 4 * M) {
        const q = [];
        for (let k = 0; k < 4 && at + k * M < f.n; k++) q.push(part(i, at + k * M));
        for (const b of await Promise.all(q)) {
          a.push(b);
          done += b.length;
        }
        toast(`もらっています ${Math.floor((done * 100) / (all || 1))}%（${size(all)}）`, 9000);
      }
      if (a.reduce((n, b) => n + b.length, 0) !== f.n)
        throw Error('途中で中身が変わりました: ' + f.name);
      const u = URL.createObjectURL(new Blob(a)),
        l = document.createElement('a');
      l.href = u;
      l.download = f.name;
      l.click();
      setTimeout(() => URL.revokeObjectURL(u), 60000);
    }
    toast('ダウンロードに保存しました');
  } catch (e) {
    toast(e.message);
  }
  wait1.clear();
  busy = false;
}
async function clip(m) {
  const k = m[0] === 5 ? m[1] : 0,
    v = new DataView(m.buffer);
  if (m[0] === 6 || m[0] === 7) {
    const i = v.getUint16(1, true);
    if (m[0] === 7) {
      for (const [q, [, x]] of wait1)
        if (q.startsWith(i + ':')) {
          wait1.delete(q);
          x(Error('そのファイルを読めません'));
        }
      return;
    }
    const q = i + ':' + v.getBigUint64(3, true),
      w = wait1.get(q);
    came1 = Date.now();
    if (w) {
      wait1.delete(q);
      w[0](m.slice(11));
    }
    return;
  }
  const f = then,
    a = asked;
  if (k === 2 || k === 3 || k === 4 || k === 9) {
    then = null;
    busy = false;
    if (k === 9)
      return toast('相手が受け取れませんでした: ' + new TextDecoder().decode(m.subarray(2)), 6000);
    if (k === 3) return toast('いまの欄に打ち込みました（改行は除きました）');
    if (f) {
      f();
      toast('貼り付けました', 1500);
    } else
      toast(
        k === 4
          ? '相手のクリップボードにファイルを入れました（Ctrl＋V で貼り付け）'
          : '相手のクリップボードに入れました（Ctrl＋V で貼り付け）',
      );
    return;
  }
  if (!a) {
    then = null;
    return k === 0 ? toast('入れられませんでした。もう一度押してください') : 0;
  }
  asked = '';
  if (k === 7) return a === 'copy' ? want('old') : 0;
  theirs = true;
  if (k === 10) {
    getpic(Number(v.getBigUint64(2, true)), a);
    return;
  } // 待たない（中身の返事は、この後ろに並んで届く）
  if (k === 6) return a === 'key' ? 0 : toast('文字でもファイルでもない物なので、もらえません');
  if (k === 8) return toast('渡せる物がありません（大きすぎるフォルダーは 2 GB まで）');
  if (k === 5) {
    const fs = new TextDecoder()
        .decode(m.subarray(4))
        .split('\n')
        .filter(Boolean)
        .map((l) => {
          const [n, s] = l.split('\t');
          return { name: n, n: +s };
        }),
      sk = v.getUint16(2, true),
      dir = fs.some((f) => f.n < 0);
    if (!dir && a === 'zip') {
      save(fs);
      return;
    } // 待たない（中身の返事は、この後ろに並んで届く）
    const all = fs.reduce((n, f) => n + f.n, 0);
    if (all > 2147483648) return toast('大きすぎます（ブラウザでもらえるのは 2 GB まで）');
    return box(
      `相手がコピーした${dir ? '物' : 'ファイル'}です（${fs.length} 個${dir ? '。フォルダーは zip にして渡します' : '、' + size(all)}${sk ? '。渡せない ' + sk + ' 個は除きます' : ''}）`,
      fs.map((f) => f.name + (f.n < 0 ? '（フォルダー）' : '')).join('\n'),
      true,
      '保存',
      () => {
        $('#clip').close();
        if (!dir) return save(fs);
        asked = 'zip';
        send(u8(0x18));
        toast('フォルダーをまとめています…', 60000);
      },
    );
  }
  const t = k === 1 ? new TextDecoder().decode(m.subarray(2)) : '';
  if (!t) return a === 'key' ? 0 : toast('もらえる文字がありません');
  try {
    await navigator.clipboard.writeText(t);
    toast(
      a === 'old'
        ? '選んでいる物が無いようなので、相手で前にコピーした物をもらいました'
        : 'この端末にコピーしました',
      a === 'old' ? 4500 : 2000,
    );
  } catch {
    if (a === 'key')
      return toast('相手でコピーしました。この端末にも要るときは「もらう」を押してください');
    box('相手のクリップボードの文字です。', t, true, 'コピー', async (x) => {
      x.select();
      try {
        await navigator.clipboard.writeText(t);
      } catch {
        document.execCommand('copy');
      }
      $('#clip').close();
      toast('この端末にコピーしました');
    });
  }
}
// Ctrl＋V: 手元のクリップボードを相手に入れてから貼る。最後にコピーしたのが相手の中なら、そのまま相手の Ctrl＋V にする
kb.addEventListener('paste', (e) => {
  if (!live) return;
  e.preventDefault();
  e.stopPropagation();
  for (const c of [17, 91, 93]) if (downs.delete(c)) key(c, 0);
  const d = e.clipboardData,
    fs = [...d.files],
    t = d.getData('text/plain');
  if (fs.length === 1 && fs[0].type.startsWith('image/') && !t && /^image\./.test(fs[0].name))
    givepic(fs[0], paste).catch(() => {
      busy = false;
      toast('その画像は開けません');
    });
  else if (fs.length && !t) putfiles(fs, paste);
  else if (t) putclip(t, paste);
  else paste();
});
$('#pick').onchange = (e) => {
  const fs = [...e.target.files];
  e.target.value = '';
  if (fs.length) putfiles(fs);
};
addEventListener('focus', () => (theirs = false));
stage.addEventListener('dragover', (e) => e.preventDefault()); // フォルダーを落としたら、中を全部たどって「フォルダー/中/ファイル」の名前で送る
async function walk(e, p, o) {
  if (o.length > 20000) throw Error('多すぎます（2 万個まで）');
  if (e.isFile) {
    const f = await new Promise((y, n) => e.file(y, n));
    o.push(Object.defineProperty(f, 'path1', { value: p + f.name }));
  } else if (e.isDirectory) {
    const r = e.createReader();
    for (;;) {
      const l = await new Promise((y, n) => r.readEntries(y, n));
      if (!l.length) break;
      for (const x of l) await walk(x, p + e.name + '/', o);
    }
  }
}
stage.addEventListener('drop', async (e) => {
  e.preventDefault();
  if (!live) return;
  const es = [...e.dataTransfer.items]
      .map((i) => i.webkitGetAsEntry && i.webkitGetAsEntry())
      .filter(Boolean),
    fs = [...e.dataTransfer.files];
  if (!es.some((e) => e.isDirectory)) {
    if (fs.length) putfiles(fs);
    return;
  }
  try {
    const o = [];
    toast('中を調べています…');
    for (const x of es) await walk(x, '', o);
    o.length ? putfiles(o) : toast('空のフォルダーです');
  } catch (x) {
    toast(x.message || '読めませんでした');
  }
});
setInterval(() => send(u8(0x10, ...last)), 15000);
setInterval(() => {
  if (downs.size || M.size || BD.size) send(u8(0x1d));
}, 1000); // 押している間だけの合図。途切れたら相手が離す
let last = [0, 0, 0, 0];
const s0 = send;
send = (d) => {
  if (d[0] === 0x10) last = [...d.subarray(1, 5)];
  s0(d);
};
