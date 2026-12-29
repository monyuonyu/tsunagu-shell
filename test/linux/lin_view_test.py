#!/usr/bin/env python3
"""Linux の窓（tsh --view）の試験。相手は試し絵（test/demo.sh で組み立てる）。仮想の画面の中だけで、本物の画面には出さない
python3 test/linux/lin_view_test.py [撮った絵を置く場所]"""

import os, re, signal, socket, subprocess, sys, tempfile, time
from pathlib import Path

if not os.environ.get("TSU_XVFB"):
    e = {**os.environ, "TSU_XVFB": "1", "GDK_BACKEND": "x11"}
    e.pop("WAYLAND_DISPLAY", None)
    e["DBUS_SESSION_BUS_ADDRESS"] = "unix:path=/nonexistent"
    sys.exit(
        subprocess.run(
            [
                "xvfb-run",
                "-a",
                "-n",
                str(100 + os.getpid() % 800),
                "-s",
                "-screen 0 1600x1000x24",
                "python3",
                __file__,
                *sys.argv[1:],
            ],
            env=e,
        ).returncode
    )
R = Path(__file__).resolve().parents[2]
B = Path(os.environ.get("TSH_BIN") or R / "target/release/tsh").resolve()
DEMO = R / "target/demo/release/tsunagu"
T = Path(tempfile.mkdtemp(prefix="tsv-"))
ng = 0
s = socket.create_server(("127.0.0.1", 0))
H = s.getsockname()[1]
s.close()


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else str(x)[-500:], flush=True)
    ng += not c


def wait(f, t=8):
    e = time.time() + t
    while time.time() < e:
        if f():
            return True
        time.sleep(0.05)
    return False


sh = lambda *a, **k: subprocess.run([*map(str, a)], capture_output=True, text=True, **k)
xd = lambda *a: sh("xdotool", *a).stdout.strip()
log = lambda: (T / "log").read_text()
E = {**os.environ, "TSH_DIR": str(T / "c")}


def shot():
    d = subprocess.run(
        [
            "ffmpeg",
            "-v",
            "error",
            "-f",
            "x11grab",
            "-draw_mouse",
            "0",
            "-video_size",
            "1600x1000",
            "-i",
            os.environ["DISPLAY"],
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ],
        capture_output=True,
    ).stdout
    return lambda x, y: tuple(d[(int(y) * 1600 + int(x)) * 3 :][:3])


def bye(win):  # 窓の × を押したときの合図（WM_DELETE_WINDOW）を送る
    import ctypes as C

    x = C.CDLL("libX11.so.6")
    x.XOpenDisplay.restype = C.c_void_p
    d = C.c_void_p(x.XOpenDisplay(None))
    x.XInternAtom.restype = C.c_ulong
    a = [x.XInternAtom(d, n, 0) for n in (b"WM_PROTOCOLS", b"WM_DELETE_WINDOW")]

    class M(C.Structure):
        _fields_ = [
            ("type", C.c_int),
            ("serial", C.c_ulong),
            ("se", C.c_int),
            ("d", C.c_void_p),
            ("w", C.c_ulong),
            ("t", C.c_ulong),
            ("f", C.c_int),
            ("l", C.c_long * 5),
            ("pad", C.c_long * 12),
        ]

    m = M(33, 0, 1, d, win, a[0], 32, (C.c_long * 5)(a[1], 0, 0, 0, 0))
    x.XSendEvent(d, C.c_ulong(win), 0, C.c_long(0), C.byref(m))
    x.XFlush(d)


host = subprocess.Popen(
    [DEMO, "--listen", f"127.0.0.1:{H}", "--data", T / "h"],
    stdout=open(T / "log", "w"),
    env={
        **os.environ,
        "TSU_IN": str(T / "in"),
        "TSU_LOCK": str(T / "locked"),
        "TSU_SCREENS": str(T / "n"),
    },
)
time.sleep(0.5)
V = None
try:
    ok("登録していなければ断る", sh(B, "--view", "ためし", env=E).returncode == 255)
    k = sh(DEMO, "--data", T / "h", "--key", "--text").stdout.strip()
    me = sh(B, "--key", env=E).stdout.strip()
    r = sh(B, "--screen", "ためし", f"127.0.0.1:{H}", k, env=E)
    sh(DEMO, "--data", T / "h", "--allow", me, "--as", "窓", "--text")
    V = subprocess.Popen([B, "--view", "ためし"], env=E, stderr=open(T / "err", "w"))
    w = lambda: xd("search", "--class", "tsh").split("\n")[0]
    ok("窓が出る", wait(w), (r.stderr, (T / "err").read_text()))
    W = w()
    geo = lambda: dict(
        l.split("=") for l in xd("getwindowgeometry", "--shell", W).split("\n") if "=" in l
    )
    g = geo()
    gx, gy, gw, gh = [int(g[i]) for i in ("X", "Y", "WIDTH", "HEIGHT")]

    def at(x, y, W0=1000, H0=600):
        k = min(gw / W0, gh / H0)
        a, b = int(W0 * k), int(H0 * k)
        return gx + (gw - a) // 2 + x * a / W0, gy + (gh - b) // 2 + y * b / H0

    def cur():  # いま出ている矢印の形（幅・高さ・基準の点・真ん中の色）
        import ctypes as C

        x = C.CDLL("libX11.so.6")
        f = C.CDLL("libXfixes.so.3")
        x.XOpenDisplay.restype = C.c_void_p
        d = C.c_void_p(x.XOpenDisplay(None))

        class I(C.Structure):
            _fields_ = [
                ("x", C.c_short),
                ("y", C.c_short),
                ("w", C.c_ushort),
                ("h", C.c_ushort),
                ("hx", C.c_ushort),
                ("hy", C.c_ushort),
                ("n", C.c_ulong),
                ("p", C.POINTER(C.c_ulong)),
            ]

        f.XFixesGetCursorImage.restype = C.POINTER(I)
        i = f.XFixesGetCursorImage(d)[0]
        r = (i.w, i.h, i.hx, i.hy, hex(i.p[i.w * (i.h // 2) + i.w // 2] & 0xFFFFFFFF))
        x.XCloseDisplay(d)
        return r

    xd("mousemove", str(gx + gw // 2), str(gy + gh // 2))
    ok("矢印が相手と同じ形になる", wait(lambda: cur() == (12, 20, 2, 3, "0xffff0000"), 6), cur())
    xd("mousemove", "2", "2")
    ok("　窓の外では元の形", wait(lambda: cur()[4] != "0xffff0000"), cur())
    m = re.search(r"大きさ (\d+)x(\d+)", log())
    near = lambda p, q, d=12: all(abs(a - b) <= d for a, b in zip(p, q))
    ok(
        "絵の色が正しい",
        wait(lambda: near(shot()(*at(800, 300))[1:], (100, 200), 14), 8),
        shot()(*at(800, 300)),
    )
    c = set()
    for _ in range(25):
        p = shot()(*at(130, 130))
        c.add("赤" if p[0] > 180 else "緑" if p[1] > 180 else "?")
        time.sleep(0.04)
    ok("動く所が動く", {"赤", "緑"} <= c, c)
    ok("題名に相手の名前", xd("getwindowname", W) != "", xd("getwindowname", W))
    xd("windowfocus", W)
    x, y = at(500, 300)
    xd("mousemove", int(x), int(y))
    xd("click", "1")
    ok(
        "クリックが正しい場所に届く",
        wait(
            lambda: re.search(
                r"Move\((49[89]|50[012]), (29[89]|30[012])\)\n操作 Button\(0, true\)\n操作 Button\(0, false\)",
                log(),
            )
        ),
        log(),
    )
    xd("click", "3")
    ok("右のボタン", wait(lambda: "Button(1, true)" in log()))
    xd("click", "5")
    ok("ホイール", wait(lambda: "Wheel(0, -120)" in log()))
    xd("key", "a")
    xd("key", "shift+b")
    xd("key", "Return")
    xd("key", "F5")
    ok(
        "キーが届く",
        wait(
            lambda: all(
                z in log()
                for z in (
                    "Key(65, true)",
                    "Key(65, false)",
                    "Key(16, true)\n操作 Key(66, true)",
                    "Key(13, true)",
                    "Key(116, true)",
                )
            )
        ),
        log(),
    )
    n = len(log())
    xd("keydown", "x")
    time.sleep(1.2)
    xd("keyup", "x")
    time.sleep(0.3)
    z = log()[n:]
    ok(
        "押しっぱなしの間に、離したことにしない",
        z.count("Key(88, false)") == 1 and z.count("Key(88, true)") >= 1,
        z,
    )
    subprocess.run(["xsel", "-ib"], input="手元の文字 1\n2", text=True)
    xd("key", "ctrl+v")
    ok(
        "手元でコピーした文字を、渡してから貼る",
        wait(lambda: re.search(r'クリップボード "手元の文字 1\\n2"[\s\S]*Key\(86, true\)', log())),
        log(),
    )
    xd("key", "ctrl+c")
    ok(
        "相手のコピーが、手元に入る",
        wait(lambda: sh("xsel", "-ob", timeout=5).stdout == "手元の文字 1\n2", 6),
        sh("xsel", "-ob").stdout,
    )

    def own(t, data):  # 手元のソフトのふりをして、クリップボードに入れておく
        c = "import sys,gi;gi.require_version('Gtk','3.0');gi.require_version('Gdk','3.0');from gi.repository import Gtk,Gdk,GLib,GdkPixbuf\nc=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD);k,f=sys.argv[1:3]\nif k=='png': c.set_image(GdkPixbuf.Pixbuf.new_from_file(f))\nelse:\n  w=Gtk.Window();d=open(f,'rb').read();w.realize();Gtk.selection_add_target(w,Gdk.SELECTION_CLIPBOARD,Gdk.Atom.intern('text/uri-list',False),0);w.connect('selection-get',lambda w,s,i,t:s.set(s.get_target(),8,d));Gtk.selection_owner_set(w,Gdk.SELECTION_CLIPBOARD,0)\nprint('ok',flush=True);GLib.timeout_add_seconds(12,Gtk.main_quit);Gtk.main()"
        p = subprocess.Popen(["/usr/bin/python3", "-c", c, t, str(data)], stdout=subprocess.PIPE)
        p.stdout.readline()
        time.sleep(0.3)
        return p

    png = T / "big.png"
    sh(
        "ffmpeg",
        "-v",
        "error",
        "-f",
        "lavfi",
        "-i",
        "nullsrc=s=640x400,geq=random(1)*255:128:128",
        "-frames:v",
        "1",
        png,
    )
    print("  画像", png.stat().st_size, "バイト")
    xd("windowfocus", W)
    q = own("png", png)
    n = len(log())
    xd("key", "ctrl+v")
    ok(
        "手元の画像（大きい物）を、渡してから貼る",
        wait(lambda: re.search(r"画像 640x400[\s\S]*Key\(86, true\)", log()[n:]), 12),
        log()[n:],
    )
    q.kill()
    xd("key", "ctrl+c")
    got = lambda: subprocess.run(
        [
            "/usr/bin/python3",
            "-c",
            "import gi;gi.require_version('Gtk','3.0');from gi.repository import Gtk,Gdk;p=Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_image();print(p and (p.get_width(),p.get_height()))",
        ],
        capture_output=True,
        text=True,
        timeout=8,
    ).stdout.strip()
    ok("相手の画像が、手元に入る", wait(lambda: got() == "(640, 400)", 10), got())
    f = T / "日本 語.txt"
    f.write_text("なかみ")
    (T / "ふぉるだ/中").mkdir(parents=True)
    (T / "ふぉるだ/中/x.txt").write_text("X")
    from urllib.parse import quote

    u = T / "u"
    u.write_bytes("".join("file://" + quote(str(z)) + "\r\n" for z in (f, T / "ふぉるだ")).encode())
    q = own("uri", u)
    n = len(log())
    xd("key", "ctrl+v")
    put = lambda: (
        {
            str(z.relative_to(T / "in")).split("/", 1)[1]: z.read_text()
            for z in (T / "in").rglob("*")
            if z.is_file()
        }
        if (T / "in").exists()
        else {}
    )
    ok(
        "手元のファイルとフォルダーを、渡してから貼る",
        wait(
            lambda: put().get("日本 語.txt") == "なかみ"
            and put().get("ふぉるだ/中/x.txt") == "X"
            and "Key(86, true)" in log()[n:],
            12,
        ),
        (put(), log()[n:]),
    )
    q.kill()
    xd("key", "ctrl+c")
    tg = lambda: sh(
        "/usr/bin/python3",
        "-c",
        "import gi;gi.require_version('Gtk','3.0');from gi.repository import Gtk,Gdk;print(*(Gtk.Clipboard.get(Gdk.SELECTION_CLIPBOARD).wait_for_uris() or []))",
    ).stdout.split()
    from urllib.parse import unquote

    ok(
        "相手のファイルが、手元に入る（フォルダーは zip）",
        wait(lambda: len(tg()) == 2, 12)
        and Path(unquote(tg()[0][7:])).read_text() == "なかみ"
        and tg()[1].endswith(".zip"),
        tg(),
    )
    c0 = shot()(*at(900, 60))
    xd("windowsize", W, 700, 700)
    ok("大きさを変えても、比を保って真ん中に出る", wait(lambda: int(geo()["WIDTH"]) == 700))
    time.sleep(0.5)
    g = geo()
    gx, gy, gw, gh = [int(g[i]) for i in ("X", "Y", "WIDTH", "HEIGHT")]
    p = shot()
    ok(
        "　色も合う・余白は黒",
        near(p(*at(900, 60)), c0, 10) and near(p(gx + 350, gy + 20), (0, 0, 0), 3),
        (p(*at(900, 60)), c0, p(gx + 350, gy + 20)),
    )
    x, y = at(700, 200)
    n = len(log())
    xd("mousemove", int(x), int(y))
    ok(
        "　指す場所も合う",
        wait(lambda: re.search(r"Move\((69\d|70\d), (19\d|20\d)\)", log()[n:])),
        log()[n:],
    )
    if sys.argv[1:]:
        sh("import", "-window", "root", sys.argv[1] + "/view.png")
    name = lambda: xd("getwindowname", W)
    ok("画面が 1 枚なら、題名に足さない", "画面 1" not in name(), name())
    (T / "n").write_text("3")
    ok("相手の画面が 3 枚になったら、題名で知らせる", wait(lambda: "画面 1／3" in name()), name())
    xd("windowfocus", W)
    n = len(log())
    xd("key", "ctrl+alt+2")
    ok(
        "Ctrl＋Alt＋2 で画面 2",
        wait(
            lambda: "画面 2／3" in name() and near(shot()(*at(40, 40, 800, 500)), (255, 255, 0), 30)
        ),
        (name(), shot()(*at(40, 40, 800, 500))),
    )
    ok("　相手には数字を打たない", "Key(50" not in log()[n:] and "Pick(1)" in log()[n:], log()[n:])
    x, y = at(400, 250, 800, 500)
    n = len(log())
    xd("mousemove", int(x), int(y))
    ok(
        "　指す場所も合う",
        wait(lambda: re.search(r"Move\((39\d|40\d), (24\d|25\d)\)", log()[n:])),
        log()[n:],
    )
    xd("key", "ctrl+alt+0")
    ok(
        "Ctrl＋Alt＋0 で全部",
        wait(
            lambda: "全部の画面（3 枚）" in name() and near(shot()(*at(40, 40)), (0, 255, 255), 30)
        ),
        name(),
    )
    (T / "n").write_text("1")
    ok("1 枚に戻る", wait(lambda: "画面 1" not in name() and "全部" not in name()), name())
    n = len(log())
    xd("key", "ctrl+alt+2")
    ok("　1 枚のときは、そのまま相手に打つ", wait(lambda: "Key(50, true)" in log()[n:]), log()[n:])
    (T / "locked").touch()
    ok(
        "入れないときは題名で知らせる",
        wait(lambda: "入れません" in xd("getwindowname", W), 6),
        xd("getwindowname", W),
    )
    (T / "locked").unlink()
    ok("　解けたら消える", wait(lambda: "入れません" not in xd("getwindowname", W), 8))
    xd("keydown", "shift")
    wait(lambda: log().rstrip().endswith("Key(16, true)"))
    xd("windowclose", W)
    xd("keyup", "shift")
    ok(
        "窓を閉じると終わり、押したままを離す",
        wait(lambda: V.poll() is not None, 6)
        and wait(lambda: "離した" in log()[-200:] or log().count("Key(16, false)") >= 2),
        log()[-200:],
    )
    V = subprocess.Popen([B, "--view", "ためし"], env=E, stderr=open(T / "err", "w"))
    wait(w)
    time.sleep(1)
    bye(int(w()))
    ok("「閉じる」の合図で、正しく終わる", wait(lambda: V.poll() == 0, 5), V.poll())
    V = subprocess.Popen([B, "--view", "ためし"], env=E, stderr=open(T / "err", "w"))
    wait(w)
    time.sleep(1)
    host.kill()
    ok(
        "相手が消えたら、理由を出して閉じる",
        wait(lambda: V.poll() == 255, 8) and "切れ" in (T / "err").read_text(),
        (T / "err").read_text(),
    )
finally:
    host.kill()
    if V:
        V.kill()
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
