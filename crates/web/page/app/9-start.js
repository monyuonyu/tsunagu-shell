// 鍵で登録・一覧・始まり
// ── 鍵で登録する（渡すのは、見られてもよい鍵だけ）。相手の鍵の最後の名前（windows など）が行き先になる
const b64 = (d) =>
  btoa(String.fromCharCode(...d))
    .replace(/\+/g, '-')
    .replace(/\//g, '_')
    .replace(/=+$/, '');
$('#bykey').addEventListener('toggle', async () => {
  if (!$('#bykey').open || live) return;
  try {
    const id = await me();
    W.card();
    $('#mine').value = 'tsh1 ' + b64(got(64)) + ' keitai';
    $('#mynum').textContent = '番号 ' + num(id);
  } catch (e) {
    say(e.message);
  }
});
$('#copy').onclick = async () => {
  $('#mine').select();
  try {
    await navigator.clipboard.writeText($('#mine').value);
    $('#copy').textContent = 'コピーしました';
  } catch {
    document.execCommand('copy');
  }
};
$('#reg').onclick = async () => {
  try {
    const m = $('#theirs')
      .value.trim()
      .match(/^tsh1\s+([\w-]{86})\s+(\S{1,60})(?:\s.*)?$/);
    if (!m)
      throw Error('「tsh1 」で始まり、最後に機械の名前が付いた 1 行を、全部貼り付けてください');
    await me();
    put(Uint8Array.from(atob(m[1].replace(/-/g, '+').replace(/_/g, '/')), (c) => c.charCodeAt(0)));
    if (W.pair() !== 64)
      throw Error('その鍵は使えません（この端末の鍵を貼っていないか見てください）');
    const p = got(64);
    const cm = $('#iscmd').checked;
    await kv('put', (cm ? 's:' : 'p:') + m[2], await wrap(p));
    p.fill(0);
    $('#theirs').value = '';
    $('#bykey').open = false;
    await list();
    say(
      '「' +
        m[2] +
        '」を登録しました。押すと開きます' +
        (cm ? "（相手の機械で、この端末の鍵を許しておいてください: tsh --allow keitai '鍵'）" : ''),
    );
  } catch (e) {
    say(e.message);
  }
};
// ── 始まり。登録のコードは # の後ろで受け取り、すぐ番地から消す（# の後ろはサーバーに送られない）
async function lockshow() {
  const l = !!(await kv('get', 'lock').catch(() => 0)),
    b = $('#lock');
  b.hidden = !self.PublicKeyCredential;
  b.classList.toggle('on', l);
  b.setAttribute('aria-pressed', l);
}
$('#lock').onclick = async () => {
  const b = $('#lock');
  if (b.disabled) return;
  b.disabled = true;
  try {
    const on = !b.classList.contains('on');
    await lockset(on);
    say(on ? 'これからは、開くたびに指紋を確かめます' : '指紋を確かめずに開きます');
  } catch (e) {
    say(e.message);
  }
  b.disabled = false;
  lockshow();
};
// 一覧の 1 枚（絵・名前・何をするか）
function card(h, what, d, f) {
  const b = document.createElement('button');
  b.innerHTML =
    '<i><svg viewBox="0 0 24 24" aria-hidden="true"><path d="' +
    d +
    '"/></svg></i><span><b></b><small></small></span><svg class="go" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 5l7 7-7 7"/></svg>';
  b.querySelector('b').textContent = h[0].toUpperCase() + h.slice(1);
  b.querySelector('small').textContent = what;
  b.onclick = f;
  return b;
}
async function list() {
  lockshow();
  const L = $('#list'),
    d = await db(),
    ks = await new Promise((y, n) => {
      const q = d.transaction('k').objectStore('k').getAllKeys();
      q.onsuccess = () => y(q.result);
      q.onerror = () => n(q.error);
    });
  d.close();
  const a = ks
      .filter((k) => String(k).startsWith('p:'))
      .map((k) => k.slice(2))
      .map((h) => {
        return card(h, '画面を開く', 'M3 5h18v12H3zM9 21h6M12 17v4', () => connect(h));
      }),
    cs = ks
      .filter((k) => String(k).startsWith('s:'))
      .map((k) => k.slice(2))
      .map((h) => {
        return card(
          h,
          '命令を打つ',
          'M4 5h16v14H4zM7.500 9.500L10 12l-2.500 2.500M12.500 15H16',
          () => shell(h),
        );
      });
  a.push(...cs);
  if (!a.length) {
    const p = document.createElement('p');
    p.id = 'none';
    p.textContent =
      'この端末はまだ登録されていません。見たい機械の「つなぐ」の設定で「携帯などを登録（QR）」を押し、出てきた QR を読み取ってください。';
    a.push(p);
  }
  L.replaceChildren(...a);
}
(async () => {
  const code = location.hash.slice(1),
    h = new URLSearchParams(location.search).get('h');
  history.replaceState(null, '', './');
  try {
    await core();
    if (code && h) {
      const d = Uint8Array.from(atob(code.replace(/-/g, '+').replace(/_/g, '/')), (c) =>
        c.charCodeAt(0),
      );
      if (d.length !== 64) throw Error('登録のコードが壊れています');
      await list();
      until = Date.now() + 590000;
      await connect(h, d);
    } else await list();
  } catch (e) {
    say(e.message);
  }
})();
flip($('[data-a=snd]'), snd);
