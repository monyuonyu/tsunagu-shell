'use strict';
// いちばん下の道具と、鍵の置き場（IndexedDB・指紋で開く）。
// app/ のファイルは、crates/web/src/lib.rs の並びのとおりに 1 本につないで配る（名前はどこからも見える）
// 暗号は core.wasm の中だけ。ここは、運ぶ・描く・押した物を伝える
const $ = (q) => document.querySelector(q),
  cv = $('#cv'),
  g = cv.getContext('2d', { alpha: false }),
  stage = $('#stage'),
  kb = $('#kb');
let W,
  ws,
  live = false,
  gen = 0;
const say = (t) => ($('#msg').textContent = t);
async function core() {
  const r = await WebAssembly.instantiate(await (await fetch('core.wasm')).arrayBuffer(), {
    js: {
      random: (p, n) => {
        const m = new Uint8Array(W.memory.buffer, p, n);
        for (let i = 0; i < n; i += 65536)
          crypto.getRandomValues(m.subarray(i, Math.min(n, i + 65536)));
        return 1;
      },
      now: () => Date.now() / 1000,
    },
  });
  W = r.instance.exports;
}
function put(d) {
  const p = W.buf(d.length);
  new Uint8Array(W.memory.buffer, p, d.length).set(d);
}
function got(n) {
  return new Uint8Array(W.memory.buffer, W.at(), n).slice();
}
// ── 鍵の置き場。種は、取り出せない鍵で包んで IndexedDB に置く
const db = () =>
  new Promise((y, n) => {
    const r = indexedDB.open('screen', 1);
    r.onupgradeneeded = () => r.result.createObjectStore('k');
    r.onsuccess = () => y(r.result);
    r.onerror = () => n(r.error);
  });
const kv = async (m, k, v) => {
  const d = await db();
  return new Promise((y, n) => {
    const t = d.transaction('k', m === 'get' ? 'readonly' : 'readwrite'),
      q = m === 'get' ? t.objectStore('k').get(k) : t.objectStore('k').put(v, k);
    t.oncomplete = () => {
      y(q.result);
      d.close();
    };
    t.onabort = () => {
      n(t.error);
      d.close();
    };
  });
};
// 「開くときに指紋」が入なら、包む鍵は端末に置かず、指紋（パスキーの PRF）を通すたびに作る。端末の中の記録だけを写されても開けない
let kek = null,
  left = 0,
  wtime = 60000;
document.addEventListener('visibilitychange', () => {
  if (document.hidden) left = Date.now();
  else if (Date.now() - left > 300000) kek = null;
}); // 5 分より長く離れたら、もう一度指紋
const PRF = (s) => ({ prf: { eval: { first: s } } }),
  rand = (n) => crypto.getRandomValues(new Uint8Array(n)),
  mk = async (b) =>
    crypto.subtle.deriveKey(
      {
        name: 'HKDF',
        hash: 'SHA-256',
        salt: new Uint8Array(32),
        info: new TextEncoder().encode('tsunagu lock 1'),
      },
      await crypto.subtle.importKey('raw', b, 'HKDF', false, ['deriveKey']),
      { name: 'AES-GCM', length: 256 },
      false,
      ['encrypt', 'decrypt'],
    );
async function finger(l) {
  let c;
  try {
    c = await navigator.credentials.get({
      publicKey: {
        challenge: rand(32),
        rpId: location.hostname,
        allowCredentials: [{ type: 'public-key', id: l.id }],
        userVerification: 'required',
        timeout: wtime,
        extensions: PRF(l.salt),
      },
    });
  } catch (e) {
    throw Error(
      e.name === 'NotAllowedError' ? '指紋の確認をやめました' : '指紋の確認ができませんでした',
    );
  }
  const f = c.getClientExtensionResults().prf;
  if (!f || !f.results || !f.results.first) throw Error('この端末では、指紋から鍵を作れません');
  return mk(f.results.first);
}
async function boxkey() {
  const l = await kv('get', 'lock');
  if (l) {
    if (!kek) {
      say('指紋で開いてください');
      kek = await finger(l);
      say('');
    }
    return kek;
  }
  let k = await kv('get', 'w');
  if (!k) {
    k = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, [
      'encrypt',
      'decrypt',
    ]);
    await kv('put', 'w', k);
  }
  return k;
}
async function seal(k, d) {
  const iv = rand(12);
  return { iv, d: await crypto.subtle.encrypt({ name: 'AES-GCM', iv }, k, d) };
}
async function wrap(d) {
  return seal(await boxkey(), d);
}
async function open(o) {
  return new Uint8Array(
    await crypto.subtle.decrypt({ name: 'AES-GCM', iv: o.iv }, await boxkey(), o.d),
  );
}
// 入・切の切り替え: 全部を開き、新しい鍵で包み直して、まとめて 1 度で置きかえる（途中で止まれば元のまま）
async function lockset(on) {
  await me();
  const old = await boxkey();
  let l = null,
    k;
  if (on) {
    const id = rand(16),
      salt = rand(32);
    let c;
    try {
      c = await navigator.credentials.create({
        publicKey: {
          challenge: rand(32),
          rp: { id: location.hostname, name: '画面の遠隔操作' },
          user: { id, name: 'この端末の鍵', displayName: 'この端末の鍵' },
          pubKeyCredParams: [
            { type: 'public-key', alg: -7 },
            { type: 'public-key', alg: -257 },
          ],
          authenticatorSelection: {
            authenticatorAttachment: 'platform',
            residentKey: 'required',
            userVerification: 'required',
          },
          timeout: 60000,
          extensions: PRF(salt),
        },
      });
    } catch (e) {
      throw Error(e.name === 'NotAllowedError' ? '登録をやめました' : 'この端末では使えません');
    }
    l = { id: c.rawId, salt };
    k = await finger(l);
  } else
    k = await crypto.subtle.generateKey({ name: 'AES-GCM', length: 256 }, false, [
      'encrypt',
      'decrypt',
    ]);
  const d = await db(),
    all = await new Promise((y, n) => {
      const o = d.transaction('k').objectStore('k'),
        q = o.getAllKeys(),
        v = o.getAll();
      v.onsuccess = () => y(q.result.map((n, i) => [n, v.result[i]]));
      v.onerror = () => n(v.error);
    }),
    nw = [];
  for (const [n, v] of all)
    if (n === 'me' || /^[ps]:/.test(n)) {
      const x = new Uint8Array(
        await crypto.subtle.decrypt({ name: 'AES-GCM', iv: v.iv }, old, v.d),
      );
      nw.push([n, await seal(k, x)]);
      x.fill(0);
    }
  await new Promise((y, n) => {
    const t = d.transaction('k', 'readwrite'),
      o = t.objectStore('k');
    for (const [a, v] of nw) o.put(v, a);
    if (on) {
      o.put(l, 'lock');
      o.delete('w');
    } else {
      o.delete('lock');
      o.put(k, 'w');
    }
    t.oncomplete = y;
    t.onabort = () => n(t.error);
  });
  d.close();
  kek = on ? k : null;
}
async function me() {
  let s = await kv('get', 'me');
  if (!s) {
    const d = crypto.getRandomValues(new Uint8Array(64));
    s = await wrap(d);
    d.fill(0);
    await kv('put', 'me', s);
  }
  const d = await open(s);
  put(d);
  d.fill(0);
  if (W.load() !== 32) throw Error('鍵を読めません');
  return got(32);
}
