# にせの Mutter（専用の D-Bus の上だけ）。Ctrl+C（c の字の番号）が来たら 150ms 後に「新しくコピーした物」に替わる
import os, sys, time, threading
from gi.repository import Gio, GLib

t0 = time.monotonic()


def log(*a):
    print("  [mock %.2f]" % (time.monotonic() - t0), *a, flush=True)


XML = """<node><interface name="org.gnome.Mutter.RemoteDesktop"><method name="CreateSession"><arg type="o" direction="out"/></method></interface>
<interface name="org.gnome.Mutter.ScreenCast"><method name="CreateSession"><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method></interface>
<interface name="org.gnome.Mutter.DisplayConfig"><method name="GetCurrentState"><arg type="u" direction="out"/><arg type="a((ssss)a(siiddada{sv})a{sv})" direction="out"/><arg type="a(iiduba(ssss)a{sv})" direction="out"/><arg type="a{sv}" direction="out"/></method></interface>
<interface name="org.gnome.Mutter.ScreenCast.Session"><method name="RecordMonitor"><arg type="s" direction="in"/><arg type="a{sv}" direction="in"/><arg type="o" direction="out"/></method></interface>
<interface name="org.gnome.Mutter.RemoteDesktop.Session"><property name="SessionId" type="s" access="read"/><method name="Start"/><method name="Stop"/><method name="EnableClipboard"><arg type="a{sv}" direction="in"/></method><method name="SetSelection"><arg type="a{sv}" direction="in"/></method><method name="SelectionRead"><arg type="s" direction="in"/><arg type="h" direction="out"/></method><method name="SelectionWrite"><arg type="u" direction="in"/><arg type="h" direction="out"/></method><method name="SelectionWriteDone"><arg type="u" direction="in"/><arg type="b" direction="in"/></method>
<method name="NotifyKeyboardKeysym"><arg type="u" direction="in"/><arg type="b" direction="in"/></method><method name="NotifyPointerMotionAbsolute"><arg type="s" direction="in"/><arg type="d" direction="in"/><arg type="d" direction="in"/></method></interface></node>"""
N = Gio.DBusNodeInfo.new_for_xml(XML)
B = Gio.bus_get_sync(Gio.BusType.SESSION)
cur = [b"OLD (before connecting)"]
keep = []


def owner(own):
    B.emit_signal(
        None,
        "/rd",
        "org.gnome.Mutter.RemoteDesktop.Session",
        "SelectionOwnerChanged",
        GLib.Variant(
            "(a{sv})",
            (
                {
                    "mime-types": GLib.Variant("(as)", (["text/plain;charset=utf-8"],)),
                    "session-is-owner": GLib.Variant("b", own),
                },
            ),
        ),
    )


def call(c, snd, path, iface, m, p, inv):
    a = p.unpack()
    if m == "CreateSession":
        inv.return_value(GLib.Variant("(o)", ("/rd" if "Remote" in iface else "/sc",)))
    elif m == "GetCurrentState":
        inv.return_value(
            GLib.Variant(
                "(ua((ssss)a(siiddada{sv})a{sv})a(iiduba(ssss)a{sv})a{sv})",
                (1, [], [(0, 0, 1.0, 0, True, [("X-1", "", "", "")], {})], {}),
            )
        )
    elif m == "RecordMonitor":
        inv.return_value(GLib.Variant("(o)", ("/st",)))
    elif m == "EnableClipboard":
        inv.return_value(None)
        owner(False)
    elif m == "SetSelection":
        inv.return_value(None)
        log("SetSelection")
        owner(True)
        GLib.timeout_add(300, paste) if os.environ.get("SLOW") else None
    elif m == "SelectionRead":
        r, w = os.pipe()
        os.write(w, cur[0])
        os.close(w)
        inv.return_value_with_unix_fd_list(
            GLib.Variant("(h)", (0,)), Gio.UnixFDList.new_from_array([r])
        )
    elif m == "SelectionWrite":
        r, w = os.pipe()
        keep.append(r)
        log("SelectionWrite（受け手は読まない）")
        inv.return_value_with_unix_fd_list(
            GLib.Variant("(h)", (0,)), Gio.UnixFDList.new_from_array([w])
        )
    else:
        inv.return_value(None)
        if m == "NotifyKeyboardKeysym" and a == (0x63, True):
            log("Ctrl+C")
            GLib.timeout_add(150, copied)
        elif m != "NotifyKeyboardKeysym":
            log(m, a)


def paste():
    B.emit_signal(
        None,
        "/rd",
        "org.gnome.Mutter.RemoteDesktop.Session",
        "SelectionTransfer",
        GLib.Variant("(su)", ("text/plain;charset=utf-8", 7)),
    )
    return False


def copied():
    cur.append(1)
    cur[0] = b"NEW %d" % (len(cur) - 1)
    log("新しい物に替わった")
    owner(False)
    return False


prop = lambda *a: GLib.Variant("s", "id")
for path, ifs in {
    "/org/gnome/Mutter/RemoteDesktop": ["org.gnome.Mutter.RemoteDesktop"],
    "/org/gnome/Mutter/ScreenCast": ["org.gnome.Mutter.ScreenCast"],
    "/org/gnome/Mutter/DisplayConfig": ["org.gnome.Mutter.DisplayConfig"],
    "/rd": ["org.gnome.Mutter.RemoteDesktop.Session"],
    "/sc": ["org.gnome.Mutter.ScreenCast.Session"],
}.items():
    for i in ifs:
        B.register_object(path, N.lookup_interface(i), call, prop, None)
for n in ["RemoteDesktop", "ScreenCast", "DisplayConfig"]:
    Gio.bus_own_name_on_connection(B, "org.gnome.Mutter." + n, 0, None, None)
GLib.timeout_add(20000, lambda: sys.exit(0))
GLib.MainLoop().run()
