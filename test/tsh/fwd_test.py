#!/usr/bin/env python3
"""ポートの受け渡し（-L・-D）の通し試験。この機体の中・別のフォルダだけ。Linux でも Windows でも動く。 python3 test/tsh/fwd_test.py [tsh]"""

import hashlib, os, socket, struct, subprocess, sys, tempfile, threading, time
from pathlib import Path

B = str(
    Path(
        sys.argv[1]
        if len(sys.argv) > 1
        else Path(__file__).resolve().parents[2] / "target/release/tsh"
    ).resolve()
)
T = Path(tempfile.mkdtemp(prefix="tsh-"))
ng = 0
WIN = os.name == "nt"
sys.stdout.reconfigure(encoding="utf8")


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else x, flush=True)
    ng += not c


def free():
    s = socket.create_server(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


A = f"127.0.0.1:{free()}"
S = {**os.environ, "TSH_DIR": str(T / "s"), "USERPROFILE": str(T)}
C = {**S, "TSH_DIR": str(T / "c")}
BIG = os.urandom(30 << 20)
H = hashlib.sha256(BIG).digest()
run = lambda *a, env=C: subprocess.run([B, *a], capture_output=True, env=env, timeout=30)


# 相手役: 1 バイト目で動きを選ぶ
def serve(c):
    try:
        k = c.recv(1)
        if k == b"E":  # おうむ返し
            while d := c.recv(65536):
                c.sendall(d)
        elif k == b"D":
            c.sendall(BIG)  # 送ってすぐ閉じる
        elif k == b"U":  # 30MB 受け取って、指紋を返す
            h = hashlib.sha256()
            n = 0
            while n < len(BIG) and (d := c.recv(65536)):
                h.update(d)
                n += len(d)
            c.sendall(h.digest())
        elif k == b"F":  # 終わりの合図まで受け取って、指紋を返す
            h = hashlib.sha256()
            while d := c.recv(65536):
                h.update(d)
            c.sendall(h.digest())
    except OSError:
        pass
    finally:
        c.close()


l = socket.create_server(("127.0.0.1", 0), backlog=200)
TP = l.getsockname()[1]


def loop():
    while 1:
        c, _ = l.accept()
        threading.Thread(target=serve, args=(c,), daemon=True).start()


threading.Thread(target=loop, daemon=True).start()


def conn(p, k=b""):
    s = socket.create_connection(("127.0.0.1", p), 15)
    s.settimeout(40)
    s.sendall(k)
    return s


def all_(s, n=None):
    o = bytearray()
    while (n is None or len(o) < n) and (d := s.recv(1 << 16)):
        o += d
    return bytes(o)


def gone(s):
    try:
        return all_(s) == b""
    except ConnectionError:
        return True


def socks(p, host, port):
    s = conn(p, b"\5\1\0")
    a = all_(s, 2)
    h = host.encode()
    s.sendall(b"\5\1\0\3" + bytes([len(h)]) + h + struct.pack(">H", port))
    r = all_(s, 10)
    return s, a, r


srv = subprocess.Popen([B, "--serve", A], env=S)
fw = None
try:
    time.sleep(1)
    run("--add", "me", A, run("--serve-key", env=S).stdout.decode().strip())
    run("--allow", "test", run("--key").stdout.decode().strip(), env=S)
    L, X, D = free(), free(), free()
    dead = free()
    fw = subprocess.Popen(
        [B, "me", "-L", f"{L}:localhost:{TP}", "-L", f"{X}:127.0.0.1:{dead}", "-D", str(D)],
        env=C,
        stderr=open(T / "err", "wb"),
    )
    time.sleep(1.5)
    s = conn(L, b"E")
    s.sendall("あいう".encode())
    ok("おうむ返し", all_(s, 9).decode() == "あいう")
    s.close()
    n = 0
    t = time.time()
    for i in range(10):
        s = conn(L, b"D")
        n += hashlib.sha256(all_(s)).digest() == H
        s.close()
    ok("30MB をもらう（送ってすぐ閉じる相手・10回とも）", n == 10, n)
    print(f"  {300/(time.time()-t):.0f} MB/秒")
    n = 0
    for i in range(5):
        s = conn(L, b"U")
        s.sendall(BIG)
        n += all_(s, 32) == H
        s.close()
    ok("30MB を送る（5回とも）", n == 5, n)
    if not WIN:
        s = conn(L, b"F")
        s.sendall(BIG)
        s.shutdown(socket.SHUT_WR)
        ok("送る向きだけを先に閉じても、返事が届く", all_(s, 32) == H)
        s.close()
    R = []

    def one(i):
        d = os.urandom(200000 + i)
        s = conn(L, b"E")
        threading.Thread(target=s.sendall, args=(d,), daemon=True).start()
        R.append(all_(s, len(d)) == d)
        s.close()

    ts = [threading.Thread(target=one, args=(i,)) for i in range(50)]
    [t.start() for t in ts]
    [t.join(60) for t in ts]
    ok("同時に 50 本、混ざらない", len(R) == 50 and all(R), (len(R), sum(R)))
    slow = [conn(L, b"D") for _ in range(5)]
    time.sleep(1)
    t = time.time()
    s = conn(L, b"E")
    s.sendall(b"hi")
    g = all_(s, 2) == b"hi"
    ok("読まない相手が 5 本いても、ほかは待たされない", g and time.time() - t < 2, time.time() - t)
    s.close()
    ok(
        "読まずに待たせた分も、あとで全部届く",
        all(hashlib.sha256(all_(s)).digest() == H for s in slow),
    )
    [s.close() for s in slow]
    s = conn(X)
    ok("だれも待っていない番号なら、すぐ閉じる", gone(s))
    s.close()
    time.sleep(0.3)
    e = (T / "err").read_text("utf8", "replace")
    ok("つながらない訳を出す", "つなげません" in e, e)
    s, a, r = socks(D, "localhost", TP)
    s.sendall(b"D")
    ok(
        "SOCKS5 で 30MB",
        a == b"\5\0" and r[:2] == b"\5\0" and hashlib.sha256(all_(s)).digest() == H,
        (a, r),
    )
    s.close()
    s, a, r = socks(D, "127.0.0.1", dead)
    ok("SOCKS5: つながらなければ、そう返す", r[:2] == b"\5\5", r)
    s.close()
    s = conn(D, b"GET / HTTP/1.1\r\n\r\n")
    ok("SOCKS5 でない物は閉じる", gone(s))
    s.close()
    for i in range(300):
        s = conn(L, b"E")
        s.close()
    time.sleep(1)
    s = conn(L, b"E")
    s.sendall(b"ok")
    ok("300 回つないで切っても、まだ使える", all_(s, 2) == b"ok")
    s.close()
    RP = free()
    bk = subprocess.Popen(
        [B, "me", "-R", f"{RP}:localhost:{TP}"], env=C, stderr=open(T / "err2", "wb")
    )
    time.sleep(1.2)
    s = conn(RP, b"D")
    ok("-R: 相手側の口から、手元の先へ 30MB", hashlib.sha256(all_(s)).digest() == H)
    s.close()
    s = conn(RP, b"U")
    s.sendall(BIG)
    ok("-R: 逆の向きも 30MB", all_(s, 32) == H)
    s.close()
    R2 = []

    def two(i):
        d = os.urandom(100000 + i)
        s = conn(RP, b"E")
        threading.Thread(target=s.sendall, args=(d,), daemon=True).start()
        R2.append(all_(s, len(d)) == d)
        s.close()

    ts = [threading.Thread(target=two, args=(i,)) for i in range(30)]
    [t.start() for t in ts]
    [t.join(60) for t in ts]
    ok("-R: 同時に 30 本、混ざらない", len(R2) == 30 and all(R2), len(R2))
    q = run("me", "-R", f"{RP}:localhost:1")
    ok(
        "-R: ふさがっている番号は、訳を言って終わる",
        q.returncode == 255 and "待てません" in q.stderr.decode("utf8", "replace"),
        q,
    )
    q = run("me", "-R", "0.0.0.0:5:h:1")
    ok(
        "-R: 外に向けた口は断る",
        q.returncode == 255 and "127.0.0.1" in q.stderr.decode("utf8", "replace"),
        q,
    )
    bk.kill()
    bk.wait()
    time.sleep(1.5)
    try:
        conn(RP).close()
        u = False
    except OSError:
        u = True
    ok("-R: 線が切れたら、相手側の口も閉じる", u)
    r = run("me", "-L", f"{L}:localhost:1")
    ok(
        "ふさがっている番号は断る",
        r.returncode == 255 and "待てません" in r.stderr.decode("utf8", "replace"),
        r.stderr,
    )
    r = run("me", "-L", "abc")
    ok("変な書き方は断る", r.returncode == 255)
    keep = conn(L, b"E")
    keep.sendall(b"x")
    all_(keep, 1)
    r = run("me", "--", "echo hi")
    ok("受け渡し中も、命令は動く", r.stdout.strip() == b"hi", r)
    log = (T / "s" / "serve" / "log.txt").read_text("utf8")
    ok("待つ側に、つないだ先の記録が残る", f"localhost:{TP}" in log)
    run("--remove", "test", env=S)
    t = time.time()
    try:
        c = fw.wait(12)
    except subprocess.TimeoutExpired:
        c = None
    ok(
        "取り消すと、使っている最中でも切れる",
        c == 255 and time.time() - t < 8,
        (c, time.time() - t),
    )
except Exception as e:
    ok(
        f"途中で止まった {e!r}",
        False,
        (fw and fw.poll(), srv.poll(), (T / "err").read_text("utf8", "replace")),
    )
finally:
    srv.kill()
    if fw:
        fw.kill()
print("全部合格" if not ng else f"だめ {ng} 件")
sys.stdout.flush()
os._exit(bool(ng))
