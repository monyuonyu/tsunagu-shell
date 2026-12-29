#!/usr/bin/env python3
"""命令を打つ道具（tsh）の通し試験。全部この機体の中・別のフォルダ。 python3 test/tsh/tsh_test.py"""

import os, pty, re, select, signal, socket, subprocess, sys, tempfile, time, hashlib, threading
from pathlib import Path

B = Path(
    os.environ.get("TSH_BIN") or Path(__file__).resolve().parents[2] / "target/release/tsh"
).resolve()
T = Path(tempfile.mkdtemp(prefix="tsh-"))
ng = 0


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else x, flush=True)
    ng += not c


s = socket.create_server(("127.0.0.1", 0))
P = s.getsockname()[1]
s.close()
A = f"127.0.0.1:{P}"
S = {**os.environ, "TSH_DIR": str(T / "s"), "HOME": str(T)}
C = {**S, "TSH_DIR": str(T / "c")}
srv = subprocess.Popen([B, "--serve", A], env=S)
time.sleep(0.3)


def run(*a, inp=b"", env=C, t=20):
    return subprocess.run([B, *a], input=inp, capture_output=True, env=env, timeout=t)


def pair(name, wrong=False, env=C):
    p = subprocess.Popen(
        [B, "--pair", name],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        env=S,
        text=True,
    )
    code = p.stdout.readline().strip()
    q = subprocess.Popen(
        [B, "--add", "me", A], stdin=subprocess.PIPE, stderr=subprocess.PIPE, env=env, text=True
    )
    q.stdin.write(code + "\n")
    q.stdin.close()
    l = q.stderr.readline()
    n = re.search(r"(\d{3}) (\d{3})", l)
    n = n[1] + n[2]
    p.stdin.write(("000000" if wrong and n != "000000" else "111111" if wrong else n) + "\n")
    p.stdin.close()
    r = p.wait(20)
    return r, q.wait(20), code


class Term:
    def __init__(s, *a):
        s.pid, s.fd = pty.fork()
        if s.pid == 0:
            os.execve(B, [str(B), *a], {**C, "TERM": "xterm"})
        s.b = ""

    def size(s, c, r):
        import fcntl, struct, termios

        fcntl.ioctl(s.fd, termios.TIOCSWINSZ, struct.pack("HHHH", r, c, 0, 0))

    def w(s, x):
        os.write(s.fd, x.encode())

    def until(s, x, t=6):
        e = time.time() + t
        while time.time() < e:
            if re.search(x, s.b):
                return True
            if select.select([s.fd], [], [], 0.1)[0]:
                try:
                    s.b += os.read(s.fd, 65536).decode("utf8", "replace")
                except OSError:
                    return bool(re.search(x, s.b))
        return False


try:
    r = pair("ちがう", True)
    ok(
        "番号が違えば登録されない",
        r[0] != 0 and r[1] != 0 and run("me", "--", "true").returncode == 255,
    )
    r = pair("ためし")
    ok("番号を打つと登録できる", r[:2] == (0, 0))
    ok("コードは 2 度使えない", run("--add", "x", A, inp=r[2].encode() + b"\n").returncode == 255)
    r = run("me", "--", "echo あ; echo え >&2; exit 7")
    ok(
        "出力・誤りの出力・終わりの番号",
        (r.stdout, r.stderr, r.returncode) == ("あ\n".encode(), "え\n".encode(), 7),
    )
    ok("標準入力を渡せる", run("me", "--", "sort", inp=b"b\na\n").stdout == b"a\nb\n")
    ok("信号で終わった番号", run("me", "--", "kill -9 $$").returncode == 137)
    big = os.urandom(30_000_000)
    t = time.time()
    r = run("me", "--", "cat", inp=big)
    t = time.time() - t
    ok("30MB が行って帰って 1 バイトも違わない", r.stdout == big)
    print("  %.0f MB/秒（往復）" % (60 / t))
    f = T / "に ほ'ん.bin"
    f.write_bytes(big[:5_000_000])
    f.chmod(0o750)
    (T / "out").mkdir()
    a = run("cp", str(f), f"me:{T}/out")
    b = run("cp", f"me:{T}/out/{f.name}", str(T / "back"))
    ok(
        "ファイルを写す（往復・名前に空白と引用符）",
        a.returncode == b.returncode == 0
        and (T / "back").read_bytes() == big[:5_000_000]
        and (T / "out" / f.name).stat().st_mode & 0o777 == 0o750,
    )
    r = run("cp", "me:/nai", str(T / "nai"))
    ok(
        "無いファイルなら、空の物を残さない",
        r.returncode != 0 and not (T / "nai").exists() and len(list(T.glob("nai*"))) == 0,
    )
    r = run("cp", f"me:{T}/out/{f.name}", str(T / "x.bin"))
    ok(
        "もらったファイルも、実行の印が同じ",
        r.returncode == 0 and (T / "x.bin").stat().st_mode & 0o777 == 0o750,
    )
    r = run("cp", f"me:{T}/out/{f.name}", str(T / "nai") + "/")
    ok(
        "先のフォルダーが無いと断り、途中の物を残さない",
        r.returncode == 255
        and "フォルダーがありません" in r.stderr.decode()
        and not list(T.glob(".tsh-*")),
        r.stderr.decode(),
    )
    g = T / "log.txt"
    g.write_bytes(big)
    stop = [0]
    w = threading.Thread(
        target=lambda: [open(g, "ab").write(b"x" * 5000) for _ in iter(lambda: stop[0], 1)]
    )
    w.start()
    r = run("cp", str(g), "me:log2.txt")
    stop[0] = 1
    w.join()
    d = (T / "log2.txt").read_bytes() if (T / "log2.txt").exists() else b""
    ok(
        "書き足されている最中のファイルも写せる",
        r.returncode == 0 and len(d) >= len(big) and d[: len(big)] == big,
    )
    ok("番号の無い番地は断る", run("--add", "y", "192.168.1.2", inp=b"tsh1 x").returncode == 255)
    r = run("me", inp=b"echo nagashi; exit 5\n")
    ok("命令なしで流し込むと動き、番号も戻る", b"nagashi" in r.stdout and r.returncode == 5)
    x = Term("me", "-t", "--", "bash --norc -i")
    ok("端末になる", x.until(r"\$ $"))
    x.w("tty; stty size; echo $TERM\n")
    ok("pty と種類", x.until(r"/dev/pts/\d+[\s\S]*xterm-256color"))
    x.size(133, 41)
    time.sleep(0.6)
    x.w("stty size\n")
    ok("大きさの変更が届く", x.until("41 133"))
    # 動き出したのを見てから止める（混んでいる機械でも同じ結果になるように）
    x.w("sh -c 'echo 動いた$((1+1)); exec sleep 50'\n")
    ok("長い命令が動き出す", x.until("動いた2"))
    x.w("\x03")
    x.w("echo 中断$?\n")
    ok("Ctrl+C", x.until("中断130"))
    x.w("echo 日本語の漢字\n")
    ok("日本語", x.until(r"日本語の漢字\r\n"))
    x.w("exit 3\n")
    ok("終わりの番号が戻る", os.waitstatus_to_exitcode(os.waitpid(x.pid, 0)[1]) == 3)
    y = Term("me", "-t", "--", "bash --norc -i")
    y.until(r"\$ $")
    y.w("echo $$ > " + str(T / "pid") + "; sleep 98765\n")
    time.sleep(0.6)
    os.kill(y.pid, 9)
    os.waitpid(y.pid, 0)
    time.sleep(2.8)
    p = int((T / "pid").read_text())
    ok(
        "線が切れたら、動いていた物も残らない",
        not os.path.exists(f"/proc/{p}")
        and subprocess.run(["pgrep", "-f", "sleep 9876[5]"]).returncode == 1,
    )
    q = subprocess.Popen(
        [B, "me", "--", "sleep 60"], env=C, stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL
    )
    time.sleep(0.6)
    run("--remove", "ためし", env=S)
    t = time.time()
    ok("取り消すと、使っている最中でも切れる", q.wait(10) == 255 and time.time() - t < 6)
    ok("取り消したら入れない", run("me", "--", "true").returncode == 255)
    pair("ふたたび")
    held = [socket.create_connection(("127.0.0.1", P)) for _ in range(60)]
    ok("名乗らない相手がいても入れる", run("me", "--", "echo ok").stdout == b"ok\n")
    z = socket.create_connection(("127.0.0.1", P))
    z.sendall(os.urandom(1656))
    z.settimeout(6)
    ok("でたらめな相手に何も返さない", z.recv(9) == b"")
    m = [(T / d).stat().st_mode & 0o777 for d in ("s", "c")] + [
        (T / "c/hosts.txt").stat().st_mode & 0o777,
        (T / "s/serve/peers.txt").stat().st_mode & 0o777,
    ]
    ok("鍵と一覧は本人だけが読める", m == [0o700, 0o700, 0o600, 0o600])
    ok("動かした命令の記録が残る", "命令 sort" in (T / "s/serve/log.txt").read_text())
    K = {**S, "TSH_DIR": str(T / "k")}
    a = run("--serve-key", env=S).stdout.decode().strip()
    b = run("--add", "me", A, a, env=K)
    ok("鍵: 許す前は入れない", run("me", "--", "true", env=K).returncode == 255)
    k = run("--key", env=K).stdout.decode().strip()
    ok("鍵: 次にやることの 1 行が出る", k in b.stderr.decode())
    c = run("--allow", "かぎ", k, env=S)
    ok(
        "鍵: 渡すと入れる（番号の確認なし）",
        c.returncode == 0 and run("me", "--", "echo ok", env=K).stdout == b"ok\n",
    )
    sec = (T / "k/id.bin").read_bytes()
    ok("鍵: 1 行に秘密は入っていない", len(k.split()[1]) == 86 and k != a and sec.hex() not in k)
    X = {**S, "TSH_DIR": str(T / "x")}
    run("--add", "me", A, a, env=X)
    ok(
        "鍵: 他人は、同じ相手の鍵を知っていても入れない",
        run("me", "--", "true", env=X).returncode == 255,
    )
    w = run("--key", env=X).stdout.decode().strip()
    run("--add", "nise", A, w, env=K)
    ok("鍵: 相手の鍵が違えばつながない", run("nise", "--", "true", env=K).returncode == 255)
    ok(
        "鍵: 途中で切れた 1 行を断る",
        run("--allow", "x", k[:60], env=S).returncode == 255
        and run("--allow", "x", "ssh-ed25519 AAAA", env=S).returncode == 255,
    )
    run("--allow", "かぎ2", k, env=S)
    l = run("--list", env=S).stdout.decode()
    ok(
        "鍵: 同じ鍵は 1 行だけ・取り消せる",
        "かぎ2" in l
        and "かぎ（" not in l
        and run("--remove", "かぎ2", env=S).returncode == 0
        and run("me", "--", "true", env=K).returncode == 255,
    )
finally:
    srv.kill()
print("全部合格" if not ng else f"{ng} 件だめ")
sys.exit(bool(ng))
