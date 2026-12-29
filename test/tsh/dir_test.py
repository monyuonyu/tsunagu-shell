#!/usr/bin/env python3
"""フォルダーの受け渡し（tsh cp -r）の通し試験。この機体の中・別のフォルダだけ。Linux でも Windows でも動く。 python3 test/tsh/dir_test.py [tsh] [旧版の tsh]"""

import hashlib, os, shutil, socket, subprocess, sys, tempfile, threading, time
from pathlib import Path

if not sys.flags.utf8_mode:
    sys.exit(
        subprocess.run([sys.executable, "-X", "utf8", *sys.argv]).returncode
    )  # 英語の Windows でも日本語を書けるように
B = str(
    Path(
        sys.argv[1]
        if len(sys.argv) > 1
        else Path(__file__).resolve().parents[2] / "target/release/tsh"
    ).resolve()
)
OLD = sys.argv[2] if len(sys.argv) > 2 else None
T = Path(tempfile.mkdtemp(prefix="tsh-")).resolve()
ng = 0
WIN = os.name == "nt"
ROOT = not WIN and os.geteuid() == 0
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


H = T / "家"
H.mkdir()
S = {**os.environ, "TSH_DIR": str(T / "s"), "USERPROFILE": str(H), "HOME": str(H)}
C = {**S, "TSH_DIR": str(T / "c")}
ps = []


def run(*a, b=B, cwd=None, t=90):
    r = subprocess.run([b, *map(str, a)], capture_output=True, env=C, timeout=t, cwd=cwd)
    r.e = r.stderr.decode("utf8", "replace")
    return r


def serve(name, b=B):
    a = f"127.0.0.1:{free()}"
    ps.append(subprocess.Popen([b, "--serve", a], env=S))
    for _ in range(100):
        try:
            socket.create_connection(a.rsplit(":", 1), 1).close()
            break
        except OSError:
            time.sleep(0.05)
    k = subprocess.run([b, "--serve-key"], env=S, capture_output=True).stdout.decode().strip()
    run("--add", name, a, k)


def see(d):  # 中身・権限・日付の一覧
    o = {}
    for r, ds, fs in os.walk(d):
        for n in ds:
            p = Path(r, n)
            o[p.relative_to(d).as_posix()] = ("d", 0 if WIN else p.stat().st_mode & 0o777)
        for n in fs:
            p = Path(r, n)
            s = p.stat()
            o[p.relative_to(d).as_posix()] = (
                hashlib.sha256(p.read_bytes()).hexdigest(),
                0 if WIN else s.st_mode & 0o777,
                int(s.st_mtime),
            )
    return o


def left(*d):
    return [p for x in d for p in Path(x).rglob(".tsh-*")]


try:
    k = run("--key").stdout.decode().strip()
    subprocess.run([B, "--allow", "ためし", k], env=S, capture_output=True)
    serve("me")
    a = T / "写真 'と 絵"
    (a / "2026年/12月").mkdir(parents=True)
    (a / "空").mkdir()
    (a / "空の物").write_bytes(b"")
    (a / "大.bin").write_bytes(os.urandom(30_000_001))
    (a / "2026年/12月/犬.jpg").write_bytes(b"x" * 65536)
    (a / ".隠し").write_text("か")
    (a / "2026年/字がとても長い名前".ljust(75, "長")).write_text("な")
    for i in range(1500):
        (a / f"2026年/12月/{i}.txt").write_text(str(i))
    os.utime(a / "2026年/12月/犬.jpg", (1e9, 1e9))
    os.utime(a / ".隠し", (-86400 * 365,) * 2) if not WIN else None
    if not WIN:
        (a / "大.bin").chmod(0o750)
        (a / "空").chmod(0o700)
        (a / "2026年/12月").chmod(0o555)
    w = see(a)
    out = T / "先"
    out.mkdir()
    t = time.time()
    r = run("cp", "-r", a, f"me:{out}")
    ok(
        "送る（日本語・空のフォルダー・長い名前・権限・日付）",
        r.returncode == 0 and see(out / a.name) == w,
        (r.returncode, r.e[-400:]),
    )
    ok("数を知らせる", "ファイル 1505" in r.e and "フォルダー 4" in r.e, r.e)
    r = run("cp", "-r", f"me:{out}/{a.name}", T / "もどり")
    ok(
        "もらう（先が無ければ、その名前で）",
        r.returncode == 0 and see(T / "もどり") == w,
        (r.returncode, r.e[-400:]),
    )
    (T / "受け").mkdir()
    r = run("cp", "-r", f"me:{out}/{a.name}/", "受け", cwd=T)
    ok(
        "もらう（先があれば中へ・後ろの /・今の場所から）",
        r.returncode == 0 and see(T / "受け" / a.name) == w,
        r.e[-400:],
    )
    ok("書きかけが残らない", left(out, T / "もどり", T / "受け") == [])
    s = T / "小"
    (s / "b").mkdir(parents=True)
    (s / "a.txt").write_text("新")
    (s / "b/c.txt").write_text("新")
    r = run("cp", "-r", s, "me:")
    ok("場所を書かなければ、家のフォルダーへ", r.returncode == 0 and see(H / "小") == see(s), r.e)
    r = run("cp", "-r", ".", "me:ピリオド", cwd=s)
    ok("「.」を送る", r.returncode == 0 and see(H / "ピリオド") == see(s), r.e)
    (H / "小/a.txt").write_text("古い")
    (H / "小/ほか.txt").write_text("のこす")
    r = run("cp", "-r", str(s) + "/", "me:")
    ok(
        "もう一度: 入れ替え、ほかは消さない",
        r.returncode == 0
        and (H / "小/a.txt").read_text() == "新"
        and (H / "小/ほか.txt").read_text() == "のこす",
        r.e,
    )
    r = run("cp", "-r", s / "a.txt", "me:一つ.txt")
    r2 = run("cp", "-r", "me:一つ.txt", T)
    ok(
        "-r でも、ファイル 1 つを写せる",
        (r.returncode, r2.returncode) == (0, 0)
        and (H / "一つ.txt").read_text() == (T / "一つ.txt").read_text() == "新",
        r.e + r2.e,
    )
    m = T / "まざり"
    (m / "b").mkdir(parents=True)
    (m / "b/c.txt").write_text("1")
    (m / "a.txt").write_text("2")
    (H / "まざり").mkdir()
    (H / "まざり/b").write_text("ファイル")
    r = run("cp", "-r", m, "me:")
    ok(
        "写せない物は知らせて 1、残りは写す",
        r.returncode == 1
        and "写せなかった物があります" in r.e
        and (H / "まざり/a.txt").read_text() == "2"
        and (H / "まざり/b").read_text() == "ファイル",
        (r.returncode, r.e),
    )
    r = run("cp", s, "me:x")
    r2 = run("cp", "me:小", T / "x")
    ok(
        "-r が無ければ、書き方を教える",
        r.returncode != 0
        and r2.returncode != 0
        and "cp -r" in r.e
        and "cp -r" in r2.e
        and not (T / "x").exists(),
        (r.e, r2.e),
    )
    r = run("cp", "-r", T / "無い", "me:x")
    r2 = run("cp", "-r", "me:無い", T / "x")
    r3 = run("cp", "-r", s, "me:無い/その下")
    ok(
        "無い物は、はっきり失敗",
        0 not in (r.returncode, r2.returncode, r3.returncode)
        and not (T / "x").exists()
        and not (H / "x").exists()
        and r3.e.strip(),
        (r.e, r2.e, r3.e),
    )
    r = [run("cp", "-r", f"me:{x}", T / "受け").returncode for x in ("", ".", "..", "小/..", "~")]
    ok("名前の無い所は、もらう前に断る", 0 not in r, r)
    r = run("cp", "-r", m, f"me:{m}")
    ok(
        "自分の中へ写しても、終わる",
        (m / "まざり/b/c.txt").exists() and not (m / "まざり/まざり/まざり").exists(),
        (r.returncode, r.e[-300:]),
    )
    e = lambda p: ("\\\\?\\" if WIN else "") + str(p)
    d = T / "深い"
    q = d.joinpath(*[c * 60 for c in "abcdef"])
    os.makedirs(e(q))
    open(e(q / "底.txt"), "w").write("x")
    r = run("cp", "-r", d, "me:")
    r2 = run("cp", "-r", "me:深い", "深い2", cwd=T)
    x = Path(*[c * 60 for c in "abcdef"]) / "底.txt"
    ok(
        "260 字より長い場所も写せる",
        r.returncode == r2.returncode == 0
        and os.path.isfile(e(H / "深い" / x))
        and os.path.isfile(e(T / "深い2" / x)),
        (r.e[-300:], r2.e[-300:]),
    )
    if WIN:
        subprocess.run(["cmd", "/c", "mklink", "/J", str(d / "輪"), str(d)], capture_output=True)
        r = run("cp", "-r", d, "me:深い3")
        ok(
            "Windows のリンク（ジャンクション）もたどらない",
            r.returncode == 1 and "輪" in r.e and not (H / "深い3/輪").exists(),
            r.e[-300:],
        )
    if not WIN:
        l = T / "リンク"
        l.mkdir()
        (l / "本物").write_text("1")
        (l / "輪").symlink_to(l)
        (l / "外").symlink_to("/etc/hostname")
        os.mkfifo(l / "管")
        r = run("cp", "-r", l, "me:")
        ok(
            "リンクと特別なファイルは写さず知らせる",
            r.returncode == 1
            and sorted(see(H / "リンク")) == ["本物"]
            and all(x in r.e for x in ("輪", "外", "管")),
            r.e,
        )
        r = run("cp", "-r", f"me:{l}", T / "受け")
        ok(
            "もらうときも同じ",
            r.returncode == 1 and sorted(see(T / "受け/リンク")) == ["本物"] and "輪" in r.e,
            r.e,
        )
        (H / "名").mkdir()
        (H / "名/小").symlink_to(T / "受け")
        (T / "受け/a.txt").unlink(missing_ok=True)
        r = run("cp", "-r", f"{H}/名", "me:名2")
        ok(
            "入れ物そのもの以外のリンクはたどらない",
            r.returncode == 1 and not (H / "名2/小").exists(),
            r.e,
        )
        b = os.fsencode(T) + b"/bytes"
        os.mkdir(b)
        open(b + b"/\xff\xfe", "w").close()
        open(b + b"/ok", "w").close()
        r = run("cp", "-r", T / "bytes", "me:")
        ok(
            "送れない文字の名前は知らせて、残りは写す",
            r.returncode == 1 and (H / "bytes/ok").exists(),
            r.e,
        )
        if not ROOT:
            q = T / "読めない"
            q.mkdir()
            (q / "a").write_text("1")
            (q / "b").write_text("2")
            (q / "b").chmod(0)
            (q / "z").mkdir()
            (q / "z").chmod(0)
            r = run("cp", "-r", q, "me:")
            r2 = run("cp", "-r", f"me:{q}", T / "受け")
            ok(
                "読めない物は知らせて、残りは写す",
                r.returncode == r2.returncode == 1
                and (H / "読めない/a").exists()
                and not (H / "読めない/b").exists()
                and "b" in r2.e
                and (T / "受け/読めない/a").exists(),
                (r.e, r2.e),
            )
            (q / "z").chmod(0o700)
            (H / "読めない/z").chmod(0o700)
            (T / "受け/読めない/z").chmod(0o700)
        n = T / "多い"
        n.mkdir()
        [(n / f"l{i}").symlink_to("x") for i in range(200)]
        r = run("cp", "-r", n, "me:")
        ok(
            "知らせは 50 件まで、残りは数",
            r.returncode == 1 and r.e.count("リンクなので") == 50 and "ほか 150 件" in r.e,
            r.e[-200:],
        )
    # 途中で切る・取り消す
    g = T / "大きい"
    g.mkdir()
    for i in range(12):
        (g / f"{i:02}").write_bytes(os.urandom(1 << 20) * 64)

    def mid(*a, stop):
        p = subprocess.Popen([B, "cp", "-r", *map(str, a)], env=C, stderr=subprocess.PIPE)
        time.sleep(0.6)
        live = p.poll() is None
        stop(p)
        e = p.communicate(timeout=60)[1]
        return live, p.returncode, e.decode("utf8", "replace")

    r = mid(g, "me:", stop=lambda p: p.kill())
    time.sleep(1.5)
    done = [p for p in (H / "大きい").iterdir()]
    ok(
        "途中で切れても、半端な物が残らない",
        r[0]
        and left(H) == []
        and all(p.stat().st_size == 64 << 20 for p in done)
        and len(done) < 12,
        (r, left(H), len(done)),
    )
    # 速い機械だと、取り消しが効く（3 秒ごとに見る）前に写し終わる。1 秒 40 MB に絞った中継を通す
    px = socket.create_server(("127.0.0.1", 0))
    hf = Path(C["TSH_DIR"]) / "hosts.txt"
    l = [x for x in hf.read_text("utf8").splitlines() if x.startswith("me\t")][0].split("\t")
    hf.write_text(
        hf.read_text("utf8")
        + "\t".join(["osoi", f"127.0.0.1:{px.getsockname()[1]}", *l[2:]])
        + "\n",
        "utf8",
    )

    def pump(a, b, slow):
        try:
            while d := a.recv(1 << 18):
                b.sendall(d)
                if slow:
                    time.sleep(len(d) / 40e6)
        except OSError:
            pass
        for x in (a, b):
            try:
                x.shutdown(2)
            except OSError:
                pass

    def relay():
        c, _ = px.accept()
        h, q = l[1].rsplit(":", 1)
        u = socket.create_connection((h, int(q)))
        threading.Thread(target=pump, args=(c, u, False), daemon=True).start()
        pump(u, c, True)

    threading.Thread(target=relay, daemon=True).start()
    r = mid(
        f"osoi:{g}",
        T / "受け",
        stop=lambda p: subprocess.run([B, "--remove", "ためし"], env=S, capture_output=True),
    )
    ok("取り消すと、写している最中でも切れる", r[0] and r[1] != 0, r)
    live = r[0] and r[1] != 0
    ok("　受け側に半端な物が残らない", left(T / "受け") == [])
    print("　（最中に切れたか:", live, "）")
    subprocess.run([B, "--allow", "ためし", k], env=S, capture_output=True)
    if OLD:
        serve("old", OLD)
        r = run("cp", "-r", s, "old:旧")
        r2 = run("cp", "-r", "old:小", T / "旧2")
        ok(
            "相手が旧版なら、そう言う",
            "古い" in r.e
            and "古い" in r2.e
            and r.returncode != 0 != r2.returncode
            and not (T / "旧2").exists()
            and not (H / "旧").exists(),
            (r.e, r2.e),
        )
        r = run("cp", s / "a.txt", "old:旧.txt")
        r2 = run("cp", "me:旧.txt", T / "旧.txt", b=OLD)
        ok(
            "1 つずつの受け渡しは、旧版とも通じる",
            r.returncode == r2.returncode == 0 and (T / "旧.txt").read_text() == "新",
            (r.e, r2.e),
        )
    log = (T / "s/serve/log.txt").read_text(encoding="utf8")
    ok(
        "待つ側の記録に残る",
        "書く（フォルダー） ためし" in log and "読む（フォルダー） ためし" in log,
    )
finally:
    for p in ps:
        p.kill()
        p.wait()
    if not WIN:
        subprocess.run(["chmod", "-R", "u+rwX", str(T)])
    shutil.rmtree(T, ignore_errors=True)
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
