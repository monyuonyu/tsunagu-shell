// ゲーム操作と全画面
// ── ゲーム操作。マウスは閉じ込めて「動いた分」だけを送る。指はなぞった分、ゲームパッドはキーとマウスに置き換える
let game = false,
  gx = 0,
  gy = 0,
  gr = 0;
function nudge(x, y) {
  gx += x;
  gy += y;
  gr ||= requestAnimationFrame(nudged);
}
function nudged() {
  gr = 0;
  const c = (v) => Math.max(-3000, Math.min(3000, Math.round(v))),
    x = c(gx),
    y = c(gy);
  gx -= x;
  gy -= y;
  if (x || y) send(u8(0x21, lo(x), hi(x), lo(y), hi(y)));
}
const locked = () => document.pointerLockElement === stage;
async function gamego() {
  try {
    if (!document.fullscreenElement)
      await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
    navigator.keyboard && (await navigator.keyboard.lock().catch(() => 0));
  } catch {}
  if (!touch && !locked())
    try {
      await stage.requestPointerLock({ unadjustedMovement: true });
    } catch {
      try {
        await stage.requestPointerLock();
      } catch {}
    }
}
// 全画面: アドレスの行も下の列もしまう。右下のつまみで、下の列を重ねて出す。端末が全画面にできなくても（iPhone など）、下の列はしまう
let full = false;
const V0 = $('#view'),
  drawer = (on) => {
    V0.classList.toggle('open', on);
    if (!on) {
      if (M.size) mods(true); // 押したままの Ctrl などを、見えない所に残さない
      show('more', false);
      show('keys', false);
    }
  };
// つまみは、じゃまなら好きな所へ引きずれる。場所は覚えておく（右と下からの距離）
const grip = $('#grip');
let gripAt = JSON.parse(localStorage.getItem('grip') || '[10,10]'),
  gripDrag = null;
function gripPlace() {
  const w = V0.clientWidth - 54,
    h = V0.clientHeight - 54;
  gripAt = [Math.max(4, Math.min(w, gripAt[0])), Math.max(4, Math.min(h, gripAt[1]))];
  grip.style.setProperty('--x', gripAt[0] + 'px');
  grip.style.setProperty('--y', gripAt[1] + 'px');
}
grip.addEventListener('pointerdown', (e) => {
  grip.setPointerCapture(e.pointerId);
  gripDrag = { x: e.clientX, y: e.clientY, at: gripAt, moved: false };
});
grip.addEventListener('pointermove', (e) => {
  if (!gripDrag) return;
  const dx = e.clientX - gripDrag.x,
    dy = e.clientY - gripDrag.y;
  gripDrag.moved ||= Math.hypot(dx, dy) > 12;
  if (!gripDrag.moved) return;
  gripAt = [gripDrag.at[0] - dx, gripDrag.at[1] - dy];
  gripPlace();
});
addEventListener('resize', () => full && gripPlace());
for (const n of ['pointerup', 'pointercancel'])
  grip.addEventListener(n, () => {
    if (gripDrag && gripDrag.moved) {
      localStorage.setItem('grip', JSON.stringify(gripAt));
      setTimeout(() => (gripDrag = null)); // このあとに来る click は、押したことにしない
    } else gripDrag = null;
  });
async function fullset(on) {
  if (on === full) return;
  full = on;
  flip($('[data-a=full]'), on);
  V0.classList.toggle('full', on);
  grip.hidden = !on;
  if (on) gripPlace();
  drawer(false);
  if (on) {
    try {
      if (!document.fullscreenElement)
        await document.documentElement.requestFullscreen({ navigationUI: 'hide' });
      navigator.keyboard && (await navigator.keyboard.lock().catch(() => 0));
    } catch {}
    if (full)
      toast(
        '丸いつまみで、下の列を出します（じゃまなら引きずって動かせます）。やめるときは「その他」の「全画面」',
        4000,
      );
  } else if (document.fullscreenElement && !game) document.exitFullscreen().catch(() => 0);
}
document.addEventListener('fullscreenchange', () => {
  if (!document.fullscreenElement && full) fullset(false);
});
stage.addEventListener(
  'pointerdown',
  () => {
    if (full && !M.size) drawer(false); // Ctrl などを選んでいる間は、触っても列を残す
  },
  true,
);
function gameset(on) {
  game = on;
  flip($('[data-a=game]'), on);
  if (on) {
    gamego();
    toast(
      touch
        ? 'なぞると視点が動きます。触れると左、2 本指で触れると右のボタン'
        : 'クリックで始まります。やめるときは Esc を長く押します',
      5000,
    );
    requestAnimationFrame(pads);
  } else {
    document.exitPointerLock && document.exitPointerLock();
    document.fullscreenElement && !full && document.exitFullscreen().catch(() => 0);
    padoff();
  }
}
document.addEventListener('mousemove', (e) => {
  if (game && locked()) nudge(e.movementX, e.movementY);
});
const PB = {
    0: 32,
    1: 67,
    2: 82,
    3: 69,
    4: 81,
    5: 70,
    8: 9,
    9: 27,
    10: 16,
    11: 86,
    12: 49,
    13: 50,
    14: 51,
    15: 52,
  },
  pk = new Set(),
  pb = new Set(),
  hold1 = (c, d) => {
    if (d !== pk.has(c)) {
      d ? (pk.add(c), downs.add(c)) : (pk.delete(c), downs.delete(c));
      key(c, d);
    }
  },
  hold2 = (b, d) => {
    if (d !== pb.has(b)) {
      d ? pb.add(b) : pb.delete(b);
      btn(b, d);
    }
  };
function padoff() {
  for (const c of [...pk]) hold1(c, false);
  for (const b of [...pb]) hold2(b, false);
}
let pt = 0;
function pads(t) {
  if (!game || !live) return padoff();
  const p = [...(navigator.getGamepads ? navigator.getGamepads() : [])].find(
      (p) => p && p.connected && p.axes.length >= 4,
    ),
    dt = Math.min(0.05, (t - pt) / 1000 || 0);
  pt = t;
  if (p) {
    const [a, b, c, d] = p.axes,
      w = 0.38,
      cv1 = (v) =>
        Math.abs(v) < 0.12 ? 0 : Math.sign(v) * ((Math.abs(v) - 0.12) / 0.88) ** 1.7 * 1500 * dt;
    hold1(87, b < -w);
    hold1(83, b > w);
    hold1(65, a < -w);
    hold1(68, a > w);
    const x = cv1(c),
      y = cv1(d) * 0.7;
    if (x || y) nudge(x, y);
    for (const k in PB) hold1(PB[k], !!p.buttons[k] && p.buttons[k].pressed);
    hold2(1, !!p.buttons[6] && p.buttons[6].value > 0.4);
    hold2(0, !!p.buttons[7] && p.buttons[7].value > 0.4);
  } else padoff();
  requestAnimationFrame(pads);
}
function filmend() {
  try {
    vd && vd.state !== 'closed' && vd.close();
  } catch {}
  vd = null;
  vk = -1;
}
function film(m, n) {
  const k = m[5],
    key = m[6] === 1;
  if (!vd || vk !== k || vd.state !== 'configured') {
    if (!key) {
      send(u8(0x1f));
      ack(n);
      return;
    }
    filmend();
    vk = k;
    const d = (vd = new VideoDecoder({
      output(f) {
        if (d === vd && live) {
          g.drawImage(f, 0, 0, cv.width, cv.height);
          vn++;
          ack(f.timestamp);
        }
        f.close();
      },
      error() {
        if (d === vd) {
          filmbad(k);
          ack(vlast);
        }
      },
    }));
    d.configure(vcfg(k));
  }
  vlast = n;
  try {
    vd.decode(
      new EncodedVideoChunk({ type: key ? 'key' : 'delta', timestamp: n, data: m.subarray(7) }),
    );
  } catch {
    filmbad(k);
    ack(n);
  }
}
