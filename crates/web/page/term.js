'use strict';
// 端末の文字の画面（xterm の決まりのうち、いま使われている物）。中身を覚える所と、描く所を分けてある
const WIDE = [
  [0x1100, 0x115f],
  [0x231a, 0x231b],
  [0x23e9, 0x23ec],
  [0x23f0, 0x23f0],
  [0x23f3, 0x23f3],
  [0x25fd, 0x25fe],
  [0x2614, 0x2615],
  [0x2648, 0x2653],
  [0x267f, 0x267f],
  [0x2693, 0x2693],
  [0x26a1, 0x26a1],
  [0x26aa, 0x26ab],
  [0x26bd, 0x26be],
  [0x26c4, 0x26c5],
  [0x26ce, 0x26ce],
  [0x26d4, 0x26d4],
  [0x26ea, 0x26ea],
  [0x26f2, 0x26f3],
  [0x26f5, 0x26f5],
  [0x26fa, 0x26fa],
  [0x26fd, 0x26fd],
  [0x2705, 0x2705],
  [0x270a, 0x270b],
  [0x2728, 0x2728],
  [0x274c, 0x274c],
  [0x274e, 0x274e],
  [0x2753, 0x2755],
  [0x2757, 0x2757],
  [0x2795, 0x2797],
  [0x27b0, 0x27b0],
  [0x27bf, 0x27bf],
  [0x2b1b, 0x2b1c],
  [0x2b50, 0x2b50],
  [0x2b55, 0x2b55],
  [0x2e80, 0x303e],
  [0x3041, 0x33ff],
  [0x3400, 0x4dbf],
  [0x4e00, 0x9fff],
  [0xa000, 0xa4cf],
  [0xac00, 0xd7a3],
  [0xf900, 0xfaff],
  [0xfe30, 0xfe6f],
  [0xff00, 0xff60],
  [0xffe0, 0xffe6],
  [0x1f004, 0x1f004],
  [0x1f0cf, 0x1f0cf],
  [0x1f18e, 0x1f18e],
  [0x1f191, 0x1f19a],
  [0x1f200, 0x1f202],
  [0x1f210, 0x1f23b],
  [0x1f240, 0x1f248],
  [0x1f250, 0x1f251],
  [0x1f260, 0x1f265],
  [0x1f300, 0x1f64f],
  [0x1f680, 0x1f6ff],
  [0x1f7e0, 0x1f7eb],
  [0x1f900, 0x1f9ff],
  [0x1fa70, 0x1faff],
  [0x20000, 0x3fffd],
];
const zero = (c) =>
    (c >= 0x300 && c <= 0x36f) ||
    (c >= 0x200b && c <= 0x200f) ||
    (c >= 0x3099 && c <= 0x309a) ||
    (c >= 0xfe00 && c <= 0xfe0f) ||
    (c >= 0x20d0 && c <= 0x20ff),
  wide = (c) => c >= 0x1100 && WIDE.some(([a, b]) => c >= a && c <= b);
class Grid {
  constructor(cols, rows, say = () => 0) {
    this.say = say;
    this.cols = cols;
    this.rows = rows;
    this.back = [];
    this.gone = 0;
    this.reset();
  }
  reset() {
    this.pen = { f: -1, b: -1, a: 0 };
    this.main = this.blank();
    this.alt = null;
    this.s = this.main;
    this.x = this.y = 0;
    this.top = 0;
    this.bot = this.rows - 1;
    this.wrap = true;
    this.late = false;
    this.show = true;
    this.app = false;
    this.paste = false;
    this.insert = false;
    this.orig = false;
    this.g = ['B', 'B'];
    this.gl = 0;
    this.keep = [0, 0, this.pen];
    this.st = 0;
    this.par = '';
    this.osc = '';
    this.title = '';
    this.tabs = null;
    this.last = ' ';
    this.dirty = new Set();
    this.all = true;
  }
  cell() {
    return { c: ' ', w: 1, f: -1, b: this.pen ? this.pen.b : -1, a: 0 };
  }
  line() {
    return Array.from({ length: this.cols }, () => this.cell());
  }
  blank() {
    return Array.from({ length: this.rows }, () => this.line());
  }
  touch(y) {
    this.dirty.add(y);
  }
  size(cols, rows) {
    if (cols === this.cols && rows === this.rows) return;
    for (const s of [this.main, this.alt]) {
      if (!s) continue;
      for (const l of s) {
        while (l.length > cols) l.pop();
        while (l.length < cols) l.push({ c: ' ', w: 1, f: -1, b: -1, a: 0 });
      }
      while (s.length > rows) {
        if (s === this.s && this.y < s.length - 1) s.pop();
        else {
          const l = s.shift();
          if (s === this.main) this.back.push(l);
          if (s === this.s) this.y--;
        }
      }
      this.cols = cols;
      while (s.length < rows) s.push(this.line());
    }
    this.cols = cols;
    this.rows = rows;
    this.top = 0;
    this.bot = rows - 1;
    this.x = Math.min(this.x, cols - 1);
    this.y = Math.max(0, Math.min(this.y, rows - 1));
    this.late = false;
    this.all = true;
  }
  up(n, top = this.top) {
    for (; n-- > 0;) {
      const l = this.s.splice(top, 1)[0];
      if (this.s === this.main && top === 0) {
        this.back.push(l);
        if (this.back.length > 3000) {
          this.back.shift();
          this.gone++;
        }
      }
      this.s.splice(this.bot, 0, this.line());
    }
    this.all = true;
  }
  down(n, top = this.top) {
    for (; n-- > 0;) {
      this.s.splice(this.bot, 1);
      this.s.splice(top, 0, this.line());
    }
    this.all = true;
  }
  lf() {
    if (this.y === this.bot) this.up(1);
    else if (this.y < this.rows - 1) this.y++;
  }
  putc(ch) {
    const c = ch.codePointAt(0);
    if (zero(c)) {
      const x = Math.max(0, this.late ? this.x : this.x - 1),
        l = this.s[this.y];
      (l[x].w === 0 ? l[x - 1] : l[x]).c += ch;
      this.touch(this.y);
      return;
    }
    if (this.g[this.gl] === '0' && c >= 0x5f && c <= 0x7e)
      ch = '\u00a0◆▒␉␌␍␊°±␤␋┘┐┌└┼⎺⎻─⎼⎽├┤┴┬│≤≥π≠£·'[c - 0x5f];
    let w = wide(c) ? 2 : 1;
    if (w > this.cols) {
      ch = '?';
      w = 1;
    }
    if (this.late || (w === 2 && this.x === this.cols - 1)) {
      if (this.wrap) {
        this.x = 0;
        this.lf();
      } else this.x = this.cols - w;
      this.late = false;
    }
    const l = this.s[this.y];
    if (this.insert) {
      l.splice(this.x, 0, ...Array.from({ length: w }, () => this.cell()));
      l.length = this.cols;
    }
    const cut = (x) => {
      if (l[x] && l[x].w === 0 && l[x - 1]) {
        l[x - 1].c = ' ';
        l[x - 1].w = 1;
      }
      if (l[x] && l[x].w === 2 && l[x + 1]) {
        l[x + 1].c = ' ';
        l[x + 1].w = 1;
      }
    };
    cut(this.x);
    if (w === 2) cut(this.x + 1);
    const { f, b, a } = this.pen;
    l[this.x] = { c: ch, w, f, b, a };
    if (w === 2) l[this.x + 1] = { c: '', w: 0, f, b, a };
    this.touch(this.y);
    this.last = ch;
    if (this.x + w >= this.cols) {
      this.x = this.cols - 1;
      this.late = true;
    } else this.x += w;
  }
  go(x, y) {
    this.x = Math.max(0, Math.min(this.cols - 1, x));
    const [a, b] = this.orig ? [this.top, this.bot] : [0, this.rows - 1];
    this.y = Math.max(a, Math.min(b, y));
    this.late = false;
  }
  wipe(y, a, b) {
    const l = this.s[y];
    for (let x = a; x <= b && x < this.cols; x++) l[x] = this.cell();
    this.touch(y);
  }
  write(t) {
    for (const ch of t) {
      const c = ch.codePointAt(0);
      if (this.st === 3) {
        if (c === 7 || c === 0x9c) {
          this.oscend();
          this.st = 0;
        } else if (c === 27) this.st = 4;
        else if (this.osc.length < 4096) this.osc += ch;
        continue;
      }
      if (this.st === 4) {
        this.oscend();
        this.st = 0;
        if (ch === '\\') continue;
      }
      if (c === 24 || c === 26) {
        this.st = 0;
        continue;
      }
      if (c === 27) {
        this.st = 1;
        this.par = '';
        continue;
      }
      if (c < 32 || c === 127) {
        if (c === 8) {
          if (this.x > 0 && !this.late) this.x--;
          this.late = false;
        } else if (c === 9) {
          if (!this.late) this.x = Math.min(this.cols - 1, ((this.x >> 3) + 1) << 3);
        } else if (c >= 10 && c <= 12) {
          this.lf();
          this.late = false;
        } else if (c === 13) {
          this.x = 0;
          this.late = false;
        } else if (c === 14) this.gl = 1;
        else if (c === 15) this.gl = 0;
        else if (c === 7) 0;
        continue;
      }
      if (this.st === 0) this.putc(ch);
      else if (this.st === 1) this.esc(ch);
      else if (this.st === 2) {
        if (c >= 0x40 && c <= 0x7e) {
          this.st = 0;
          this.csi(ch);
        } else if (this.par.length < 256) this.par += ch;
      } else if (this.st === 5) {
        this.g[this.par === '(' ? 0 : 1] = ch;
        this.st = 0;
      } else if (this.st === 6) this.st = 0;
    }
  }
  esc(ch) {
    this.st = 0;
    if (ch === '[') this.st = 2;
    else if (ch === ']' || ch === 'P' || ch === '_' || ch === '^') {
      this.st = 3;
      this.osc = ch === ']' ? '' : '!';
    } else if (ch === '(' || ch === ')') {
      this.st = 5;
      this.par = ch;
    } else if ('*+#% '.includes(ch)) this.st = 6;
    else if (ch === '7') this.keep = [this.x, this.y, { ...this.pen }];
    else if (ch === '8') {
      const [x, y, p] = this.keep;
      this.pen = { ...p };
      this.x = Math.min(x, this.cols - 1);
      this.y = Math.min(y, this.rows - 1);
      this.late = false;
    } else if (ch === 'D') this.lf();
    else if (ch === 'E') {
      this.x = 0;
      this.lf();
    } else if (ch === 'M') {
      if (this.y === this.top) this.down(1);
      else if (this.y > 0) this.y--;
    } else if (ch === 'c') {
      const b = this.back;
      this.reset();
      this.back = b;
    }
  }
  oscend() {
    const m = /^[02];([^]*)$/.exec(this.osc);
    if (m) this.title = m[1].slice(0, 80);
    this.osc = '';
  } // 題名だけ。手元のクリップボードを書きかえる頼み（52）などは聞かない
  csi(ch) {
    const q = /^[<?>=!]/.test(this.par) ? this.par[0] : '',
      body = q ? this.par.slice(1) : this.par,
      sp = /[ "'$]$/.test(body),
      v = body
        .replace(/[ "'$]$/, '')
        .split(/[;]/)
        .map((s) => (s === '' ? 0 : parseInt(s, 10) || 0)),
      n = Math.min(9999, v[0] || 1),
      l = () => this.s[this.y];
    if (sp) return;
    if (q === '?') {
      if (ch === 'h' || ch === 'l') for (const p of v) this.mode(p, ch === 'h');
      return;
    }
    if (q) {
      if (q === '>' && ch === 'c') this.say('\x1b[>0;10;1c');
      return;
    }
    switch (ch) {
      case 'A':
        this.go(this.x, Math.max(this.y >= this.top ? this.top : 0, this.y - n));
        break;
      case 'B':
      case 'e':
        this.go(this.x, Math.min(this.y <= this.bot ? this.bot : this.rows - 1, this.y + n));
        break;
      case 'C':
      case 'a':
        this.go(this.x + n, this.y);
        break;
      case 'D':
        this.go(this.x - n, this.y);
        break;
      case 'E':
        this.go(0, this.y + n);
        break;
      case 'F':
        this.go(0, this.y - n);
        break;
      case 'G':
      case '`':
        this.go(n - 1, this.y);
        break;
      case 'd':
        this.go(this.x, n - 1 + (this.orig ? this.top : 0));
        break;
      case 'H':
      case 'f':
        this.go((v[1] || 1) - 1, n - 1 + (this.orig ? this.top : 0));
        break;
      case 'J': {
        const k = v[0];
        if (k === 0) {
          this.wipe(this.y, this.x, this.cols);
          for (let y = this.y + 1; y < this.rows; y++) this.wipe(y, 0, this.cols);
        } else if (k === 1) {
          this.wipe(this.y, 0, this.x);
          for (let y = 0; y < this.y; y++) this.wipe(y, 0, this.cols);
        } else if (k === 2) for (let y = 0; y < this.rows; y++) this.wipe(y, 0, this.cols);
        else if (k === 3) {
          this.gone += this.back.length;
          this.back.length = 0;
          this.all = true;
        }
        break;
      }
      case 'K': {
        const k = v[0];
        this.wipe(this.y, k === 0 ? this.x : 0, k === 1 ? this.x : this.cols);
        break;
      }
      case 'X':
        this.wipe(this.y, this.x, this.x + n - 1);
        break;
      case 'P':
        l().splice(this.x, Math.min(n, this.cols - this.x));
        while (l().length < this.cols) l().push(this.cell());
        this.touch(this.y);
        break;
      case '@':
        l().splice(this.x, 0, ...Array.from({ length: Math.min(n, this.cols) }, () => this.cell()));
        l().length = this.cols;
        this.touch(this.y);
        break;
      case 'L':
        if (this.y >= this.top && this.y <= this.bot) this.down(Math.min(n, this.rows), this.y);
        break;
      case 'M':
        if (this.y >= this.top && this.y <= this.bot) {
          const m = this.main;
          if (this.y === 0) this.main = null;
          this.up(Math.min(n, this.rows), this.y);
          this.main = m;
        }
        break;
      case 'S':
        this.up(Math.min(n, this.rows));
        break;
      case 'T':
        this.down(Math.min(n, this.rows));
        break;
      case 'b':
        for (let i = Math.min(n, this.cols * this.rows); i--;) this.putc(this.last);
        break;
      case 'm':
        this.sgr(body);
        break;
      case 'r': {
        const t = n - 1,
          b = Math.min(this.rows, v[1] || this.rows) - 1;
        if (t < b) {
          this.top = t;
          this.bot = b;
          this.go(0, this.orig ? t : 0);
        }
        break;
      }
      case 'h':
      case 'l':
        if (v[0] === 4) this.insert = ch === 'h';
        break;
      case 'n':
        if (v[0] === 6) this.say(`\x1b[${this.y + 1 - (this.orig ? this.top : 0)};${this.x + 1}R`);
        else if (v[0] === 5) this.say('\x1b[0n');
        break;
      case 'c':
        this.say('\x1b[?62;22c');
        break;
      case 's':
        this.keep = [this.x, this.y, { ...this.pen }];
        break;
      case 'u':
        this.esc('8');
    }
  }
  mode(p, on) {
    if (p === 1) this.app = on;
    else if (p === 6) {
      this.orig = on;
      this.go(0, on ? this.top : 0);
    } else if (p === 7) this.wrap = on;
    else if (p === 25) this.show = on;
    else if (p === 2004) this.paste = on;
    else if (p === 1049 || p === 47 || p === 1047) {
      if (on && !this.alt) {
        if (p === 1049) this.saved = [this.x, this.y, { ...this.pen }];
        this.alt = this.blank();
        this.s = this.alt;
      } else if (!on && this.alt) {
        this.alt = null;
        this.s = this.main;
        if (p === 1049 && this.saved) {
          [this.x, this.y, this.pen] = this.saved;
          this.x = Math.min(this.x, this.cols - 1);
          this.y = Math.min(this.y, this.rows - 1);
        }
      }
      this.top = 0;
      this.bot = this.rows - 1;
      this.late = false;
      this.all = true;
    }
  }
  sgr(b) {
    const v = b.split(';').flatMap((s) => {
        const k = s.split(':');
        if (k[0] === '4' && k[1] === '0') return [24];
        if (k.length > 1 && k[0] === '58') return [59];
        return k.length > 1 && (k[0] === '38' || k[0] === '48')
          ? [+k[0], +k[1], ...k.slice(k[1] === '2' && k.length > 5 ? 3 : 2).map(Number)]
          : [k[0] === '' ? 0 : +k[0]];
      }),
      p = (this.pen = { ...this.pen }),
      B = { 1: 1, 2: 2, 3: 4, 4: 8, 7: 16, 8: 32, 9: 64 };
    for (let i = 0; i < v.length; i++) {
      const n = v[i];
      if (!n) {
        p.f = p.b = -1;
        p.a = 0;
      } else if (B[n]) p.a |= B[n];
      else if (n === 22) p.a &= ~3;
      else if (n >= 23 && n <= 29) p.a &= ~(B[n - 20] || 0);
      else if (n >= 30 && n <= 37) p.f = n - 30;
      else if (n >= 40 && n <= 47) p.b = n - 40;
      else if (n >= 90 && n <= 97) p.f = n - 82;
      else if (n >= 100 && n <= 107) p.b = n - 92;
      else if (n === 39) p.f = -1;
      else if (n === 49) p.b = -1;
      else if (n === 58) i += v[i + 1] === 2 ? 4 : v[i + 1] === 5 ? 2 : 0;
      else if (n === 38 || n === 48) {
        let c = -1;
        if (v[i + 1] === 5) {
          c = v[i + 2] & 255;
          i += 2;
        } else if (v[i + 1] === 2) {
          c = 0x1000000 | ((v[i + 2] & 255) << 16) | ((v[i + 3] & 255) << 8) | (v[i + 4] & 255);
          i += 4;
        }
        if (n === 38) p.f = c;
        else p.b = c;
      }
    }
  }
  text(y) {
    return this.s[y]
      .map((c) => c.c)
      .join('')
      .replace(/ +$/, '');
  }
}
const P16 = [
    '#1c2024',
    '#e0564f',
    '#4cae5a',
    '#d3a13a',
    '#5a93ee',
    '#b77be0',
    '#3fb0b8',
    '#d6dade',
    '#7a828b',
    '#ff7b72',
    '#6fd37e',
    '#f0c35b',
    '#85b4ff',
    '#d6a2f5',
    '#6bd3da',
    '#ffffff',
  ],
  colour = (c) =>
    c >= 0x1000000
      ? '#' + (c & 0xffffff).toString(16).padStart(6, '0')
      : c < 16
        ? P16[c]
        : c < 232
          ? ((c -= 16),
            'rgb(' +
              [(c / 36) | 0, ((c / 6) | 0) % 6, c % 6].map((v) => (v ? v * 40 + 55 : 0)) +
              ')')
          : `rgb(${Array(3).fill((c - 232) * 10 + 8)})`;
// 描く所: 1 行を 1 つの箱にし、変わった行だけを作り直す
class Screen2 {
  constructor(el) {
    this.el = el;
    this.gone = 0;
    this.stick = true;
    el.onscroll = () => (this.stick = el.scrollTop + el.clientHeight >= el.scrollHeight - 30); // 一番下を見ていたか。大きさが変わる前の答えを使う（文字盤が出ても、打つ行が見える）
    this.box = document.createElement('div');
    this.el.append(this.box);
    this.rows = [];
  }
  row(l, cur) {
    const o = [];
    let k = null,
      s = null;
    l.forEach((c, x) => {
      if (!c.w) return;
      const here = x === cur,
        key = [c.f, c.b, c.a, here, c.w === 2].join();
      if (key !== k || c.w === 2) {
        k = key;
        s = document.createElement('span');
        let f = c.a & 1 && c.f >= 0 && c.f < 8 ? c.f + 8 : c.f,
          b = c.b;
        let F = f < 0 ? '' : colour(f),
          B = b < 0 ? '' : colour(b);
        if (!!(c.a & 16) !== here) {
          [F, B] = [B || '#1c2024', F || '#d6dade'];
        }
        if (F) s.style.color = F;
        if (B) s.style.background = B;
        if (c.a & 1) s.style.fontWeight = '700';
        if (c.a & 2) s.style.opacity = '.65';
        if (c.a & 4) s.style.fontStyle = 'italic';
        if (c.a & 72)
          s.style.textDecoration = (c.a & 8 ? 'underline ' : '') + (c.a & 64 ? 'line-through' : '');
        if (c.a & 32) s.style.visibility = 'hidden';
        if (c.w === 2) s.className = 'w';
        o.push(s);
      }
      s.append(c.c);
    });
    const d = document.createElement('div');
    d.append(...o);
    return d;
  }
  draw(g, fast) {
    const n = g.alt || fast ? 0 : g.back.length,
      H = n + g.rows;
    const drop = g.gone - this.gone;
    if (g.all || drop || this.rows.length !== H || this.n !== n) {
      const near = this.stick;
      let old =
        this.n === undefined || g.alt || n < this.n - drop || drop >= this.n ? 0 : this.n - drop;
      this.gone = g.gone;
      if (!old) {
        this.rows = [];
        this.box.replaceChildren();
      } else if (drop) for (const d of this.rows.splice(0, drop)) d.remove();
      while (this.rows.length > old) this.rows.pop().remove();
      for (let i = old; i < n; i++) {
        const d = this.row(g.back[i], -1);
        this.rows.push(d);
        this.box.append(d);
      }
      for (let y = 0; y < g.rows; y++) {
        const d = this.row(g.s[y], g.show && y === g.y ? g.x : -1);
        this.rows.push(d);
        this.box.append(d);
      }
      this.n = fast ? undefined : n;
      if (near || g.alt) this.el.scrollTop = this.el.scrollHeight;
    } else {
      const t = new Set(g.dirty);
      t.add(g.y);
      if (this.cy !== undefined) t.add(this.cy);
      for (const y of t) {
        if (y >= g.rows) continue;
        const d = this.row(g.s[y], g.show && y === g.y ? g.x : -1);
        this.rows[n + y].replaceWith(d);
        this.rows[n + y] = d;
      }
    }
    this.cy = g.y;
    g.all = false;
    g.dirty.clear();
  }
}
if (typeof module !== 'undefined') module.exports = { Grid, colour };
