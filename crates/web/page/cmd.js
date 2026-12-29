'use strict';
// 命令（文字の画面）。相手は、画面とは別に登録した tsh の待つ側。やり取りの形は crates/shell/src/wire.rs と同じ
const tv = $('#tv'),
  tk = $('#tk');
let tgr = null,
  sc = null,
  tlive = false,
  ctl = false,
  fz = +(localStorage.getItem('fz') || 13),
  drawn = 0,
  seen = 0,
  code = null,
  leave = null,
  bye = false;
const rawput = (d) => {
    put(d);
    const n = W.seal();
    if (n > 0) {
      const b = got(n);
      for (let i = 0; i < b.length; i += 60000) ws.send(b.subarray(i, i + 60000));
    }
  },
  sput = (d) => {
    if (tlive && ws.readyState === 1) rawput(d);
  },
  typed = (s) => {
    if (!s) return;
    const b = new TextEncoder().encode(s);
    for (let i = 0; i < b.length; i += 32768) {
      const o = new Uint8Array(Math.min(32768, b.length - i) + 1);
      o[0] = 0x21;
      o.set(b.subarray(i, i + 32768), 1);
      sput(o);
    }
  };
let total = 0,
  calm = 0;
function paint() {
  drawn = 0;
  if (!tgr) return;
  const n = tgr.gone + tgr.back.length,
    fast = n - total > 400 && !tgr.alt && sc.stick;
  total = n;
  sc.draw(tgr, fast);
  clearTimeout(calm);
  if (fast) calm = setTimeout(later, 250);
}
const later = () => (drawn ||= requestAnimationFrame(paint)); // 大量に流れている間は、見えている行だけを描く。落ち着いたら、さかのぼれる分も作る
function measure() {
  tv.style.fontSize = fz + 'px';
  const p = document.createElement('span');
  p.textContent = 'M'.repeat(50);
  tv.append(p);
  const w = p.getBoundingClientRect().width / 50;
  p.remove();
  tv.style.setProperty('--w2', w * 2 + 'px');
  return [
    Math.max(2, Math.floor((tv.clientWidth - 14) / w)),
    Math.max(2, Math.floor((tv.clientHeight - 8) / (fz * 1.3))),
  ];
}
function fitterm() {
  if (!tgr || $('#term').hidden) return;
  const [c, r] = measure();
  if (c !== tgr.cols || r !== tgr.rows) {
    tgr.size(c, r);
    sput(u8(0x22, lo(c), hi(c), lo(r), hi(r)));
  }
  later();
}
new ResizeObserver(() => fitterm()).observe(tv);
const FAR = {
    far: '相手の機械に届きません。命令の待ち受けが動いているか確かめてください',
    no: '断られました。相手の機械で、この端末の鍵を命令用に許しているか確かめてください',
  },
  FRESH = new Uint8Array(8).fill(255),
  MINE = '携帯',
  nap = (ms) => new Promise((y) => setTimeout(y, ms));
// 1 つ頼んで、返事を最後まで受け取る。古い相手（残る端末を知らない）は何も言わずに切るので null
async function asking(line, d) {
  const pipe = await line();
  rawput(d);
  const td = new TextDecoder();
  let text = '',
    ok = false;
  try {
    for (;;) {
      const m = await letter(pipe, () => 0);
      if (m[0] === 0x33) ok = true;
      else if (m[0] === 0x30 || m[0] === 0x31) text += td.decode(m.subarray(1), { stream: true });
      else if (m[0] === 0x32) return { text, code: new DataView(m.buffer).getInt32(1, true) };
    }
  } catch (e) {
    if (ok) throw e;
    return null;
  } finally {
    kill(ws);
  }
}
// 残っている物の一覧から選ぶ。戻りは { n: 呼び名, tty }、やめたら null
function choose(rows, stop) {
  const d = $('#kept'),
    L = $('#keptl');
  return new Promise((y) => {
    let r = null;
    const pick = (n, tty) => {
        r = { n, tty };
        d.close();
      },
      draw = () => {
        L.replaceChildren(
          ...rows.map((x) => {
            const e = document.createElement('div'),
              go = document.createElement('button'),
              no = document.createElement('button'),
              what = document.createElement('small');
            go.textContent = x.n;
            what.textContent = x.s + '・' + x.t + (x.tty ? '' : '　' + x.c);
            go.append(what);
            go.onclick = () => pick(x.n, x.tty);
            const run = x.s === '動いている';
            no.className = 'no';
            no.textContent = run ? '止める' : '消す';
            no.onclick = async () => {
              if (run && !no.dataset.sure) {
                no.dataset.sure = 1;
                no.textContent = '本当に止める';
                return;
              }
              no.disabled = true;
              try {
                await stop(x.n);
                rows = rows.filter((z) => z !== x);
                draw();
              } catch (e) {
                no.textContent = 'だめでした';
              }
            };
            e.append(go, no);
            return e;
          }),
        );
      };
    draw();
    $('#keptn').onclick = () => {
      const has = new Set(rows.map((x) => x.n));
      let n = MINE;
      for (let i = 2; has.has(n); i++) n = MINE + i;
      pick(n, true);
    };
    $('#keptx').onclick = () => d.close();
    d.onclose = () => y(r);
    d.showModal();
  });
}
const keptrows = (t) =>
  t
    .split('\n')
    .map((l) => l.split('\t'))
    .filter((l) => l.length >= 4)
    .map(([n, s, t, c]) => ({ n, s, t, c, tty: c === '（端末）' }));
async function shell(name) {
  const my = ++gen,
    ck = () => {
      if (my !== gen) throw Error('');
    };
  clearTimeout(wait);
  clearTimeout(agt);
  back = null;
  bye = false;
  try {
    ws && ws.close();
  } catch {}
  live = false;
  $('#list').inert = true;
  say('つないでいます…');
  let key = null,
    on = false;
  try {
    const p = await kv('get', 's:' + name);
    if (!p) throw Error('この端末はまだ登録されていません');
    await me();
    ck();
    key = await open(p);
    const line = () => dial(encodeURIComponent(name) + '.sh', key.slice(), ck, FAR),
      r = await asking(line, u8(0x2a));
    ck();
    let to = null;
    if (r) {
      const rows = keptrows(r.text);
      to = { n: MINE, tty: true };
      if (rows.some((x) => x.n !== MINE || !x.tty)) {
        say('');
        to = await choose(rows, async (n) => {
          const b = new TextEncoder().encode(n),
            m = new Uint8Array(b.length + 1);
          m[0] = 0x2b;
          m.set(b, 1);
          const r = await asking(line, m);
          if (!r || r.code) throw Error();
        });
        ck();
        if (!to) {
          bye = true;
          throw Error('');
        }
      }
    }
    on = true;
    await terminal(name, line, to, ck);
  } catch (e) {
    if (my === gen) {
      tlive = false;
      try {
        ws && ws.close();
      } catch {}
      $('#term').hidden = true;
      $('#home').hidden = false;
      $('#list').inert = false;
      $('#toast').hidden = true;
      tgr = null;
      document.title = 'つなぐ';
      say(bye ? '' : e.message);
      list().catch(() => 0);
    }
  } finally {
    key && key.fill(0);
  }
  return on;
}
// 端末を見せる。to があれば残る端末で、切れたら続きからつなぎ直す。終わるときは、わけを投げる
async function terminal(name, line, to, ck) {
  const td = new TextDecoder('utf-8');
  let at = FRESH,
    sure = false,
    lost = 0,
    no = 0;
  for (;;) {
    let why;
    try {
      const pipe = await line();
      if (!tgr) {
        $('#home').hidden = true;
        $('#term').hidden = false;
        $('[data-t=end]').textContent = to ? '離れる' : '終わる';
        say('');
        code = null;
        tv.replaceChildren();
        tgr = new Grid(...measure(), typed);
        sc = new Screen2(tv);
        document.title = to ? to.n : name;
        focusin();
      }
      const [c, r] = [tgr.cols, tgr.rows],
        size = [lo(c), hi(c), lo(r), hi(r)];
      if (to) {
        const n = new TextEncoder().encode(to.n + '\0');
        rawput(new Uint8Array([0x29, 1, ...size, ...at, ...n]));
      } else rawput(new Uint8Array([0x20, 1, ...size]));
      seen = Date.now();
      tlive = !to;
      for (;;) {
        const m = await letter(pipe, ck);
        seen = Date.now();
        let d = null;
        if (m[0] === 0x33) {
          // 番人までつながった。ここから先は、打った物が届く
          tlive = sure = true;
          no = 0;
          if (at === FRESH) at = new Uint8Array(8);
          if (lost) toast('つながりました', 1500);
          lost = 0;
          fitterm();
        } else if (m[0] === 0x35) {
          at = m.slice(1, 9);
          d = m.subarray(10);
        } else if (m[0] === 0x30 || m[0] === 0x31) d = m.subarray(1);
        else if (m[0] === 0x32) {
          await ended(new DataView(m.buffer).getInt32(1, true));
          return;
        }
        if (d) {
          let t = td.decode(d, { stream: true });
          if (to && !to.tty) t = t.replace(/\r?\n/g, '\r\n'); // 端末でない命令の改行
          tgr.write(t);
          if (tgr.title) document.title = tgr.title;
          later();
        }
      }
    } catch (e) {
      why = e;
    }
    ck();
    if (bye || !to || !sure || why.end) throw why;
    tlive = false;
    kill(ws);
    if (why.message === FAR.no && ++no > 5) throw why;
    lost ||= Date.now();
    if (Date.now() - lost > 1800000) throw Error('つながりません。端末は残っています');
    toast('線が切れました。中の物は続いています。つなぎ直しています…', 1800000);
    await nap(Date.now() - lost < 10000 ? 500 : 3000);
    while (document.hidden && !bye) await nap(300); // 見ていない間は、電池を使わない
    ck();
    if (bye) throw Error('');
  }
}
// 終わった。番号が 0 でなければ、読めるように画面を残す
async function ended(c) {
  code = c;
  tlive = false;
  if (c) {
    tgr.write('\r\n\x1b[0;33m終わりました（番号 ' + c + '）。左下のボタンで戻ります\x1b[0m\r\n');
    $('[data-t=end]').textContent = '戻る';
    later();
    ws.close();
    await new Promise((y) => (leave = y));
    leave = null;
  }
  throw Object.assign(Error(c ? '' : '終わりました'), { end: true });
}
// 画面に戻ってきたとき、黙って切れていた線をすぐ見つける
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && tlive && Date.now() - seen > 17000) kill(ws);
});
setInterval(() => {
  if (!tlive) return;
  if (Date.now() - seen > 40000) kill(ws);
  else sput(u8(0x2f));
}, 10000);
const focusin = () => {
    if (!matchMedia('(pointer:coarse)').matches) tk.focus({ preventScroll: true });
  },
  ctlset = (v) => {
    ctl = v;
    const b = $('[data-t=ctrl]');
    b.classList.toggle('on', v);
    b.setAttribute('aria-pressed', v);
  };
const ARROW = {
    ArrowUp: 'A',
    ArrowDown: 'B',
    ArrowRight: 'C',
    ArrowLeft: 'D',
    Home: 'H',
    End: 'F',
  },
  KEYS = {
    Enter: '\r',
    Tab: '\t',
    Escape: '\x1b',
    Backspace: '\x7f',
    Delete: '\x1b[3~',
    Insert: '\x1b[2~',
    PageUp: '\x1b[5~',
    PageDown: '\x1b[6~',
    F1: '\x1bOP',
    F2: '\x1bOQ',
    F3: '\x1bOR',
    F4: '\x1bOS',
    F5: '\x1b[15~',
    F6: '\x1b[17~',
    F7: '\x1b[18~',
    F8: '\x1b[19~',
    F9: '\x1b[20~',
    F10: '\x1b[21~',
    F11: '\x1b[23~',
    F12: '\x1b[24~',
  };
const arrowkey = (k, mod = 0) =>
    mod ? `\x1b[1;${mod + 1}${k}` : (tgr && tgr.app && 'ABCD'.includes(k) ? '\x1bO' : '\x1b[') + k,
  ctrlof = (c) => {
    const u = c.toUpperCase().charCodeAt(0);
    return u >= 64 && u <= 95
      ? String.fromCharCode(u - 64)
      : c === ' '
        ? '\0'
        : c === '?'
          ? '\x7f'
          : null;
  };
let tc = false;
tk.addEventListener('keydown', (e) => {
  if (
    e.isComposing ||
    e.keyCode === 229 ||
    !tlive ||
    e.key === 'Dead' ||
    (e.getModifierState('AltGraph') && e.key.length === 1)
  )
    return;
  const m = (e.shiftKey ? 1 : 0) + (e.altKey ? 2 : 0) + (e.ctrlKey ? 4 : 0);
  if (e.metaKey || (e.ctrlKey && e.shiftKey && /^[cv]$/i.test(e.key))) return;
  if (e.ctrlKey && !e.altKey && e.key === 'c' && String(getSelection())) return;
  let s = null;
  if (ARROW[e.key]) s = arrowkey(ARROW[e.key], m);
  else if (e.key === 'Tab' && e.shiftKey) s = '\x1b[Z';
  else if (KEYS[e.key]) s = (e.altKey ? '\x1b' : '') + KEYS[e.key];
  else if (e.key.length === 1 && (e.ctrlKey || ctl)) {
    s = ctrlof(e.key);
    if (s !== null && e.altKey) s = '\x1b' + s;
  } else if (e.key.length === 1 && e.altKey) s = '\x1b' + e.key;
  if (s === null) return;
  e.preventDefault();
  ctlset(false);
  typed(s);
  bottom();
});
const bottom = () => {
    tv.scrollTop = tv.scrollHeight;
  },
  txt1 = (s) => {
    if (ctl && s && s.length === 1) {
      const c = ctrlof(s);
      ctlset(false);
      if (c !== null) return typed(c);
    }
    typed(s.replace(/\r?\n/g, '\r'));
    bottom();
  };
tk.addEventListener('compositionstart', () => (tc = true));
tk.addEventListener('compositionend', (e) => {
  tc = false;
  txt1(e.data);
  tk.value = '';
});
tk.addEventListener('beforeinput', (e) => {
  if (tc || e.isComposing) return;
  const t = e.inputType;
  if (t === 'deleteContentBackward') {
    e.preventDefault();
    typed('\x7f');
  } else if (t === 'insertLineBreak' || t === 'insertParagraph') {
    e.preventDefault();
    typed('\r');
  } else if (t === 'insertText' || t === 'insertReplacementText') {
    e.preventDefault();
    txt1(e.data || '');
    tk.value = '';
  }
});
tk.addEventListener('input', () => {
  if (!tc) tk.value = '';
});
// 貼り付け: 改行を含む物は、相手がまとめて受ける用意（2004）をしていなければ、1 度たしかめる。中に紛れた制御の文字は捨てる
function pasted(t) {
  t = t.replace(/\r?\n/g, '\r').replace(/[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]/g, '');
  if (!t) return;
  const go = () => typed(tgr.paste ? `\x1b[200~${t}\x1b[201~` : t);
  if (t.includes('\r') && !tgr.paste)
    box(
      '改行が入っています。貼ると、そのまま命令が動くことがあります。',
      t.replace(/\r/g, '\n'),
      true,
      '貼る',
      () => {
        $('#clip').close();
        go();
      },
    );
  else go();
}
tk.addEventListener('paste', (e) => {
  e.preventDefault();
  pasted(e.clipboardData.getData('text/plain'));
});
const tb = $('#tbar');
tb.addEventListener('pointerdown', (e) => {
  if (e.target.closest('button')) e.preventDefault();
});
tb.addEventListener('click', async (e) => {
  const b = e.target.closest('button');
  if (!b) return;
  const c = b.dataset.c,
    t = b.dataset.t;
  if (c !== undefined) {
    const s = /^[A-D]$/.test(c)
      ? arrowkey(c)
      : JSON.parse('"' + c.replace(/\\x(..)/g, '\\u00$1') + '"');
    typed(s);
    bottom();
  } else if (t === 'end') {
    bye = true;
    tlive = false;
    if (leave) leave();
    else ws.close();
  } else if (t === 'kb')
    document.activeElement === tk ? tk.blur() : tk.focus({ preventScroll: true });
  else if (t === 'ctrl') ctlset(!ctl);
  else if (t === 'small' || t === 'big') {
    fz = Math.max(7, Math.min(26, fz + (t === 'big' ? 1 : -1)));
    localStorage.setItem('fz', fz);
    fitterm();
    if (tgr) tgr.all = true;
    later();
  } else if (t === 'paste') {
    let s;
    try {
      s = await navigator.clipboard.readText();
    } catch {
      return box('貼り付ける文字を入れてください。', '', false, '貼る', (x) => {
        $('#clip').close();
        pasted(x.value);
      });
    }
    pasted(s);
  } else if (t === 'copy') {
    const s =
      String(getSelection()) ||
      [
        ...tgr.back.slice(-200).map((l) =>
          l
            .map((c) => c.c)
            .join('')
            .trimEnd(),
        ),
        ...tgr.s.map((_, y) => tgr.text(y)),
      ]
        .join('\n')
        .trimEnd();
    try {
      await navigator.clipboard.writeText(s);
      toast(
        String(getSelection())
          ? 'コピーしました'
          : 'いま見えている所と、前の 200 行をコピーしました',
      );
    } catch {
      box('コピーしてください。', s, true, '閉じる', () => $('#clip').close());
    }
  }
});
tv.addEventListener('click', () => {
  if (!String(getSelection()) && !matchMedia('(pointer:coarse)').matches)
    tk.focus({ preventScroll: true });
});
