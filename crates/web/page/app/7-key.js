// 文字とキー・下の列のボタン
// ── 文字。ふつうの字は字として送る（日本語はこちらの端末で変換を終えてから）。Ctrl などと一緒のときはキーとして送る
// 指で使うとき: 入力欄が選ばれたままだと、Android の Chrome はどこを触ってもキーボードを出し直す。だから、しまったら（画面の高さが戻ったら）選ぶのをやめ、映している画面に触れたことは「タップ」として扱わせない
let touch = false;
document.addEventListener(
  'pointerdown',
  (e) => {
    touch = e.pointerType === 'touch';
    spot();
  },
  true,
);
stage.addEventListener('touchstart', (e) => e.preventDefault(), { passive: false });
/* iPhone は、文字盤が出てもページの箱を縮めない。見えている分に合わせて、下の列と打つ行が隠れないようにする */
{
  const V = visualViewport,
    fit = () => {
      const on = V.scale < 1.01 && innerHeight - V.height > 60;
      for (const b of [$('#view'), $('#term')]) {
        b.style.top = on ? V.offsetTop + 'px' : '';
        b.style.bottom = on ? 'auto' : '';
        b.style.height = on ? V.height + 'px' : '';
      }
    };
  V.addEventListener('resize', fit);
  V.addEventListener('scroll', fit);
}
{
  const V = visualViewport;
  let w = V.width,
    low = V.height;
  kb.addEventListener('focus', () => {
    w = V.width;
    low = V.height;
  });
  V.addEventListener('resize', () => {
    if (V.width !== w) {
      w = V.width;
      low = V.height;
      return;
    }
    low = Math.min(low, V.height);
    if (touch && V.height - low > 120 && document.activeElement === kb) {
      low = V.height;
      kb.blur();
    }
  });
}
const key = (c, d) => {
    send(u8(0x14, lo(c), hi(c), d ? 1 : 0));
    if (d) send(u8(0x1d));
  },
  tap = (c) => {
    key(c, 1);
    key(c, 0);
  },
  M = new Set(),
  downs = new Set();
function text(s) {
  if (!s) return;
  const a = [...s];
  for (let i = 0; i < a.length; i += 900)
    a.slice(i, i + 900)
      .join('')
      .split('\n')
      .forEach((l, j) => {
        if (j) tap(13);
        if (l) {
          const b = new TextEncoder().encode(l),
            o = new Uint8Array(b.length + 1);
          o[0] = 0x15;
          o.set(b, 1);
          send(o);
        }
      });
}
function mods(clear) {
  if (clear) {
    for (const c of M) key(c, 0);
    M.clear();
    for (const c of downs) key(c, 0);
    downs.clear();
    for (const b of [...BD]) btn(b, 0);
  }
  document
    .querySelectorAll('[data-m]')
    .forEach((b) => b.classList.toggle('on', M.has(+b.dataset.m)));
}
/* AltGr（ドイツ語などで @ や { を打つキー）は、Windows では Ctrl＋Alt に見える。字を打つためのキーなので、組み合わせとは数えない。Firefox は、記号の番号が違う */
const agr = (e) => e.getModifierState('AltGraph'),
  combo = (e) => (!agr(e) && (e.ctrlKey || e.altKey || e.metaKey)) || M.has(17) || M.has(18),
  kc = (e) => {
    const c = e.keyCode;
    return c === 59 ? 186 : c === 61 ? 187 : c === 173 && /[-_]/.test(e.key) ? 189 : c;
  };
kb.addEventListener('keydown', (e) => {
  const c = kc(e);
  if (e.isComposing || c === 229 || c === 0 || e.key === 'Dead') return;
  if (agr(e) || e.key === 'AltGraph') {
    for (const k of [17, 18]) if (downs.delete(k)) key(k, 0);
    if (e.key === 'AltGraph') return;
  }
  if ([25, 28, 29, 240, 241, 242, 243, 244].includes(c)) return;
  if (scrs > 1 && e.ctrlKey && e.altKey && c >= 48 && c <= 57) {
    const k = c === 48 ? 255 : c - 49;
    if (k === 255 || k < scrs) {
      e.preventDefault();
      if (!e.repeat) {
        for (const x of [...downs]) {
          downs.delete(x);
          key(x, 0);
        }
        pick1(k);
      }
      return;
    }
  }
  const plain = e.key.length === 1 && !combo(e);
  if (plain) return;
  if ((e.ctrlKey || e.metaKey) && !e.altKey && c === 86 && !theirs) return;
  e.preventDefault();
  if (e.ctrlKey && c !== 17 && !downs.has(17) && !M.has(17)) {
    downs.add(17);
    key(17, 1);
  }
  if (e.ctrlKey && !e.altKey && (c === 67 || c === 88) && !e.repeat) {
    asked = 'key';
    send(u8(0x18, 2));
  }
  downs.add(c);
  key(c, 1);
  if (M.size && ![16, 17, 18].includes(c)) {
    downs.delete(c);
    key(c, 0);
    mods(true);
  }
});
kb.addEventListener('keyup', (e) => {
  const c = kc(e);
  if (downs.delete(c)) {
    e.preventDefault();
    key(c, 0);
  }
  // Mac は、⌘ を押している間の文字キーが離れたことを知らせてこない
  if ([91, 92, 93, 224].includes(c))
    for (const x of [...downs])
      if (![16, 17, 18].includes(x)) {
        downs.delete(x);
        key(x, 0);
      }
});
let comp = false;
kb.addEventListener('compositionstart', () => (comp = true));
kb.addEventListener('compositionend', (e) => {
  comp = false;
  out(e.data);
  kb.value = '';
});
function out(s) {
  if (M.size && s && s.length === 1 && /[a-z0-9]/i.test(s)) {
    tap(s.toUpperCase().charCodeAt(0));
    mods(true);
  } else text(s);
}
kb.addEventListener('beforeinput', (e) => {
  if (comp || e.isComposing) return;
  const t = e.inputType;
  if (t === 'deleteContentBackward') {
    e.preventDefault();
    tap(8);
  } else if (t === 'insertLineBreak' || t === 'insertParagraph') {
    e.preventDefault();
    tap(13);
  } else if (t === 'insertText' || t === 'insertFromPaste' || t === 'insertReplacementText') {
    e.preventDefault();
    out(e.data ?? (e.dataTransfer ? e.dataTransfer.getData('text/plain') : ''));
    kb.value = '';
  }
});
kb.addEventListener('input', () => {
  if (!comp) kb.value = '';
});
addEventListener('blur', () => mods(true));
document.addEventListener('visibilitychange', () => {
  if (document.hidden) mods(true);
  else again();
});
// 下のボタン。押しても、文字の入力欄はそのまま（打っている途中で使える）。指のときは「タップ」として扱わせない（キーボードが勝手に出るため）
const dock = $('#dock'),
  show = (n, on) => {
    $('#' + n).hidden = !on;
    const b = $('#bar [data-a=' + n + ']');
    b.classList.toggle('on', on);
    b.setAttribute('aria-expanded', on);
  },
  flip = (b, on) => {
    b.classList.toggle('on', on);
    b.setAttribute('aria-pressed', on);
  };
let t0 = null;
dock.addEventListener('pointerdown', (e) => {
  if (e.target.closest('button')) e.preventDefault();
});
dock.addEventListener(
  'touchstart',
  (e) => {
    const t = e.changedTouches[0];
    t0 =
      e.touches.length === 1 ? { b: e.target.closest('button'), x: t.clientX, y: t.clientY } : null;
  },
  { passive: true },
);
dock.addEventListener('touchend', (e) => {
  const t = e.changedTouches[0],
    a = t0;
  t0 = null;
  if (!e.cancelable) return;
  e.preventDefault();
  if (a && a.b && Math.hypot(t.clientX - a.x, t.clientY - a.y) < 12) a.b.click();
});
document.addEventListener(
  'pointerdown',
  (e) => {
    if (!$('#more').hidden && !e.target.closest('#more,#scr,[data-a=more]')) show('more', false);
  },
  true,
);
dock.addEventListener('click', (e) => {
  const b = e.target.closest('button');
  if (!b) return;
  if (b === grip) return gripDrag || drawer(!V0.classList.contains('open'));
  const d = b.dataset;
  if (b.closest('#more')) show('more', false);
  if (d.s) pick1(+d.s);
  else if (d.k) {
    tap(+d.k);
    if (M.size) mods(true);
  } else if (d.m) {
    const c = +d.m;
    if (M.delete(c)) key(c, 0);
    else {
      M.add(c);
      key(c, 1);
    }
    mods();
  } else if (d.a === 'kb')
    document.activeElement === kb ? kb.blur() : kb.focus({ preventScroll: true });
  else if (d.a === 'keys' || d.a === 'more') show(d.a, $('#' + d.a).hidden);
  else if (d.a === 'tp') {
    tp = !tp;
    localStorage.setItem('tp', tp ? '1' : '0');
    mode();
  } else if (d.a === 'copy') copy();
  else if (d.a === 'paste') give(paste);
  else if (d.a === 'put') give();
  else if (d.a === 'get') want();
  else if (d.a === 'file') $('#pick').click();
  else if (d.a === 'fit') fit();
  else if (d.a === 'q') {
    flip(b, !b.classList.contains('on'));
    send(u8(0x16, b.classList.contains('on') ? 92 : 75));
  } else if (d.a === 'full') fullset(!full);
  else if (d.a === 'game') gameset(!game);
  else if (d.a === 'snd') {
    snd = !snd;
    localStorage.setItem('snd', snd ? '1' : '0');
    flip(b, snd);
    if (snd) {
      ring();
      setTimeout(tellcan, 150);
    } else {
      hush();
      ac && ac.suspend().catch(() => 0);
      tellcan();
    }
  } else if (d.a === 'end') {
    if (game) gameset(false);
    fullset(false);
    quit = true;
    mods(true);
    ws.close();
  }
});
