#!/usr/bin/env python3
"""登録を画面と命令で 1 つにしたときの試験。画面だけ許した端末が、命令を打てないこと。全部この機体の中・別のフォルダ。 先に test/demo.sh   python3 test/tsh/one_book_test.py"""

import os, re, shutil, socket, subprocess, sys, tempfile, time
from pathlib import Path

R = Path(__file__).resolve().parents[2]
B = Path(os.environ.get("TSH_BIN") or R / "target/release/tsh").resolve()
D = R / "target/demo/release/tsunagu"
T = Path(tempfile.mkdtemp(prefix="tso-"))
ng = 0


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else str(x)[-400:], flush=True)
    ng += not c


def port():
    s = socket.create_server(("127.0.0.1", 0))
    p = s.getsockname()[1]
    s.close()
    return p


P = port()
A = f"127.0.0.1:{P}"
BOOK = T / "host"
env = lambda d, **k: {
    **{a: b for a, b in os.environ.items() if a not in ("TSH_DATA",)},
    "TSH_DIR": str(T / d),
    "HOME": str(T),
    **k,
}
S = env("s", TSH_DATA=str(BOOK))


def run(e, *a, t=20, inp=b""):
    r = subprocess.run([B, *a], env=e, capture_output=True, timeout=t, input=inp)
    r.o = r.stdout.decode() + r.stderr.decode()
    return r


def desk(*a):
    return subprocess.run(
        [D, "--data", BOOK, *a, "--text"], capture_output=True, text=True, timeout=20
    ).stdout.strip()


go = lambda e, n="機械": run(e, n, "--", "echo あ").stdout.decode().strip() == "あ"
srv = None


def serve():
    global srv
    if srv:
        srv.kill()
        srv.wait()
    srv = subprocess.Popen([B, "--serve", A], env=S, stderr=subprocess.DEVNULL)
    time.sleep(0.4)


try:
    # 前の形: 命令は serve/ の名簿、画面は host/ の名簿。鍵も別
    pc, ph, tab = env("pc"), env("ph"), env("tab")
    key = lambda e: run(e, "--key").o.strip()
    old = env("s", TSH_DATA=str(T / "s/serve"))
    run(old, "--allow", "thinkpad", key(pc))
    run(old, "--allow", "命令だけ", key(tab))
    run(pc, "--add", "機械", A, run(old, "--serve-key").o.strip())
    shutil.rmtree(T / "s/serve-cmd")
    desk("--allow", key(pc), "--as", "ThinkPad")
    desk("--allow", key(ph), "--as", "携帯")
    serve()
    ok("前の形のまま、命令が打てる", go(pc))
    # 1 つにする
    k = desk("--key")
    r = run(S, "--share")
    ok(
        "1 つにする: 両方にいた端末だけ引き継ぐ",
        "1 台" in r.o and "引き継げない" in r.o and "命令だけ" in r.o,
        r.o,
    )
    ok("　2 度目は何もしない", "もう 1 つ" in run(S, "--share").o)
    serve()
    for e in (pc, ph, tab):
        run(e, "--add", "機械", A, k)
    ok("ThinkPad は、画面の登録だけで命令も打てる", go(pc), run(pc, "機械", "--", "echo あ").o)
    r = run(ph, "機械", "--", "echo あ")
    ok(
        "★画面だけの携帯は、命令を打てない",
        r.returncode == 255 and "あ" not in r.stdout.decode(),
        r.o,
    )
    ok("★名簿に無い端末も、打てない", not go(tab))
    ok(
        "★ファイルも読めない",
        run(ph, "cp", "機械:/etc/hostname", str(T / "x")).returncode == 255
        and not (T / "x").exists(),
    )
    q = subprocess.run(
        [B, "機械", "-L", f"{port()}:127.0.0.1:22"],
        env=ph,
        capture_output=True,
        timeout=20,
        stdin=subprocess.DEVNULL,
    )
    ok("★口の受け渡しもできない", q.returncode == 255, q)
    l = run(S, "--list").o
    ok(
        "一覧に、できることが出る",
        "画面・命令" in [x for x in l.split("\n") if "ThinkPad" in x][0]
        and "画面・命令" not in [x for x in l.split("\n") if "携帯" in x][0],
        l,
    )
    ok("　画面の係の一覧にも", "画面・命令" in desk("--list"), desk("--list"))
    ok("許すと打てる", run(S, "--commands", "携帯", "on").returncode == 0 and go(ph))
    p = subprocess.Popen(
        [B, "機械", "--", "echo 始め; sleep 60"],
        env=ph,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    p.stdout.readline()
    run(S, "--commands", "携帯", "off")
    t = time.time()
    try:
        p.wait(8)
        c = True
    except subprocess.TimeoutExpired:
        c = False
        p.kill()
    ok(f"やめると、使っている最中でも切れる（{time.time()-t:.1f} 秒）", c and p.returncode != 0)
    ok("　もう打てない", not go(ph))
    ok("いない名前は断る", run(S, "--commands", "だれ", "on").returncode == 255)
    f = T / "host-cmd/commands.txt"
    was = f.read_text()
    f.write_text("こわれ\n")
    ok("★許しのファイルが壊れたら、だれも打てない", not go(pc))
    f.write_text(was)
    ok("　直れば打てる", go(pc))
    c = desk("--pair", "あたらしい")
    q = run(tab, "--add", "別", A, c, t=20)
    ok(
        "★画面の登録のコードは、命令の口では使えない",
        q.returncode != 0 and "登録待ち" in run(S, "--list").o,
        q.o,
    )

    def pair(e, wrong=False):
        a = subprocess.Popen(
            [B, "--pair", "コードの端末"],
            env=S,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        c = a.stdout.readline().strip()
        b = subprocess.Popen(
            [B, "--add", "コード", A],
            env=e,
            stdin=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        b.stdin.write(c + "\n")
        b.stdin.close()
        n = next(
            m for m in (re.search(r"\d{3} \d{3}", x) for x in iter(b.stderr.readline, "")) if m
        )[0].replace(" ", "")
        a.stdin.write(("000000" if wrong else n) + "\n")
        a.stdin.close()
        return a.wait(25), b.wait(25)

    ok(
        "命令の側のコードでも登録できる（画面・命令）",
        pair(tab) == (0, 0)
        and go(tab, "コード")
        and any("コードの端末" in x and "画面・命令" in x for x in run(S, "--list").o.split("\n")),
        run(S, "--list").o,
    )
    desk("--remove", "コードの端末")
    ok("　消せば打てない", not go(tab, "コード"))
    z = env("z")
    ok("★番号が違えば登録されない", pair(z, True)[1] != 0 and not go(z, "コード"))
    e2 = [env("d1"), env("d2")]
    [desk("--allow", key(x), "--as", "端末") for x in e2]
    l = run(S, "--list").o
    ok("同じ名前には番号が付く", "端末（" in l and "端末 2（" in l, l)
    ok("無い名前の取り消しは、だめと言う", run(S, "--remove", "無い").returncode == 255)
    [desk("--remove", x) for x in ("端末", "端末 2")]
    run(S, "--commands", "携帯", "on")
    desk("--remove", "携帯")
    ok("消すと、命令の許しも消える", len(f.read_text().split()) == 1)
    desk("--allow", key(ph), "--as", "携帯")
    ok("★入れ直しても、画面だけ", not go(ph))
    r = run(S, "--allow", "携帯", key(ph))
    ok("tsh --allow は、画面と命令の両方", go(ph), r.o)
    desk("--renew")
    ok("全部取り消すと、だれも打てない", not go(pc) and not f.read_text().strip())
    # 何も無い機械は、始めから 1 つの形
    f1 = env("new")
    P2 = port()
    sv = subprocess.Popen([B, "--serve", f"127.0.0.1:{P2}"], env=f1, stderr=subprocess.DEVNULL)
    time.sleep(0.4)
    n = env("n")
    run(n, "--add", "新", f"127.0.0.1:{P2}", run(f1, "--serve-key").o.strip())
    run(f1, "--allow", "n", key(n))
    ok(
        "新しい機械は、始めから登録が 1 つ",
        go(n, "新")
        and "画面・命令" in run(f1, "--list").o
        and (T / "new/host-cmd/commands.txt").exists(),
    )
    sv.kill()
    ok(
        "引用符の付いた鍵も分かる（cmd.exe）",
        run(f1, "--allow", "q", "'" + key(ph) + "'").returncode == 0,
    )
    ok(
        "変な番地・名前は断る",
        all(
            run(n, "--screen", a, b, key(ph)).returncode == 255
            for a, b in (("x", "h:abc"), ("x", "fe80::1"), ("cp", "h:7411"), ("x", "h"))
        ),
    )
    ok(
        "行き先を消せる",
        run(n, "--forget", "新").returncode == 0 and run(n, "--forget", "新").returncode == 255,
    )
    k2 = key(env("other"))
    run(n, "--add", "二つ", "10.0.0.9:7412", key(ph))
    q = run(n, "--screen", "二つ", "10.0.0.9:7411", k2)
    ok(
        "同じ名前・同じ機械で鍵が違えば、黙って上書きしない",
        q.returncode == 255 and "別の鍵" in q.o,
        q.o,
    )
    # 行き先の一覧も 1 つに
    e = env("one")
    d = T / "one"
    (d / "screen").mkdir(parents=True)
    h = lambda n, a, c: f"{n}\t{a}\t{c*64}\t{c*64}\n"
    (d / "hosts.txt").write_text(h("win", "10.0.0.2:7412", "1") + h("同じ", "10.0.0.3:7412", "2"))
    (d / "screen/hosts.txt").write_text(
        h("Linux", "10.0.0.4:7411", "3") + h("同じ", "10.0.0.3:7411", "4")
    )
    l = run(e, "--list").o
    ok(
        "画面の相手が、行き先の一覧に移る",
        all(
            x in l
            for x in (
                "win\t10.0.0.2:7412",
                "Linux\t10.0.0.4:7412",
                "同じ\t10.0.0.3:7412",
                "同じ（画面）\t10.0.0.3:7412",
            )
        )
        and not (d / "screen/hosts.txt").exists()
        and (d / "screen/hosts.old").exists(),
        l,
    )
    ok("　2 度目も同じ", run(e, "--list").o == l)
finally:
    if srv:
        srv.kill()
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
