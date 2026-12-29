// 見え方と、マウスと指
// ── 見え方（z=大きさ、px,py=ずれ）
let keepview = false,
  z = 1,
  px = 0,
  py = 0,
  min = 1;
function place() {
  const r = stage.getBoundingClientRect(),
    w = cv.width * z,
    h = cv.height * z;
  px = w <= r.width ? (r.width - w) / 2 : Math.min(0, Math.max(r.width - w, px));
  py = h <= r.height ? (r.height - h) / 2 : Math.min(0, Math.max(r.height - h, py));
  cv.style.transform = `translate(${px}px,${py}px) scale(${z})`;
  dot();
  spot();
}
function fit() {
  const r = stage.getBoundingClientRect();
  min = Math.min(r.width / cv.width, r.height / cv.height) || 1;
  z = min;
  place();
}
new ResizeObserver(() => {
  const f = Math.abs(z - min) < 1e-6;
  const r = stage.getBoundingClientRect();
  min = Math.min(r.width / cv.width, r.height / cv.height) || 1;
  if (f) z = min;
  place();
}).observe(stage);
function zoom(k, cx, cy) {
  const r = stage.getBoundingClientRect(),
    x = cx - r.left,
    y = cy - r.top,
    n = Math.min(4, Math.max(min, z * k));
  px = x - ((x - px) * n) / z;
  py = y - ((y - py) * n) / z;
  z = n;
  place();
}
// カーソルモード: 画面をタッチパッドのように使う。cu＝いまのカーソルの場所（相手の画面の画素）
let tp = localStorage.getItem('tp') === '1',
  cu = [0, 0];
function dot() {
  const c = $('#cur');
  c.hidden = !tp;
  c.style.transform = `translate(${px + cu[0] * z}px,${py + cu[1] * z}px)`;
}
function rel(dx, dy) {
  const k = (0.7 + Math.min(1.8, Math.hypot(dx, dy) / 9)) / z,
    r = stage.getBoundingClientRect(),
    m = 40;
  cu = [
    Math.min(cv.width - 1, Math.max(0, cu[0] + dx * k)),
    Math.min(cv.height - 1, Math.max(0, cu[1] + dy * k)),
  ];
  const x = px + cu[0] * z,
    y = py + cu[1] * z;
  px += Math.max(0, m - x) - Math.max(0, x - r.width + m);
  py += Math.max(0, m - y) - Math.max(0, y - r.height + m);
  place();
  mv = cu.map(Math.round);
  raf ||= requestAnimationFrame(flush);
}
const here = () => {
    mv = cu.map(Math.round);
    flush();
  },
  press = (b, d) => {
    $('#cur').classList.toggle('down', !!d);
    btn(b, d);
  },
  mode = () => {
    const b = $('[data-a=tp]');
    b.classList.toggle('on', tp);
    b.setAttribute('aria-pressed', tp);
    dot();
  };
mode();
const at = (e) => {
  const r = stage.getBoundingClientRect(),
    f = (v, m) => Math.min(m - 1, Math.max(0, Math.round(v)));
  return [f((e.clientX - r.left - px) / z, cv.width), f((e.clientY - r.top - py) / z, cv.height)];
};
let mv = null,
  raf = 0;
const flush = () => {
    raf = 0;
    if (mv) {
      const [x, y] = mv;
      mv = null;
      send(u8(0x11, lo(x), hi(x), lo(y), hi(y)));
    }
  },
  move = (e) => {
    mv = at(e);
    cu = mv.slice();
    dot();
    raf ||= requestAnimationFrame(flush);
  },
  BD = new Set(),
  btn = (b, d) => {
    flush();
    d ? BD.add(b) : BD.delete(b);
    send(u8(0x12, b, d ? 1 : 0));
    if (d) send(u8(0x1d));
  },
  wheel = (x, y) => {
    x = Math.round(x);
    y = Math.round(y);
    if (x || y) send(u8(0x13, lo(x), hi(x), lo(y), hi(y)));
  };
// マウス。ボタンは「いま押されている物の印」（buttons）との差で伝える。2 つ重ねて押すと、2 つ目からは pointermove でしか来ないため
const MB = new Set(); // 相手に「押した」と伝えてあるボタン（0 左・1 右・2 中。buttons の桁と同じ並び）
let eat = false; // 閉じ込めを始めるためのクリック。離すまで送らない
const buttons = (e) => {
  if (eat) {
    eat = !!(e.buttons & 7);
    return;
  }
  for (const b of [0, 1, 2]) {
    const d = !!(e.buttons & (1 << b));
    if (d === MB.has(b)) continue;
    d ? MB.add(b) : MB.delete(b);
    btn(b, d);
  }
};
stage.addEventListener('contextmenu', (e) => e.preventDefault());
stage.addEventListener(
  'wheel',
  (e) => {
    e.preventDefault();
    const k = e.deltaMode ? 40 : 1;
    if (e.ctrlKey) return zoom(Math.exp(-e.deltaY / 300), e.clientX, e.clientY);
    wheel(e.deltaX * k * 1.2, -e.deltaY * k * 1.2);
  },
  { passive: false },
);
// 指: 2 回目のタップを離さずに下へ＝拡大・上へ＝縮小（地図と同じ）。1 回目のクリックは、2 回目が来ないと分かるまで少しだけ待ってから送る（late）
// 触れる＝左、長押し＝右、長押しして動かす＝つかんで動かす、1 本でなぞる＝大きくしているときは見る場所・そうでなければ送り、2 本＝大きさ
const T = new Map();
let pair = null,
  one = null,
  two = null,
  hold = 0,
  late = null;
const click = () => {
    btn(0, 1);
    btn(0, 0);
  },
  tapnow = () => {
    if (late) {
      const p = late;
      late = null;
      clearTimeout(p.t);
      p.f();
    }
  };
for (const n of ['keydown', 'beforeinput', 'compositionstart'])
  document.addEventListener(n, tapnow, true);
document.addEventListener(
  'pointerdown',
  (e) => {
    if (!stage.contains(e.target)) tapnow();
  },
  true,
);
stage.addEventListener('pointerdown', (e) => {
  e.preventDefault();
  if (e.pointerType === 'mouse') {
    if (game) {
      if (locked()) return buttons(e); // 閉じ込めている間は setPointerCapture が使えない（投げる）
      eat = true;
      return gamego();
    }
    stage.setPointerCapture(e.pointerId);
    move(e);
    buttons(e);
    kb.focus({ preventScroll: true });
    return;
  }
  stage.setPointerCapture(e.pointerId);
  T.set(e.pointerId, e);
  clearTimeout(hold);
  if (T.size === 1) {
    one = { x: e.clientX, y: e.clientY, lx: e.clientX, ly: e.clientY, m: 'tap', e };
    if (late) {
      if (!game && Math.hypot(e.clientX - late.x, e.clientY - late.y) < 44) {
        clearTimeout(late.t);
        one.m = 'two';
        one.f = late.f;
        late = null;
      } else tapnow();
    }
    hold = setTimeout(() => {
      if (one && one.m === 'tap') {
        one.m = 'hold';
        navigator.vibrate && navigator.vibrate(15);
        if (!tp && !game) {
          move(one.e);
          flush();
        }
      }
    }, 480);
  } else {
    if (one && one.m === 'drag') press(0, 0);
    if (one && one.m === 'two') one.f();
    one = null;
    two = null;
    if ((tp || game) && T.size === 2) pair = { t: Date.now(), m: '' };
  }
});
stage.addEventListener('pointermove', (e) => {
  if (e.pointerType === 'mouse') {
    if (!game) move(e);
    return buttons(e);
  }
  if (!T.has(e.pointerId)) return;
  T.set(e.pointerId, e);
  if (T.size === 2 && (tp || game)) {
    const [a, b] = [...T.values()],
      d = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
      x = (a.clientX + b.clientX) / 2,
      y = (a.clientY + b.clientY) / 2;
    if (!two) {
      two = { d, x, y, d0: d, x0: x, y0: y };
      return;
    }
    if (!pair) return;
    if (!pair.m) {
      if (Math.abs(d - two.d0) > 28) pair.m = 'zoom';
      else if (Math.hypot(x - two.x0, y - two.y0) > 10) pair.m = 'roll';
    }
    if (pair.m === 'zoom') {
      px += x - two.x;
      py += y - two.y;
      zoom(d / two.d, x, y);
    } else if (pair.m === 'roll') wheel((two.x - x) * 3, (y - two.y) * 3);
    if (pair.m) {
      two.d = d;
      two.x = x;
      two.y = y;
    }
    return;
  }
  if (T.size === 2) {
    const [a, b] = [...T.values()],
      d = Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
      x = (a.clientX + b.clientX) / 2,
      y = (a.clientY + b.clientY) / 2;
    if (two) {
      px += x - two.x;
      py += y - two.y;
      zoom(d / two.d, x, y);
    }
    two = { d, x, y };
    return;
  }
  if (!one) return;
  if (one.m === 'two') {
    const X = e.clientX - one.x,
      Y = e.clientY - one.y;
    if (Math.hypot(X, Y) < 10) return;
    if (Math.abs(Y) > Math.abs(X)) {
      one.m = 'scale';
      one.ly = e.clientY;
      return;
    }
    one.f();
    one.m = 'pan';
  }
  if (one.m === 'scale') {
    const r = stage.getBoundingClientRect(),
      k = Math.exp((e.clientY - one.ly) / 130);
    one.ly = e.clientY;
    tp ? zoom(k, r.left + px + cu[0] * z, r.top + py + cu[1] * z) : zoom(k, one.x, one.y);
    return;
  }
  const dx = e.clientX - one.lx,
    dy = e.clientY - one.ly;
  if (Math.hypot(e.clientX - one.x, e.clientY - one.y) > 9 || one.m === 'pan' || one.m === 'drag') {
    if (one.m === 'tap') {
      one.m = 'pan';
      clearTimeout(hold);
      if (!tp && z <= min * 1.01) {
        move(one.e);
        flush();
      }
    }
    if (one.m === 'hold') {
      one.m = 'drag';
      if (game);
      else if (tp) here();
      press(0, 1);
    }
    one.lx = e.clientX;
    one.ly = e.clientY;
    if (game) nudge(dx * 2.2, dy * 2.2);
    else if (tp) rel(dx, dy);
    else if (one.m === 'drag' && !game) move(e);
    else if (z > min * 1.01) {
      px += dx;
      py += dy;
      place();
    } else wheel(-dx * 3, dy * 3);
  }
});
const up = (e) => {
  if (e.pointerType === 'mouse') {
    if (e.type === 'pointerup' && !game) move(e);
    return buttons(e);
  }
  T.delete(e.pointerId);
  clearTimeout(hold);
  if (pair && T.size < 2) {
    if (e.type === 'pointerup' && !pair.m && Date.now() - pair.t < 400) {
      game || here();
      btn(1, 1);
      btn(1, 0);
    }
    pair = null;
  }
  if (T.size < 2) two = null;
  if (one && !T.size) {
    if (e.type === 'pointerup' && one.m === 'tap') {
      if (game) click();
      else {
        const o = one.e;
        late = {
          x: one.x,
          y: one.y,
          f() {
            if (tp) here();
            else move(o);
            click();
          },
          t: setTimeout(tapnow, 230),
        };
      }
    } else if (e.type === 'pointerup' && one.m === 'two') {
      one.f();
      click();
    } else if (e.type === 'pointerup' && one.m === 'hold') {
      if (game);
      else if (tp) here();
      btn(1, 1);
      btn(1, 0);
    } else if (one.m === 'drag') {
      if (!tp && !game) move(e);
      press(0, 0);
    }
    one = null;
  }
};
stage.addEventListener('pointerup', up);
stage.addEventListener('pointercancel', up);
