#!/usr/bin/env python3
"""画面が何枚かある Windows。GitHub の使い捨ての機械に仮想の画面を足して試す（.github/workflows/tsh-windows.yml）。画面の並びを変えるので、人が使っている機械では動かさない
python test/windows/win_screens_test.py screens.exe"""

import ctypes as C, ctypes.wintypes as W, os, re, subprocess, sys, threading, time, tkinter as tk

if not os.environ.get("GITHUB_ACTIONS"):
    sys.exit("使い捨ての機械でだけ動かします")
sys.stdout.reconfigure(encoding="utf-8")
u = C.windll.user32
u.SetProcessDpiAwarenessContext(C.c_void_p(-4))
ng = 0


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else "… " + str(x)[-700:], flush=True)
    ng += not c


class MI(C.Structure):
    _fields_ = [("sz", W.DWORD), ("r", W.RECT), ("w", W.RECT), ("fl", W.DWORD), ("n", W.WCHAR * 32)]


def mons():
    v = []
    F = C.WINFUNCTYPE(C.c_int, C.c_void_p, C.c_void_p, C.c_void_p, C.c_void_p)

    def f(h, *_):
        i = MI(sz=C.sizeof(MI))
        u.GetMonitorInfoW(C.c_void_p(h), C.byref(i))
        v.append((i.r.left, i.r.top, i.r.right - i.r.left, i.r.bottom - i.r.top, i.fl & 1, i.n))
        return 1

    u.EnumDisplayMonitors(None, None, F(f), None)
    return sorted(v)


class DM(C.Structure):
    _fields_ = [
        ("name", W.WCHAR * 32),
        ("a", W.WORD * 2),
        ("size", W.WORD),
        ("ex", W.WORD),
        ("f", W.DWORD),
        ("x", C.c_long),
        ("y", C.c_long),
        ("rot", W.DWORD),
        ("fo", W.DWORD),
        ("b", C.c_short * 5),
        ("form", W.WCHAR * 32),
        ("lp", W.WORD),
        ("bpp", W.DWORD),
        ("w", W.DWORD),
        ("h", W.DWORD),
        ("g", W.DWORD),
        ("hz", W.DWORD),
        ("z", W.DWORD * 8),
    ]


def put(n, **k):  # x,y,w,h,rot。w=h=0 で外す
    d = DM()
    d.size = C.sizeof(DM)
    u.EnumDisplaySettingsW(n, 0xFFFFFFFF, C.byref(d))
    bit = {"x": 0x20, "y": 0x20, "w": 0x80000, "h": 0x100000, "rot": 0x80}
    d.f = 0
    for a, b in k.items():
        setattr(d, a, b)
        d.f |= bit[a]
    r = u.ChangeDisplaySettingsExW(n, C.byref(d), None, 0x10000001, None)
    u.ChangeDisplaySettingsExW(None, None, None, 0, None)
    return r


col = ["#ff0000", "#00ff00", "#0000ff", "#ffff00"]
RGB = [(255, 0, 0), (0, 255, 0), (0, 0, 255), (255, 255, 0)]
hits = []
root = None
wins = {}


def pos():
    q = W.POINT()
    u.GetCursorPos(C.byref(q))
    return q.x, q.y


def paint():
    """それぞれの画面いっぱいに、決まった色の窓を置く"""
    done = threading.Event()

    def f():
        for w in wins.values():
            w.destroy()
        wins.clear()
        for i, m in enumerate(mons()):
            w = tk.Toplevel(root, bg=col[i])
            w.overrideredirect(1)
            w.attributes("-topmost", 1)
            w.geometry(f"{m[2]}x{m[3]}+{m[0]}+{m[1]}")
            w.bind("<Button-1>", lambda e, i=i: hits.append((i, *pos(), e.x_root, e.y_root)))
            wins[i] = w
            w.update()
            u.SetWindowPos(
                C.c_void_p(int(w.frame(), 16)), C.c_void_p(-1), m[0], m[1], m[2], m[3], 0x40
            )
        done.set()

    root.after(0, f)
    done.wait(10)
    time.sleep(0.6)


def clear():
    """ほかの窓（使い捨ての機械が始めに出す物）がかぶっていたら、名前を書いて、どくまで置き直す"""
    u.SetCursorPos(9, 9)  # 色を見る所から、矢印をどける
    u.WindowFromPoint.restype = C.c_void_p
    u.GetAncestor.restype = C.c_void_p
    said = set()
    for _ in range(20):
        paint()
        bad = []
        for i, m in enumerate(mons()):
            h = u.WindowFromPoint(W.POINT(m[0] + m[2] // 2, m[1] + m[3] // 2))
            b = C.create_unicode_buffer(200)
            t = C.create_unicode_buffer(200)
            u.GetClassNameW(C.c_void_p(h), b, 200)
            u.GetWindowTextW(C.c_void_p(h), t, 200)
            if not b.value.startswith("Tk"):
                bad.append((i, b.value, t.value))
        if not bad:
            return
        if str(bad) not in said:
            said.add(str(bad))
            print("   かぶっている窓", bad, flush=True)
        time.sleep(0.5)


def main():
    M = mons()
    os.makedirs(os.path.join(os.environ["LOCALAPPDATA"], "tsunagu"), exist_ok=True)
    print("はじめ", M, flush=True)
    if len(M) < 2:
        return ok("仮想の画面がつながっている", False, M)
    for bare in (0, 1):
        way = "DXGI" if bare else "GDI"
        print("──", way, flush=True)
        clear()
        M = mons()
        p = subprocess.Popen(
            [sys.argv[1]],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            encoding="utf-8",
            env={**os.environ, **({"TSU_BARE": "1"} if bare else {})},
        )
        ask = lambda l: (p.stdin.write(l + "\n"), p.stdin.flush(), p.stdout.readline().strip())[2]
        near = lambda r, i, want: (
            m := re.search(rf"\b{i}:(\d+),(\d+),(\d+)", r.split("color=")[-1])
        ) and all(abs(int(a) - b) < 40 for a, b in zip(m.groups(), want))

        def check(n, f, t=10):
            e = time.time() + t
            while not f(r := ask("see")) and time.time() < e:
                pass
            ok(n, f(r), r)
            if not f(r):
                os.makedirs("shots", exist_ok=True)
                ask(f"shot shots/{way}-{ng}.png")
            return r

        def hit(n, k, x, y, ox, oy):
            hits.clear()
            ask(f"click {x} {y}")
            e = time.time() + 4
            while not hits and time.time() < e:
                time.sleep(0.03)
            ok(n, [h[:3] for h in hits[:1]] == [(k, ox, oy)], (hits, (k, ox, oy)))

        main = [i for i, m in enumerate(M) if m[4]][0]
        r = check(
            "一覧と、はじめは主の画面",
            lambda r: r.startswith(f"now={main} size=Some(({M[main][2]}, {M[main][3]}))")
            and " ".join(f"{m[0]},{m[1]},{m[2]}x{m[3]}" + "*" * m[4] for m in M) in r
            and near(r, main, RGB[main]),
        )
        print("  ", r)
        for k, m in enumerate(M):
            ask(f"pick {k}")
            check(
                f"画面 {k+1}",
                lambda r: f"now={k} size=Some(({m[2]}, {m[3]}))" in r and near(r, k, RGB[k]),
            )
            hit("　押した場所が合う", k, 300, 200, m[0] + 300, m[1] + 200)
        L, T = min(m[0] for m in M), min(m[1] for m in M)
        WW, HH = max(m[0] + m[2] for m in M) - L, max(m[1] + m[3] for m in M) - T
        ask("pick 255")
        check(
            "全部",
            lambda r: f"now=255 size=Some(({WW}, {HH}))" in r
            and all(near(r, k, RGB[k]) for k in range(len(M))),
        )
        m = M[-1]
        hit("　押した場所が合う", len(M) - 1, m[0] - L + 50, m[1] - T + 60, m[0] + 50, m[1] + 60)
        # 主でない画面を、主の左（負の場所）へ
        k = next(i for i in range(len(M)) if i != main)
        m = M[k]
        r = put(m[5], x=-m[2], y=40)
        time.sleep(1)
        N = mons()
        print("   左へ", r, N, flush=True)
        paint()
        k2 = [i for i, q in enumerate(N) if q[5] == m[5]][0]
        if N[k2][0] < 0:
            ask("see")
            ask(f"pick {k2}")
            check(
                "左に置いた画面（負の場所）",
                lambda r: f"now={k2} " in r
                and f"at=({N[k2][0]}, {N[k2][1]}," in r
                and near(r, k2, RGB[k2]),
            )
            hit("　押した場所が合う", k2, 120, 130, N[k2][0] + 120, N[k2][1] + 130)
        r = put(m[5], rot=1, w=m[3], h=m[2])
        time.sleep(1)
        N = mons()
        k2 = [i for i, q in enumerate(N) if q[5] == m[5]][0]
        print("   縦に", r, N, flush=True)
        paint()
        if N[k2][3] > N[k2][2]:
            ask("see")
            ask(f"pick {k2}")
            check(
                "縦に回した画面",
                lambda r: f"size=Some(({N[k2][2]}, {N[k2][3]}))" in r and near(r, k2, RGB[k2]),
            )
        put(m[5], rot=0, w=m[2], h=m[3], x=m[0], y=m[1])
        time.sleep(1)
        ask("see")
        ask(f"pick {k}")
        check("元の並びに戻しても映る", lambda r: f"now={k} size=Some(({m[2]}, {m[3]}))" in r)
        r = put(m[5], x=0, y=0, w=0, h=0)
        time.sleep(1)
        N = mons()
        print("   外す", r, N, flush=True)
        if len(N) < len(M):
            paint()
            check(
                "見ている画面を外すと、主の画面へ",
                lambda r: f"now={[i for i,q in enumerate(N) if q[4]][0]} " in r
                and "size=None" not in r,
            )
        put(m[5], x=m[0], y=m[1], w=m[2], h=m[3])
        time.sleep(1)
        p.stdin.close()
        ok("終われる", p.wait(8) == 0, p.returncode)


def run():
    global ng
    try:
        main()
    except Exception as e:
        __import__("traceback").print_exc()
        ng += 1
    finally:
        f = os.path.join(os.environ["LOCALAPPDATA"], "tsunagu", "gpu.txt")
        print(
            "── 画面の係の記録\n"
            + (open(f, encoding="utf-8").read() if os.path.exists(f) else "なし")
        )
        print("全部合格" if not ng else f"★だめ {ng} 件", flush=True)
        os._exit(ng > 0)


root = tk.Tk()
root.withdraw()
threading.Thread(target=run, daemon=True).start()
root.mainloop()
