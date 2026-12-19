# -*- coding: utf-8 -*-
"""End-to-end check on throw-away Windows Terminal windows with real Claude Code sessions.

    python tests/e2e/e2e.py --dir C:\\work\\cwr-test-a --dir2 C:\\work\\cwr-test-b [single|multi|all]

Needs: claude-wt-restore installed (hooks + profile block), `claude` in PATH, a trusted test folder pair.
Each started Claude answers one short prompt (model haiku) so that it has a transcript to resume.

single : one tab, window moved -> closed with the X button (WM_CLOSE) -> a new plain tab offers the
         restore (profile block, `auto`) -> same folder, same flags, same position; then /exit in the
         restored session -> it is NOT offered again (negative control).
multi  : window with two tabs, different flags, maximized -> closed (confirm "close all tabs")
         -> `claude-wt-restore restore` -> one window, two tabs in the old order, maximized again,
         each tab resumes its own session with its own flags.
Only windows started by this script are touched.
"""
import argparse
import ctypes
import ctypes.wintypes as W
import json
import os
import subprocess
import sys
import time

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
u32 = ctypes.WinDLL("user32", use_last_error=True)
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
ntdll = ctypes.WinDLL("ntdll")
u32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))  # physical pixels, like the tool itself
k32.CreateFileW.restype = W.HANDLE
k32.CreateToolhelp32Snapshot.restype = W.HANDLE
k32.OpenProcess.restype = W.HANDLE
ntdll.NtQueryInformationProcess.argtypes = [W.HANDLE, ctypes.c_int, ctypes.c_void_p, W.ULONG, ctypes.POINTER(W.ULONG)]
u32.GetForegroundWindow.restype = W.HWND

WT_CLASS = "CASCADIA_HOSTING_WINDOW_CLASS"
EXE = os.path.join(os.environ["LOCALAPPDATA"], "claude-wt-restore", "bin", "claude-wt-restore.exe")
WT = os.path.join(os.environ["LOCALAPPDATA"], "Microsoft", "WindowsApps", "wt.exe")
OK = True
OUR_WINDOWS = set()


def check(name, cond, extra=""):
    global OK
    OK &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name + (("  " + str(extra)) if extra and not cond else ""), flush=True)
    return cond


# ------------------------------------------------------------------ win32 helpers
class WINDOWPLACEMENT(ctypes.Structure):
    _fields_ = [("length", W.UINT), ("flags", W.UINT), ("showCmd", W.UINT), ("ptMinPosition", W.POINT),
                ("ptMaxPosition", W.POINT), ("rcNormalPosition", W.RECT)]


class PROCESSENTRY32W(ctypes.Structure):
    _fields_ = [("dwSize", W.DWORD), ("cntUsage", W.DWORD), ("th32ProcessID", W.DWORD),
                ("th32DefaultHeapID", ctypes.c_size_t), ("th32ModuleID", W.DWORD), ("cntThreads", W.DWORD),
                ("th32ParentProcessID", W.DWORD), ("pcPriClassBase", W.LONG), ("dwFlags", W.DWORD),
                ("szExeFile", W.WCHAR * 260)]


def wclass(h):
    b = ctypes.create_unicode_buffer(256)
    u32.GetClassNameW(W.HWND(h), b, 256)
    return b.value


def wt_windows():
    out = []
    PROC = ctypes.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)

    def cb(h, _):
        if u32.IsWindowVisible(h) and wclass(h) == WT_CLASS:
            out.append(int(h))
        return True
    u32.EnumWindows(PROC(cb), 0)
    return out


def get_placement(h):
    wp = WINDOWPLACEMENT()
    wp.length = ctypes.sizeof(wp)
    if not u32.GetWindowPlacement(W.HWND(h), ctypes.byref(wp)):
        return None
    r = wp.rcNormalPosition
    return {"show": wp.showCmd, "rect": [r.left, r.top, r.right, r.bottom]}


def set_placement(h, show, rect):
    wp = WINDOWPLACEMENT()
    wp.length = ctypes.sizeof(wp)
    u32.GetWindowPlacement(W.HWND(h), ctypes.byref(wp))
    wp.rcNormalPosition = W.RECT(*rect)
    wp.showCmd = show
    wp.flags = 0
    return u32.SetWindowPlacement(W.HWND(h), ctypes.byref(wp))


def processes():
    snap = k32.CreateToolhelp32Snapshot(2, 0)
    pe = PROCESSENTRY32W()
    pe.dwSize = ctypes.sizeof(pe)
    out = {}
    ok = k32.Process32FirstW(W.HANDLE(snap), ctypes.byref(pe))
    while ok:
        out[pe.th32ProcessID] = (pe.th32ParentProcessID, pe.szExeFile.lower())
        ok = k32.Process32NextW(W.HANDLE(snap), ctypes.byref(pe))
    k32.CloseHandle(W.HANDLE(snap))
    return out


def cmdline(pid):
    h = k32.OpenProcess(0x1000, False, pid)
    if not h:
        return ""
    try:
        need = W.ULONG(0)
        ntdll.NtQueryInformationProcess(W.HANDLE(h), 60, None, 0, ctypes.byref(need))
        if not need.value:
            return ""
        buf = ctypes.create_string_buffer(need.value)
        if ntdll.NtQueryInformationProcess(W.HANDLE(h), 60, buf, need, ctypes.byref(need)) != 0:
            return ""
        n = ctypes.c_ushort.from_buffer(buf, 0).value
        ptr = ctypes.c_void_p.from_buffer(buf, 8).value
        return ctypes.wstring_at(ptr, n // 2)
    finally:
        k32.CloseHandle(W.HANDLE(h))


def claude_with(sid):
    return [(p, cmdline(p)) for p, (pp, exe) in processes().items() if exe == "claude.exe" and sid in cmdline(p)]


class KEY_EVENT_RECORD(ctypes.Structure):
    _fields_ = [("bKeyDown", W.BOOL), ("wRepeatCount", W.WORD), ("wVirtualKeyCode", W.WORD),
                ("wVirtualScanCode", W.WORD), ("uChar", W.WCHAR), ("dwControlKeyState", W.DWORD)]


class INPUT_RECORD(ctypes.Structure):
    class _U(ctypes.Union):
        _fields_ = [("KeyEvent", KEY_EVENT_RECORD), ("_pad", ctypes.c_byte * 16)]
    _fields_ = [("EventType", W.WORD), ("Event", _U)]


def type_into(pid, text):
    """Type text into the console of process `pid` (like a user at the keyboard)."""
    k32.FreeConsole()
    if not k32.AttachConsole(pid):
        return False
    try:
        h = k32.CreateFileW("CONIN$", 0xC0000000, 3, None, 3, 0, None)
        recs = []
        for ch in text:
            vk = 0x0D if ch == "\r" else 0
            for down in (True, False):
                r = INPUT_RECORD()
                r.EventType = 1
                r.Event.KeyEvent = KEY_EVENT_RECORD(down, 1, vk, 0, ch, 0)
                recs.append(r)
        arr = (INPUT_RECORD * len(recs))(*recs)
        n = W.DWORD()
        ok = k32.WriteConsoleInputW(W.HANDLE(h), arr, len(recs), ctypes.byref(n))
        k32.CloseHandle(W.HANDLE(h))
        return bool(ok)
    finally:
        k32.FreeConsole()


def close_window(h, tabs=1):
    """Close a window like the X button. With 2+ tabs Windows Terminal asks "close all tabs?":
    confirm with Enter, but only if that very window is in the foreground at that moment."""
    u32.PostMessageW(W.HWND(h), 0x0010, 0, 0)
    if tabs < 2:
        return True
    time.sleep(1.5)
    for _ in range(10):
        if not u32.IsWindow(W.HWND(h)):
            return True
        u32.SetForegroundWindow(W.HWND(h))
        time.sleep(0.3)
        if (u32.GetForegroundWindow() or 0) == h:
            u32.keybd_event(0x0D, 0, 0, 0)
            u32.keybd_event(0x0D, 0, 2, 0)
            time.sleep(2)
        else:
            u32.PostMessageW(W.HWND(h), 0x0010, 0, 0)
            time.sleep(1)
    return not u32.IsWindow(W.HWND(h))


def entries():
    out = subprocess.run([EXE, "list", "--json"], capture_output=True).stdout.decode("utf-8")
    return json.loads(out or "[]")


def wait(fn, timeout, step=1.0):
    t0 = time.time()
    while time.time() - t0 < timeout:
        v = fn()
        if v:
            return v
        time.sleep(step)
    return None


def new_window(before, timeout=25):
    return wait(lambda: next((h for h in wt_windows() if h not in before), None), timeout, 0.25)


def ps_tab(d, claude_args, prompt):
    return ["new-tab", "-d", d, "powershell.exe", "-NoLogo", "-NoExit", "-Command",
            "claude --model haiku %s 'Answer with one word: %s'" % (claude_args, prompt)]


# ------------------------------------------------------------------ scenarios
def scenario_single(d):
    print("== single: one tab, X button, auto restore in a new plain tab, /exit not restored")
    rect = [140, 110, 1180, 760]
    before = set(wt_windows())
    subprocess.Popen([WT, "-w", "new"] + ps_tab(d, "--dangerously-skip-permissions", "TEST"))
    h = new_window(before)
    if not check("test window opened", h):
        return
    OUR_WINDOWS.add(h)
    time.sleep(1.5)
    set_placement(h, 1, rect)
    e = wait(lambda: next((x for x in entries() if x.get("hwnd") == h and x.get("transcript_path")
                           and os.path.exists(x["transcript_path"])
                           and (x.get("placement") or {}).get("rect") == rect), None), 150, 2)
    if not check("session registered with transcript and window position", e):
        return
    check("flags recorded", e["args"] == ["--model", "haiku", "--dangerously-skip-permissions"], e["args"])
    check("shell recorded", e["shell"] == "powershell", e["shell"])
    sid = e["session_id"]
    time.sleep(2)
    u32.PostMessageW(W.HWND(h), 0x0010, 0, 0)  # the X button
    check("window closed", wait(lambda: not u32.IsWindow(W.HWND(h)), 15))
    st = wait(lambda: next((x["state"] for x in entries() if x["session_id"] == sid and x["state"] == "orphan"), None), 15)
    check("closed window -> orphan", st == "orphan", st)
    check("claude process gone", not claude_with(sid))

    # a new plain interactive tab: the profile block runs `auto`, which restores after the countdown
    before = set(wt_windows())
    subprocess.Popen([WT, "-w", "new", "new-tab", "-d", d, "powershell.exe", "-NoLogo"])
    plain = new_window(before)
    OUR_WINDOWS.add(plain)
    e2 = wait(lambda: next((x for x in entries() if x["session_id"] == sid and x["state"] == "running"), None), 60, 1)
    if not check("auto restore from a new plain tab", e2):
        return
    h2 = e2["hwnd"]
    OUR_WINDOWS.add(h2)
    check("restored in a separate new window", h2 not in (h, plain), (h, plain, h2))
    procs = claude_with(sid)
    check("claude --resume <sid> running", procs, procs)
    cl = procs[0][1] if procs else ""
    check("same flags on resume", "--model haiku" in cl and "--dangerously-skip-permissions" in cl, cl)
    check("same folder", os.path.normcase(e2["cwd"]) == os.path.normcase(d), e2["cwd"])
    time.sleep(1)
    pl = get_placement(h2)
    check("same window position (physical px)", pl and pl["rect"] == rect and pl["show"] == 1, pl)
    check("old entry claimed (not offered twice)", not any(x["key"] == e["key"] for x in entries()))

    # negative control: /exit in the restored session -> closed, never offered again
    pid = procs[0][0] if procs else 0
    time.sleep(3)
    type_into(pid, "/exit")
    time.sleep(1)
    type_into(pid, "\r")
    st = wait(lambda: next((x["state"] for x in entries() if x["session_id"] == sid and x["key"] == e2["key"]
                            and x["state"] == "closed"), None), 30)
    check("/exit -> closed", st == "closed", st)
    u32.PostMessageW(W.HWND(h2), 0x0010, 0, 0)
    u32.PostMessageW(W.HWND(plain), 0x0010, 0, 0)
    time.sleep(4)
    chk = json.loads(subprocess.run([EXE, "restore", "--check"], capture_output=True).stdout.decode() or "{}")
    check("neg: nothing offered after /exit", sid not in json.dumps([x for x in entries() if x["state"] == "orphan"]), chk)


def scenario_multi(d1, d2):
    print("== multi: two tabs, different flags, maximized, close all tabs, restore")
    rect = [200, 150, 1300, 850]
    before = set(wt_windows())
    subprocess.Popen([WT, "-w", "new"] + ps_tab(d1, "--dangerously-skip-permissions", "A") + [";"]
                     + ps_tab(d2, "--permission-mode plan", "B"))
    h = new_window(before)
    if not check("test window with two tabs opened", h):
        return
    OUR_WINDOWS.add(h)
    time.sleep(1.5)
    set_placement(h, 1, rect)
    time.sleep(0.5)
    set_placement(h, 3, rect)  # maximized, normal rect remembered

    def both():
        es = [x for x in entries() if x.get("hwnd") == h and x.get("transcript_path") and os.path.exists(x["transcript_path"])
              and (x.get("placement") or {}).get("show") == 3]
        return es if len(es) == 2 else None
    es = wait(both, 180, 2)
    if not check("both tabs registered (maximized)", es):
        return
    es.sort(key=lambda x: x["pane_started"])
    a, b = es
    check("tab order by opening", os.path.normcase(a["cwd"]) == os.path.normcase(d1) and os.path.normcase(b["cwd"]) == os.path.normcase(d2))
    check("different flags recorded", "--dangerously-skip-permissions" in a["args"] and b["args"][-2:] == ["--permission-mode", "plan"], (a["args"], b["args"]))
    time.sleep(2)
    check("window with 2 tabs closed (confirm dialog)", close_window(h, tabs=2))
    st = wait(lambda: all(any(x["session_id"] == s and x["state"] == "orphan" for x in entries()) for s in (a["session_id"], b["session_id"])), 20)
    check("both -> orphan", st)

    r = subprocess.run([EXE, "restore"], capture_output=True)
    print("   restore:", r.stdout.decode("utf-8", "replace").strip())

    def both_running():
        es = [x for x in entries() if x["session_id"] in (a["session_id"], b["session_id"]) and x["state"] == "running"]
        return es if len(es) == 2 else None
    nes = wait(both_running, 60)
    if not check("both sessions resumed", nes):
        return
    hs = {x["hwnd"] for x in nes}
    check("one new window for both tabs", len(hs) == 1 and h not in hs, hs)
    h2 = hs.pop()
    OUR_WINDOWS.add(h2)
    nes.sort(key=lambda x: x["pane_started"])
    check("tab order kept", nes[0]["session_id"] == a["session_id"], [x["session_id"][:8] for x in nes])
    ca = claude_with(a["session_id"])
    cb = claude_with(b["session_id"])
    check("tab A flags", ca and "--dangerously-skip-permissions" in ca[0][1] and "plan" not in ca[0][1], ca)
    check("tab B flags", cb and "--permission-mode plan" in cb[0][1] and "skip-permissions" not in cb[0][1], cb)
    time.sleep(1)
    pl = get_placement(h2)
    check("maximized again, normal rect kept", pl and pl["show"] == 3 and pl["rect"] == rect, pl)

    # clean exit of both: /exit, then `exit` in the shells -> the window closes without a dialog
    for pid in (ca[0][0] if ca else 0, cb[0][0] if cb else 0):
        type_into(pid, "/exit")
        time.sleep(1)
        type_into(pid, "\r")
    closed = wait(lambda: all(any(x["session_id"] == s and x["hwnd"] == h2 and x["state"] == "closed" for x in entries())
                              for s in (a["session_id"], b["session_id"])), 30)
    check("both /exit -> closed", closed)
    time.sleep(2)
    for p, (pp, exe) in processes().items():
        if exe == "claude-wt-restore.exe" and " resume " in cmdline(p):
            type_into(p, "exit\r")
    check("window closed by exiting the shells", wait(lambda: not u32.IsWindow(W.HWND(h2)), 20))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--dir", required=True)
    ap.add_argument("--dir2", required=True)
    ap.add_argument("what", nargs="?", default="all")
    a = ap.parse_args()
    for d in (a.dir, a.dir2):
        os.makedirs(d, exist_ok=True)
    try:
        if a.what in ("single", "all"):
            scenario_single(a.dir)
        if a.what in ("multi", "all"):
            scenario_multi(a.dir, a.dir2)
    finally:
        for h in OUR_WINDOWS:  # never touches windows this script did not open
            if h and u32.IsWindow(W.HWND(h)):
                print("closing leftover test window", h)
                u32.PostMessageW(W.HWND(h), 0x0010, 0, 0)
    print("E2E " + ("OK" if OK else "FAILED"))
    return 0 if OK else 1


if __name__ == "__main__":
    sys.exit(main())
