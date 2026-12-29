#!/usr/bin/env python3
"""Linux のコピーと貼り付けの順番を、にせの机（lin_mock.py）と専用の D-Bus だけで試す。本物の机とクリップボードには触らない
先に: cargo build --release -p tsunagu-host --example copy     python3 test/linux/lin_copy_test.py
"""

import os, re, subprocess, sys
from pathlib import Path

T = Path(__file__).resolve().parent
B = T.parents[1] / "target/release/examples/copy"
ng = 0


def ok(n, c, x=""):
    global ng
    print("合格" if c else "だめ", n, "" if c else str(x)[-600:], flush=True)
    ng += not c


def go(m, **k):
    return subprocess.run(
        [
            "dbus-run-session",
            "--",
            "bash",
            "-c",
            f"/usr/bin/python3 -u {T}/lin_mock.py & sleep .7; {B} {m}; kill %1",
        ],
        capture_output=True,
        text=True,
        timeout=40,
        env={**os.environ, **k},
    ).stdout


o = go("copy")
g = dict(re.findall(r"^(\S+?)=(.*)$", o, re.M))
ok("つないだ直後のコピーで、新しい物が来る", g.get("1回目") == "NEW 1", o)
ok("　2 回目も", g.get("2回目") == "NEW 2", o)
ok("　端末から入れた直後のコピーも", g.get("入れた後") == "NEW 3", o)
ok("　いまの物", g.get("いまの物") == "NEW 3", o)
o = go("slow", SLOW="1")
t = re.search(r"\[mock ([\d.]+)\] SelectionWrite", o)
m = re.search(r"\[mock ([\d.]+)\] NotifyPointerMotionAbsolute", o)
ok("貼り付ける相手が読まなくても、矢印がすぐ動く", t and m and float(m[1]) - float(t[1]) < 1, o)
print("全部合格" if not ng else f"★だめ {ng} 件")
sys.exit(ng > 0)
