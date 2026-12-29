#!/usr/bin/env python3
"""Linux の相手の一覧の窓（tsh）の試験。相手は試し絵（test/demo.sh で組み立てる）。仮想の画面の中だけで、本物の画面には出さない
python3 test/linux/lin_list_test.py [撮った絵を置く場所]"""

import os, socket, subprocess, sys, tempfile, time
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
T = Path(tempfile.mkdtemp(prefix="tsl-"))
ng = 0
s = socket.create_server(("127.0.0.1", 0))
H = s.getsockname()[1]
s.close()
P = sys.argv[1] if sys.argv[1:] else None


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
E = {**os.environ, "TSH_DIR": str(T / "c")}
ls = lambda c: [x for x in xd("search", "--classname", c).split("\n") if x]


def shot(name=None):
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
    if P and name:
        sh("import", "-window", L, f"{P}/{name}.png")
    return lambda x, y: tuple(d[(int(gy + y) * 1600 + int(gx + x)) * 3 :][:3])


near = lambda p, q, d=6: all(abs(a - b) <= d for a, b in zip(p, q))
GREEN, GRAY, BLUE = (0x2E, 0x9E, 0x5B), (0x9A, 0xA1, 0xA9), (0x1F, 0x5F, 0xBF)
dot = lambda i: shot()(93, 84 + 78 * i + 47)
host = subprocess.Popen(
    [DEMO, "--listen", f"127.0.0.1:{H}", "--data", T / "h"],
    stdout=open(T / "log", "w"),
    env=os.environ,
)
time.sleep(0.5)
V = None
try:
    V = subprocess.Popen([B], env=E, stderr=open(T / "err", "w"))
    ok("相手がいなくても窓が出る", wait(lambda: ls("tsh-list")), (T / "err").read_text())
    L = ls("tsh-list")[0]
    g = dict(l.split("=") for l in xd("getwindowgeometry", "--shell", L).split("\n") if "=" in l)
    gx, gy = int(g["X"]), int(g["Y"])
    time.sleep(0.5)
    shot("empty")
    k = sh(DEMO, "--data", T / "h", "--key", "--text").stdout.strip()
    me = sh(B, "--key", env=E).stdout.strip()
    sh(B, "--screen", "試しの機械", f"127.0.0.1:{H}", k, env=E)
    sh(
        B,
        "--screen",
        "とても長い名前の、いまは電源の入っていない機械（二階の書斎の奥の棚）",
        "127.0.0.1:9",
        k,
        env=E,
    )
    sh(DEMO, "--data", T / "h", "--allow", me, "--as", "窓", "--text")
    ok(
        "窓を出したまま足した相手が並ぶ・つながる物は緑",
        wait(lambda: near(dot(0), GREEN), 12),
        dot(0),
    )
    ok("届かない物は灰色", wait(lambda: near(dot(1), GRAY), 4), dot(1))
    shot("list")
    at = lambda i: xd("mousemove", str(gx + 200), str(gy + 84 + 78 * i + 34))
    p0 = shot()(300, 90)
    at(0)
    ok("乗せると色が変わる", wait(lambda: shot()(300, 90) != p0))
    xd("click", "1")
    ok(
        "押すと、その画面が開く",
        wait(lambda: ls("^tsh$"), 10),
        (ls("tsh"), (T / "err").read_text()),
    )
    time.sleep(0.8)
    xd("windowraise", L)
    ok("　一覧では「開いています」", wait(lambda: near(dot(0), BLUE)), dot(0))
    shot("open")
    n = len(ls("^tsh$"))
    xd("windowfocus", L)
    xd("key", "--window", L, "Return")
    xd("windowraise", L)
    time.sleep(1.5)
    ok("　もう一度押しても増えない", len(ls("^tsh$")) == n, ls("^tsh$"))
    xd("windowclose", ls("^tsh$")[0])
    ok("　閉じると元に戻る", wait(lambda: near(dot(0), GREEN)), dot(0))
    xd("windowfocus", L)
    xd("mousemove", "5", "5")
    xd("key", "Down")
    xd("key", "Return")
    q = lambda: (
        lambda p: sum(
            p(x, y)[0] > 150 and p(x, y)[1] < 110 for x in range(22, 300) for y in range(438, 456)
        )
    )(shot())
    ok(
        "矢印と Enter で開く。だめなら、わけが下に出る",
        wait(lambda: near(dot(1), GRAY) and q() > 20, 12),
        (dot(1), q()),
    )
    shot("fail")
    ok("　一覧は残る", V.poll() is None)
    for i in range(12):
        sh(B, "--screen", f"機械 {i}", f"127.0.0.1:{H}", k, env=E)
    time.sleep(9)
    xd("key", *["Down"] * 20)
    time.sleep(0.6)
    p = shot("many")
    ok(
        "多いときは、選んだ物まで送る（いちばん下のカードに青いふち）",
        any(near(p(200, y), BLUE, 40) for y in range(398, 408)),
        [p(200, y) for y in range(395, 410)],
    )
    xd("mousemove", str(gx + 200), str(gy + 520 - 36))
    xd("click", "1")
    time.sleep(0.4)
    xd("mousemove", str(gx + 440 - 60), str(gy + 108))
    xd("click", "1")
    ok(
        "この機械の鍵をコピーできる",
        wait(lambda: sh("xsel", "-ob", timeout=5).stdout.strip() == me),
        sh("xsel", "-ob").stdout,
    )
    put = lambda t: (
        subprocess.run(["xsel", "-ib"], input=t, text=True),
        xd("key", "ctrl+v"),
        time.sleep(0.4),
    )
    hosts = lambda: (T / "c/hosts.txt").read_text()
    n0 = hosts()
    xd("mousemove", str(gx + 440 - 150), str(gy + 520 - 36))
    xd("click", "1")
    time.sleep(0.3)
    shot("add")
    ok("空では登録しない", hosts() == n0)
    xd("type", "Box-3x")
    xd("key", "BackSpace")
    put("居間の")
    xd("key", "Tab")
    xd("type", f"127.0.0.1:{H}")
    xd("key", "Tab")
    put("だめな鍵")
    xd("key", "Return")
    time.sleep(0.4)
    shot("bad")
    ok("変な鍵では登録しない", hosts() == n0)
    xd("key", *["BackSpace"] * 4)
    put(k + "\n")
    shot("filled")
    xd("key", "Return")
    ok(
        "欄に打って・貼って登録できる",
        wait(lambda: f"Box-3居間の\t127.0.0.1:{H}\t" in hosts()),
        hosts()[-300:],
    )
    time.sleep(0.5)
    shot("added")
    ok("　足した相手が選ばれて見える", any(near(shot()(200, y), BLUE, 40) for y in range(442, 452)))
    xd("key", *["Down"] * 20)
    xd("key", "Delete")
    time.sleep(0.4)
    shot("ask")
    ok("Delete 1 回では消えない", "居間の" in hosts())
    xd("key", "Up")
    xd("key", "Down")
    xd("key", "Delete")
    time.sleep(0.3)
    ok("　動かすと、数え直す", "居間の" in hosts())
    xd("key", "Delete")
    ok(
        "　続けて 2 回で消える",
        wait(lambda: "居間の" not in hosts()) and len(hosts().split("\n")) == len(n0.split("\n")),
        hosts()[-300:],
    )
    xd("mousemove", str(gx + 390), str(gy + 36))
    p0 = shot()(395, 24)
    xd("click", "1")
    time.sleep(0.5)
    shot("set")
    ok(
        "設定が開く（この機械の登録の道具）",
        near(shot()(24, 94 + 22), (255, 255, 255)) and shot()(200, 500) == (0xF5, 0xF6, 0xF8),
        (shot()(24, 116), shot()(200, 500)),
    )
    xd("key", "Escape")
    time.sleep(0.4)
    ok("　Esc で一覧に戻る", V.poll() is None and near(shot()(30, 520 - 36), (255, 255, 255)))
    xd("windowsize", L, 700, 400)
    time.sleep(0.6)
    shot("wide")
    ok(
        "大きさを変えても動く",
        V.poll() is None and near(shot()(690, 5), (0xF5, 0xF6, 0xF8)),
        V.poll(),
    )
    xd("key", "Escape")
    ok("Esc で閉じる", wait(lambda: V.poll() == 0), V.poll())
finally:
    host.kill()
    if V:
        V.kill()
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
