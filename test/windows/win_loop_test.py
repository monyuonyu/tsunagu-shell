#!/usr/bin/env python3
"""Windows 版 tsh の通し試験。この機体の中・別のフォルダだけで、待つ側とつなぐ側の両方を動かす。 python test/windows/win_loop_test.py tsh.exe"""

import hashlib, os, socket, subprocess, sys, tempfile, time
from pathlib import Path

B = str(Path(sys.argv[1]).resolve())
T = Path(tempfile.mkdtemp(prefix="tsh-"))
ng = 0
sys.stdout.reconfigure(encoding="utf8")


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else x, flush=True)
    ng += not c


s = socket.create_server(("127.0.0.1", 0))
A = f"127.0.0.1:{s.getsockname()[1]}"
s.close()
S = {**os.environ, "TSH_DIR": str(T / "s"), "USERPROFILE": str(T)}
C = {**S, "TSH_DIR": str(T / "c")}


def run(*a, inp=b"", env=C, t=60):
    return subprocess.run([B, *map(str, a)], input=inp, capture_output=True, env=env, timeout=t)


srv = subprocess.Popen([B, "--serve", A], env=S)
try:
    time.sleep(1)
    k = run("--key").stdout.decode().strip()
    sk = run("--serve-key", env=S).stdout.decode().strip()
    ok("鍵が出る", k.startswith("tsh1") and sk.startswith("tsh1"), (k, sk))
    r = run("--add", "me", A, sk)
    ok("相手の鍵を覚える", r.returncode == 0, r.stderr.decode())
    r = run("me", "--", "echo no")
    ok("許していない相手は断る", r.returncode != 0 and not r.stdout, r.stdout)
    r = run("--allow", "test", k, env=S)
    ok("鍵を許す", r.returncode == 0, r.stderr.decode())
    r = run("me", "--", "\"日本語 '引用'\"; exit 7")
    ok(
        "日本語と終わりの番号",
        r.stdout.decode("utf8", "replace").strip() == "日本語 '引用'" and r.returncode == 7,
        (r.returncode, r.stdout, r.stderr),
    )
    r = run(
        "me",
        "-t",
        "--",
        "Write-Host ('幅'+[Console]::WindowWidth); Write-Host -ForegroundColor Red '赤い字'; exit 9",
    )
    o = r.stdout.decode("utf8", "replace")
    ok(
        "端末: 幅・日本語・色・終わりの番号",
        r.returncode == 9 and "幅80" in o and "赤い字" in o and "\x1b[" in o,
        (r.returncode, o[-300:], r.stderr),
    )
    p = subprocess.Popen(
        [
            B,
            "me",
            "-t",
            "--",
            'while($true){$l=Read-Host;if($l -eq "owari"){exit 4};Write-Host ("<"+$l+">")}',
        ],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        env=C,
    )
    buf = [b""]
    import threading

    threading.Thread(
        target=lambda: [
            buf.__setitem__(0, buf[0] + d) for d in iter(lambda: p.stdout.read(1), b"")
        ],
        daemon=True,
    ).start()
    time.sleep(4)
    p.stdin.write("あいう\r".encode())
    p.stdin.flush()
    t = time.time()
    while time.time() - t < 15 and "<あいう>".encode() not in buf[0]:
        time.sleep(0.1)
    ok("端末: 打った物が届く", "<あいう>".encode() in buf[0], buf[0][-300:])
    p.stdin.write(b"owari\r")
    p.stdin.flush()
    try:
        c = p.wait(20)
    except subprocess.TimeoutExpired:
        c = "終わらない"
        p.kill()
    ok("端末: 終われば閉じる", c == 4, (c, buf[0][-200:]))
    code = lambda c, **k: run("me", *(["--", c] if c else []), **k).returncode
    L = [
        ("負の番号は失敗", "cmd /c exit -1", 255),
        ("7 は 7", "cmd /c exit 7", 7),
        ("落ちた番号は失敗", "cmd /c exit -1073741819", 255),
        ("最後だけ失敗", "cmd /c exit 0; Get-Item C:\\nai-xyz -ErrorAction SilentlyContinue", 1),
        ("成功", 'cmd /c exit 0; "x"', 0),
        ("誤りの出力をまとめても成功は成功", 'cmd /c "echo e 1>&2" 2>&1', 0),
        ("ふつうの命令の失敗", "Get-Item C:\\nai-xyz", 1),
    ]
    for n, c, want in L:
        g = code(c)
        ok("終わりの番号: " + n, g == want, (g, want))
    r = run("me", inp='"あ"\nif(1){\n "い"\n}\ncmd /c exit 5\n'.encode())
    ok(
        "命令を流し込むと動き、番号も戻る",
        r.stdout.decode("utf8", "replace").split() == ["あ", "い"] and r.returncode == 5,
        (r.returncode, r.stdout, r.stderr),
    )
    ok("流し込み: 何もなければ成功", code("") == 0)
    f = T / "大きな物.bin"
    f.write_bytes(os.urandom(20 << 20))
    h = lambda p: hashlib.sha256(p.read_bytes()).digest()
    r = run("cp", f, "me:back.bin")
    ok(
        "20MB を送る",
        r.returncode == 0 and h(T / "back.bin") == h(f),
        r.stderr.decode("utf8", "replace"),
    )
    n = 0
    for i in range(20):
        g = T / f"g{i}.bin"
        r = run("cp", "me:back.bin", g)
        good = r.returncode == 0 and g.exists() and h(g) == h(f)
        n += good
        if not good:
            print(
                "  ",
                i,
                r.returncode,
                r.stderr.decode("utf8", "replace").strip(),
                [(p.name, p.stat().st_size) for p in T.glob(f"g{i}*")],
                flush=True,
            )
    ok("20MB をもらう（20回とも）", n == 20, n)
    r = run("--remove", "test", env=S)
    r = run("me", "--", "echo no")
    ok("取り消すと断る", r.returncode != 0 and not r.stdout, r.stdout)
finally:
    srv.kill()
print("全部合格" if not ng else f"だめ {ng} 件")
sys.exit(bool(ng))
