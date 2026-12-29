#!/usr/bin/env python3
"""画面が何枚かある机。本物の mutter を、専用の場所で「画面なし」のまま起こし、仮想の画面を 3 枚つなぐ（いま使っている机には触れない）
先に: cargo build --release -p tsunagu-host --example screens     python3 test/linux/lin_screens_test.py
"""

import os, re, shutil, signal, subprocess, sys, tempfile, time
from pathlib import Path

if "TSU_IN" not in os.environ:
    d = tempfile.mkdtemp(prefix="tsu-scr")
    os.mkdir(d + "/run", 0o700)
    e = {
        k: v
        for k, v in os.environ.items()
        if k not in ("DISPLAY", "WAYLAND_DISPLAY", "DBUS_SESSION_BUS_ADDRESS")
    }
    e |= {
        "TSU_IN": d,
        "XDG_RUNTIME_DIR": d + "/run",
        "XDG_CONFIG_HOME": d + "/conf",
        "GSETTINGS_BACKEND": "keyfile",
        "GDK_BACKEND": "wayland",
    }
    r = subprocess.run(
        ["dbus-run-session", "--", sys.executable, __file__, *sys.argv[1:]], env=e
    ).returncode
    shutil.rmtree(d, ignore_errors=True)
    sys.exit(r)
D = Path(os.environ["TSU_IN"])
LOG = "logical" in sys.argv  # 机の座標が、拡大後の大きさ（小数の拡大率を許す設定）
if LOG:
    (D / "conf/glib-2.0/settings").mkdir(parents=True, exist_ok=True)
    (D / "conf/glib-2.0/settings/keyfile").write_text(
        "[org/gnome/mutter]\nexperimental-features=['scale-monitor-framebuffer']\n"
    )
X = Path(
    os.environ.get("TSU_SCREENS_BIN")
    or Path(__file__).resolve().parents[2] / "target/release/examples/screens"
)
ng = 0
kids = []


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else "… " + str(x)[-600:], flush=True)
    ng += not c


def go(*a, **k):
    p = subprocess.Popen(a, stderr=open(D / f"{Path(a[0]).name}.log", "a"), **k)
    kids.append(p)
    return p


def wait(f, t=6):
    e = time.time() + t
    while time.time() < e:
        if f():
            return True
        time.sleep(0.03)
    return False


WIN = """import gi,sys;gi.require_version('Gtk','3.0');from gi.repository import Gtk,Gdk,GLib
d=Gdk.Display.get_default();s=Gdk.Screen.get_default();out=open(sys.argv[1],'a',buffering=1)
def make(n):
    c=['#ff0000','#00ff00','#0000ff'][n];w=Gtk.Window();p=Gtk.CssProvider();p.load_from_data(f'window{{background:{c}}}'.encode());w.get_style_context().add_provider(p,800);w.add_events(0x3ffffe);w.connect('button-press-event',lambda w,e:print('at',n,round(e.x),round(e.y),file=out));w.fullscreen_on_monitor(s,n);w.show_all()
for n in range(d.get_n_monitors()):make(n);g=d.get_monitor(n).get_geometry();print('mon',n,g.x,g.y,g.width,g.height,file=out)
Gtk.main()"""
APPLY = """import sys
from gi.repository import Gio,GLib
b=Gio.bus_get_sync(Gio.BusType.SESSION);A=('org.gnome.Mutter.DisplayConfig','/org/gnome/Mutter/DisplayConfig','org.gnome.Mutter.DisplayConfig')
st=b.call_sync(*A,'GetCurrentState',None,None,0,-1).unpack();mode={m[0][0]:next(o[0] for o in m[1] if o[6].get('is-current') or o[6].get('is-preferred')) for m in st[1]}
L=[(x,y,s,t,bool(p),[(c,mode[c],{})]) for x,y,s,t,p,c in eval(sys.argv[1])]
b.call_sync(*A,'ApplyMonitorsConfig',GLib.Variant('(uua(iiduba(ssa{sv}))a{sv})',(st[0],1,L,{'layout-mode':GLib.Variant('u',1)} if st[3].get('supports-changing-layout-mode') else {})),None,0,-1)"""
try:
    go("pipewire")
    time.sleep(0.4)
    go("wireplumber")
    time.sleep(0.6)
    go(
        "mutter",
        "--headless",
        "--wayland",
        "--no-x11",
        "--wayland-display",
        "tsu-0",
        "--virtual-monitor",
        "1920x1080",
        "--virtual-monitor",
        "1280x1024",
        "--virtual-monitor",
        "1600x900",
        stdout=subprocess.DEVNULL,
    )
    wait(lambda: (D / "run/tsu-0").exists(), 10)
    time.sleep(1)
    os.environ["WAYLAND_DISPLAY"] = "tsu-0"

    def windows():
        p = go("/usr/bin/python3", "-c", WIN, str(D / "o"))
        wait(lambda: "mon" in out())
        time.sleep(1.2)
        return p

    out = lambda: (D / "o").read_text() if (D / "o").exists() else ""
    box = windows()
    p = go(str(X), stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    ask = lambda l: (p.stdin.write(l + "\n"), p.stdin.flush(), p.stdout.readline().strip())[2]

    def check(n, f):
        r = see(f)
        ok(n, f(r), r)

    def see(f, t=7):
        e = time.time() + t
        while not f(r := ask("see")) and time.time() < e:
            pass
        return r

    def apply(s):
        r = subprocess.run(["/usr/bin/python3", "-c", APPLY, s], capture_output=True, text=True)
        r.returncode and print("  並べ替えに失敗:", r.stderr[-300:])

    near = (
        lambda s, i, want: "color=" in s
        and (m := re.search(rf"\b{i}:(\d+),(\d+),(\d+)", s.split("color=")[1]))
        and all(abs(int(a) - b) < 40 for a, b in zip(m.groups(), want))
    )
    R, G, B = (255, 0, 0), (0, 255, 0), (0, 0, 255)
    T1 = "はじめは主の画面。3 枚が見つかる"
    check(
        T1,
        lambda r: r.startswith("now=0 size=Some((1920, 1080))")
        and "panes=0,0,1920x1080* 1920,0,1280x1024 3200,0,1600x900" in r
        and near(r, 0, R),
    )
    for k, size, c in ((1, "(1280, 1024)", G), (2, "(1600, 900)", B)):
        ask(f"pick {k}")
        check(
            f"画面 {k+1} に切り替わる",
            lambda r: f"now={k} size=Some({size})" in r and near(r, k, c),
        )
        ask("click 300 200")
        ok("　指した場所が合う", wait(lambda: f"at {k} 300 200" in out(), 3), out()[-200:])
    ask("pick 255")
    check(
        "全部を並べて見る",
        lambda r: "now=255 size=Some((4800, 1080))" in r
        and near(r, 0, R)
        and near(r, 1, G)
        and near(r, 2, B),
    )
    ask("click 2020 150")
    ok("　指した場所が合う（2 枚目の上）", wait(lambda: "at 1 100 150" in out(), 3), out()[-200:])
    ask("click 3300 250")
    ok("　指した場所が合う（3 枚目の上）", wait(lambda: "at 2 100 250" in out(), 3), out()[-200:])
    print("   動画:", ask("film"))
    # 抜く: 3 枚目を見ている間に、3 枚目が無くなる → 主の画面へ。残った画面は使える
    ask("pick 2")
    check("　3 枚目", lambda r: r.startswith("now=2 "))
    apply("[(0,0,1.0,0,1,'Meta-0'),(1920,0,1.0,0,0,'Meta-1')]")
    check(
        "見ている画面が抜けたら、主の画面へ移る",
        lambda r: r.startswith("now=0 size=Some((1920, 1080))") and "3200" not in r,
    )
    apply("[(0,0,1.0,0,1,'Meta-0'),(1920,0,1.0,0,0,'Meta-1'),(3200,0,1.0,0,0,'Meta-2')]")
    check(
        "挿し直したら、選んでいた画面に戻る", lambda r: r.startswith("now=2 size=Some((1600, 900))")
    )
    apply("[(0,0,1.0,0,1,'Meta-0'),(1920,0,1.0,0,0,'Meta-2')]")
    check(
        "手前の画面が抜けて番号がずれても、同じ画面を見続ける",
        lambda r: r.startswith("now=1 size=Some((1600, 900))"),
    )
    ask("pick 0")
    check("　ほかの画面に移れる", lambda r: r.startswith("now=0 size=Some((1920, 1080))"))
    ask("pick 1")
    check("　戻れる", lambda r: r.startswith("now=1 size=Some((1600, 900))"))
    # 主の画面と並びを変える（主が右・もう 1 枚が左でマイナスにはならない）・拡大率・向き
    apply("[(1280,0,1.0,0,1,'Meta-0'),(0,0,1.0,0,0,'Meta-1')]")
    ask("pick 254")
    check(
        "並べ替えても、主の画面が分かる",
        lambda r: r.startswith("now=1 size=Some((1920, 1080))") and "1280,0,1920x1080*" in r,
    )
    ask("pick 255")
    check("　全部", lambda r: "size=Some((3200, 1080))" in r)
    apply("[(0,0,1.0,1,1,'Meta-0'),(1080,0,1.0,0,0,'Meta-1')]")
    see(lambda r: "1080x1920*" in r)
    ask("pick 0")
    check("縦に回した画面", lambda r: "size=Some((1080, 1920))" in r and "0,0,1080x1920*" in r)
    # 主の画面だけ 2 倍。絵の細かさ（size）が机の座標と違っても、指した所が合うか
    MODE = subprocess.run(
        [
            "/usr/bin/python3",
            "-c",
            "from gi.repository import Gio;print(Gio.bus_get_sync(2).call_sync('org.gnome.Mutter.DisplayConfig','/org/gnome/Mutter/DisplayConfig','org.gnome.Mutter.DisplayConfig','GetCurrentState',None,None,0,-1,None).unpack()[3].get('layout-mode'))",
        ],
        capture_output=True,
        text=True,
    ).stdout.strip()
    print("   座標の数え方", MODE, "（1 拡大後・2 画素。新しい GNOME は、はじめから 1）")
    W1, H1 = (960, 540) if MODE == "1" else (1920, 1080)
    apply(f"[(0,0,2.0,0,1,'Meta-0'),({W1},0,1.0,0,0,'Meta-1')]")
    see(lambda r: f"0,0,{W1}x{H1}*" in r and f"{W1},0,1280x" in r)
    box.kill()
    box.wait()
    (D / "o").write_text("")
    box = windows()
    print("  ", out().split("\n")[:2])
    size = lambda r: map(int, re.search(r"size=Some\(\((\d+), (\d+)\)\)", r).groups())
    hit = lambda k, a, b: wait(
        lambda: any(
            abs(int(x) - a) <= 1 and abs(int(y) - b) <= 1
            for x, y in re.findall(rf"at {k} (\d+) (\d+)", out())
        ),
        3,
    )
    for k, c, (lw, lh) in ((0, R, (960, 540)), (1, G, (1280, 1024))):
        ask(f"pick {k}")
        check(f"拡大率の違う画面 {k+1}", lambda r: f"now={k} " in r and near(r, k, c))
        r = ask("see")
        w, h = size(r)
        print("  ", r)
        ask(f"click {w//4} {h//4}")
        ok("　指した場所が合う", hit(k, lw // 4, lh // 4), (out()[-200:], (lw // 4, lh // 4)))
    ask("pick 255")
    check("　全部", lambda r: "now=255 " in r and near(r, 0, R) and near(r, 1, G))
    r = ask("see")
    print("  ", r)
    w, h = size(r)
    (D / "o").write_text("")
    ask(f"click {(W1+320)*w//(W1+1280)} {256*h//max(H1,1024)}")
    ok("　指した場所が合う（2 枚目の上）", hit(1, 320, 256), out()[-200:])
    apply("[(0,0,1.0,0,1,'Meta-0')]")
    check(
        "1 枚だけになる",
        lambda r: r.startswith("now=0 size=Some((1920, 1080))") and r.count("x1080*") == 1,
    )
    ask("pick 255")
    check("　「全部」は、その 1 枚", lambda r: r.startswith("now=0 "))
finally:
    for k in reversed(kids):
        k.poll() is None and k.kill()
        k.wait()
if ng and os.environ.get("TSU_LOGS"):
    for f in D.glob("*.log"):
        print("──", f.name)
        print(f.read_text(errors="replace")[-2500:])
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
