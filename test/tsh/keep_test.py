#!/usr/bin/env python3
"""残る命令と端末（--keep）の通し試験。間に中継を挟んで、線を切る・待つ側を殺して起こし直す。Windows でも動く
python3 test/tsh/keep_test.py [tsh の実行ファイル]"""

import os, re, shutil, signal, socket, subprocess, sys, tempfile, threading, time
from pathlib import Path

WIN = os.name == "nt"
B = Path(
    sys.argv[1] if len(sys.argv) > 1 else Path(__file__).resolve().parents[2] / "target/release/tsh"
).resolve()
T = Path(tempfile.mkdtemp(prefix="tsh-keep-"))
sys.stdout.reconfigure(encoding="utf8")
ng = 0


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else x, flush=True)
    ng += not c


def free():
    with socket.create_server(("127.0.0.1", 0)) as s:
        return s.getsockname()[1]


P, Q = free(), free()  # 待つ側・間の中継
S = {**os.environ, "TSH_DIR": str(T / "s"), "HOME": str(T), "USERPROFILE": str(T)}
C = {**S, "TSH_DIR": str(T / "c")}
live = []
shut = False


def pump(a, b):
    try:
        while d := a.recv(65536):
            b.sendall(d)
    except OSError:
        pass
    for x in (a, b):
        try:
            x.shutdown(2)
        except OSError:
            pass


def middle():
    l = socket.create_server(("127.0.0.1", Q))
    while True:
        a = l.accept()[0]
        try:
            if shut:
                raise OSError
            b = socket.create_connection(("127.0.0.1", P))
        except OSError:
            a.close()
            continue
        live.extend([a, b])
        for x, y in ((a, b), (b, a)):
            threading.Thread(target=pump, args=(x, y), daemon=True).start()


def cut():
    for x in live:
        try:
            x.shutdown(2)
        except OSError:
            pass
    live.clear()


def serve():
    p = subprocess.Popen([B, "--serve", f"127.0.0.1:{P}"], env=S)
    wait(lambda: socket.socket().connect_ex(("127.0.0.1", P)) == 0)
    return p


def wait(f, t=20):
    e = time.time() + t
    while time.time() < e:
        if r := f():
            return r
        time.sleep(0.05)
    return False


def run(*a, env=C, t=60):
    r = subprocess.run([B, *a], stdin=subprocess.DEVNULL, capture_output=True, env=env, timeout=t)
    r.o, r.e = (x.decode("utf8", "replace").replace("\r\n", "\n") for x in (r.stdout, r.stderr))
    return r


def bg(*a):
    f = open(T / f"o{time.time_ns()}", "w+b")
    p = subprocess.Popen(
        [B, *a], stdin=subprocess.DEVNULL, stdout=f, stderr=subprocess.STDOUT, env=C
    )
    p.text = lambda: Path(f.name).read_bytes().decode("utf8", "replace").replace("\r\n", "\n")
    return p


# 1 行ずつ数える命令・終わりの番号 5
count = (
    (lambda n, ms: f'foreach($i in 1..{n}){{ "行 $i"; Start-Sleep -m {ms} }}; exit 5')
    if WIN
    else (lambda n, ms: f"for i in $(seq {n}); do echo 行 $i; sleep {ms / 1000}; done; exit 5")
)
lines = lambda t: [int(x) for x in re.findall(r"^行 (\d+)$", t, re.M)]
threading.Thread(target=middle, daemon=True).start()
srv = serve()
try:
    k, sk = run("--key").o.strip(), run("--serve-key", env=S).o.strip()
    run("--add", "me", f"127.0.0.1:{Q}", sk)
    run("--allow", "test", k, env=S)
    ok("はじめは空", "ありません" in run("me", "--keeps").o)

    r = run("me", "--keep", "すぐ", "--", "echo 済; exit 3")
    ok(
        "ふつうに終わる命令: 出力と番号",
        r.o == "済\n" and r.returncode == 3,
        (r.o, r.e, r.returncode),
    )
    r = run("me", "--keep", "すぐ")
    ok("終わったあとでも、結果を見られる", r.o == "済\n" and r.returncode == 3, (r.o, r.e))
    ok("一覧に番号が出る", "すぐ\t終わった（3）" in run("me", "--keeps").o, run("me", "--keeps").o)

    p = bg("me", "--keep", "数", "--", count(60, 100))
    wait(lambda: "行 5\n" in p.text())
    r = run("me", "--keep", "数", "--", "echo x")
    ok("動いている名前では始めない", r.returncode != 0 and "もう動いて" in r.e, r.e)
    shut = True
    cut()
    ok("線が切れたと知らせる", wait(lambda: "つなぎ直して" in p.text()), p.text())
    time.sleep(1)
    shut = False
    wait(lambda: "行 30\n" in p.text())
    cut()
    c = p.wait(60)
    ok("2 回切れても、抜けも重なりも無い", lines(p.text()) == list(range(1, 61)), p.text())
    ok("終わりの番号も届く", c == 5, c)

    p = bg("me", "--keep", "入れ替え", "--", count(80, 100))
    wait(lambda: "行 5\n" in p.text())
    srv.kill()
    srv.wait()
    time.sleep(1.5)
    srv = serve()
    c = p.wait(60)
    ok(
        "待つ側を殺して起こし直しても、続きから最後まで",
        lines(p.text()) == list(range(1, 81)) and c == 5,
        (c, p.text()),
    )

    p = bg("me", "--keep", "長い", "--", count(6000, 50))
    wait(lambda: "行 5\n" in p.text())
    p.kill()
    p.wait()
    time.sleep(1)
    ok("見る側が居なくなっても動いている", "長い\t動いている" in run("me", "--keeps").o)
    q = bg("me", "--keep", "長い")
    ok(
        "ほかから、はじめから見られる",
        wait(lambda: lines(q.text())[:9] == [*range(1, 10)]),
        q.text(),
    )
    r = run("me", "--stop", "長い")
    ok("止められる", r.returncode == 0, r.e)
    ok(
        "見ていた側にも伝わる",
        wait(lambda: q.poll() is not None) and q.returncode == 130,
        q.returncode,
    )
    ok("止めたら一覧から消える", "長い" not in run("me", "--keeps").o)
    r = run("me", "--stop", "無い")
    ok("無い名前は止められない", r.returncode == 1 and "ありません" in r.e, r.e)
    for n in ("../x", "a/b", "-x", ""):
        r = run("me", "--keep", n, "--", "echo x")
        ok(f"使えない名前 {n!r}", r.returncode != 0 and not r.o, (r.o, r.e))

    big = '1..200000 | % { "$_ あいうえお" }' if WIN else "seq -f '%.0f あいうえお' 200000"
    r = run("me", "--keep", "多い", "--", big, t=120)
    ok(
        "多い出力も全部",
        r.o.count("\n") == 200000 and r.o.endswith("200000 あいうえお\n"),
        len(r.o),
    )

    p = bg("me", "--keep", "番人", "--", count(6000, 50))
    wait(lambda: "行 3\n" in p.text())
    if WIN:
        subprocess.run(["powershell", "-c", "Get-Process tsh-keep* | Stop-Process -Force"])
    else:
        x = subprocess.run(["pgrep", "-f", f"keeper {T}/s/serve/keep/番人"], capture_output=True)
        os.kill(int(x.stdout), signal.SIGKILL)
    ok(
        "番人ごと消えたら、そう言って終わる",
        wait(lambda: p.poll() is not None) and "途中で消え" in p.text(),
        p.text(),
    )
    ok("一覧にも出る", "番人\t途中で消えた" in run("me", "--keeps").o)

    if not WIN:
        import pty

        class Term:
            def __init__(s, *a):
                s.pid, s.fd = pty.fork()
                if s.pid == 0:
                    os.execve(
                        B, [str(B), *a], {**C, "TERM": "xterm", "PS1": "> ", "SHELL": "/bin/sh"}
                    )
                s.b = b""
                threading.Thread(target=s.read, daemon=True).start()

            def read(s):
                try:
                    while d := os.read(s.fd, 65536):
                        s.b += d
                except OSError:
                    pass

            w = lambda s, x: os.write(s.fd, x.encode())
            text = lambda s: s.b.decode("utf8", "replace")
            end = lambda s: os.waitstatus_to_exitcode(os.waitpid(s.pid, 0)[1])

        a = Term("me", "--keep", "机")
        a.w("A=ほげ; echo 用意$((1+1))\n")
        ok("残る端末に入る", wait(lambda: "用意2" in a.text()), a.text())
        a.w("\x1d")
        ok("Ctrl＋] で離れる", a.end() == 0 and wait(lambda: "離れました" in a.text()), a.text())
        ok("一覧では端末", "机\t動いている" in run("me", "--keeps").o)
        b = Term("me", "--keep", "机")
        ok("戻ると、前の画面が見える", wait(lambda: "用意2" in b.text()), b.text())
        b.w("echo [$A]; tty\n")
        ok(
            "前の続き（変数が残っている）",
            wait(lambda: "[ほげ]" in b.text() and "/dev/pts/" in b.text()),
            b.text(),
        )
        c2 = Term("me", "--keep", "机")
        wait(lambda: "用意2" in c2.text())
        b.w("echo 両方$((3+4))\n")
        ok(
            "2 か所から同じ端末",
            wait(lambda: "両方7" in b.text() and "両方7" in c2.text()),
            c2.text(),
        )
        cut()
        wait(lambda: b.text().count("つなぎ直して") == 1)
        time.sleep(1.5)
        b.w("echo 復帰$((5+6))\n")
        ok("切れても、つなぎ直して打てる", wait(lambda: "復帰11" in b.text()), b.text())
        b.w("exit 4\n")
        ok("exit で終わり、番号が戻る", b.end() == 4 and c2.end() == 4)
        d = Term("me", "--keep", "机")
        d.w("echo 新$((8+1))[$A]\n")
        ok("終わった端末の名前では、新しく入る", wait(lambda: "新9[]" in d.text()), d.text())
        run("me", "--stop", "机")
        ok("止めると端末も閉じる", d.end() == 130, d.text())

    p = bg("me", "--keep", "取消", "--", count(6000, 50))
    wait(lambda: "行 3\n" in p.text())
    run("--remove", "test", env=S)
    n = wait(lambda: "つなぎ直して" in p.text(), 10)
    ok("登録を取り消すと、見られなくなる", n, p.text())
    p.kill()
    run("--allow", "test", k, env=S)
    ok("（後始末）", run("me", "--stop", "取消").returncode == 0)
finally:
    for n in re.findall(r"^(.+?)\t動いている", run("me", "--keeps").o, re.M):
        run("me", "--stop", n)
    srv.kill()
    srv.wait()
    shutil.rmtree(T, ignore_errors=True)
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
