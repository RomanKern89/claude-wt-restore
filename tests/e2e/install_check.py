# -*- coding: utf-8 -*-
"""Install / reinstall / uninstall check in a throw-away sandbox. It must not touch your real setup:
state goes to a temp folder (CLAUDE_WT_RESTORE_HOME), the HKCU Run value gets a test name
(CLAUDE_WT_RESTORE_RUN_NAME), and the real settings.json files, PowerShell profiles, ~/.bashrc and the
real Run value are compared byte by byte before and after (guard checks at the end).

    python tests/e2e/install_check.py path\\to\\claude-wt-restore.exe

Every check prints PASS/FAIL; negative controls must fail where marked.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import winreg

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
EXE = os.path.abspath(sys.argv[1])
OK = True


def check(name, cond):
    global OK
    OK &= bool(cond)
    print(("PASS " if cond else "FAIL ") + name)


def run(*args, env=None):
    p = subprocess.run([EXE, *args], capture_output=True, env=env)
    return p.returncode, p.stdout.decode("utf-8", "replace") + p.stderr.decode("utf-8", "replace")


RUN_NAME = "claude-wt-restore-installcheck"


def run_key(name=RUN_NAME):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\Microsoft\Windows\CurrentVersion\Run") as k:
            return winreg.QueryValueEx(k, name)[0]
    except OSError:
        return None


def real_files():
    """Real files an installer could touch: their bytes (None = missing)."""
    home = os.path.expanduser("~")
    paths = [os.path.join(home, ".bashrc")]
    for d in os.listdir(home):
        if d.lower().startswith(".claude"):
            paths.append(os.path.join(home, d, "settings.json"))
    if os.environ.get("CLAUDE_CONFIG_DIR"):
        paths.append(os.path.join(os.environ["CLAUDE_CONFIG_DIR"], "settings.json"))
    docs = os.path.join(home, "Documents")
    paths += [os.path.join(docs, "WindowsPowerShell", "profile.ps1"), os.path.join(docs, "PowerShell", "profile.ps1")]
    out = {}
    for p in paths:
        try:
            out[p] = open(p, "rb").read()
        except OSError:
            out[p] = None
    out["HKCU Run claude-wt-restore"] = run_key("claude-wt-restore")
    return out


# CWR_GUARD_SELFTEST=1: negative control of the guard itself - a throw-away ~/.claude-cwrguard/settings.json
# is changed during the run, so the guard check MUST fail
GUARD_DIR = os.path.join(os.path.expanduser("~"), ".claude-cwrguard")
GUARD_SELFTEST = os.environ.get("CWR_GUARD_SELFTEST") == "1"
if GUARD_SELFTEST:
    os.makedirs(GUARD_DIR, exist_ok=True)
    open(os.path.join(GUARD_DIR, "settings.json"), "wb").write(b"{}")
real_before = real_files()
if GUARD_SELFTEST:
    open(os.path.join(GUARD_DIR, "settings.json"), "wb").write(b'{"changed": true}')
root = tempfile.mkdtemp(prefix="cwr-install-")
try:
    env = dict(os.environ, CLAUDE_WT_RESTORE_HOME=os.path.join(root, "home"), CLAUDE_WT_RESTORE_LANG="en",
               CLAUDE_WT_RESTORE_RUN_NAME=RUN_NAME)
    cfg = os.path.join(root, "cfg")
    os.makedirs(cfg)
    settings = os.path.join(cfg, "settings.json")
    original = {"model": "opus", "hooks": {"Stop": [{"matcher": "", "hooks": [{"type": "command", "command": "foreign.exe"}]}]}}
    with open(settings, "wb") as f:
        f.write(json.dumps(original, indent=2).replace("\n", "\r\n").encode() + b"\r\n")
    settings_before = open(settings, "rb").read()
    prof_crlf = os.path.join(root, "p1", "profile.ps1")
    os.makedirs(os.path.dirname(prof_crlf))
    prof_body = b"\xef\xbb\xbf# user line\r\nfunction x { 1 }\r\n"
    open(prof_crlf, "wb").write(prof_body)
    prof_new = os.path.join(root, "p2", "profile.ps1")  # does not exist yet
    bashrc = os.path.join(root, "bashrc")
    open(bashrc, "wb").write(b"alias ll='ls -l'\n")
    run_before = run_key()

    args = ["install", "--no-auto-detect", "--config-dir", cfg, "--profile", prof_crlf, "--profile", prof_new,
            "--bashrc", bashrc, "--at-logon"]
    rc, out = run(*args, env=env)
    check("install rc=0", rc == 0)
    if rc:
        print(out)
    installed = os.path.join(root, "home", "bin", "claude-wt-restore.exe")
    check("exe copied", os.path.isfile(installed))
    s = json.load(open(settings, encoding="utf-8"))
    ours = [h["command"] for ev in s["hooks"].values() for g in ev for h in g["hooks"] if "claude-wt-restore.exe" in h["command"]]
    check("4 hooks added", len(ours) == 4 and set(s["hooks"]) >= {"SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"})
    check("foreign hook kept", s["hooks"]["Stop"][0]["hooks"][0]["command"] == "foreign.exe")
    check("other keys kept", s["model"] == "opus")
    raw = open(settings, "rb").read()
    check("settings stay CRLF", raw.count(b"\r\n") == raw.count(b"\n"))
    check("settings backup made", any(n.startswith("settings.json.cwr-backup-") for n in os.listdir(cfg)))
    p1 = open(prof_crlf, "rb").read()
    check("profile keeps BOM and user lines", p1.startswith(prof_body))
    check("profile block CRLF", p1.count(b"\r\n") == p1.count(b"\n"))
    check("profile block ASCII", all(b < 128 for b in p1[3:]))
    check("new profile created with block", b"claude-wt-restore >>>" in open(prof_new, "rb").read())
    check("bashrc block", b"claude-restore()" in open(bashrc, "rb").read())
    check("Run key set to logon helper", (run_key() or "").lower().endswith('claude-wt-restore-logon.exe"'))

    # second install: nothing changes
    snap = {p: open(p, "rb").read() for p in (settings, prof_crlf, prof_new, bashrc)}
    backups = len(os.listdir(cfg))
    rc, out = run(*args, env=env)
    check("reinstall rc=0", rc == 0)
    check("reinstall is idempotent (files identical)", all(open(p, "rb").read() == b for p, b in snap.items()))
    check("reinstall made no new backup", len(os.listdir(cfg)) == backups)

    rc, out = run("doctor", env=env)
    check("doctor: hooks OK", "4 hooks" in out)
    check("doctor: blocks present", out.count("block present") == 3)

    # negative control: broken JSON is reported and left untouched
    bad = os.path.join(root, "badcfg")
    os.makedirs(bad)
    open(os.path.join(bad, "settings.json"), "wb").write(b"{ not json")
    rc, out = run("install", "--no-auto-detect", "--config-dir", bad, "--no-profile", env=env)
    check("neg: invalid settings.json -> error", rc != 0 and "invalid JSON" in out)
    check("neg: invalid settings.json untouched", open(os.path.join(bad, "settings.json"), "rb").read() == b"{ not json")
    shutil.rmtree(bad)

    # uninstall restores the files it recorded at install time (no --config-dir needed)
    rc, out = run("uninstall", env=env)
    check("uninstall rc=0", rc == 0)
    check("settings back to original content", json.load(open(settings, encoding="utf-8")) == original)
    check("settings original bytes", open(settings, "rb").read() == settings_before)
    check("profile back to original bytes", open(prof_crlf, "rb").read() == prof_body)
    check("bashrc back to original", open(bashrc, "rb").read() == b"alias ll='ls -l'\n")
    check("Run key removed", run_key() is None)
    rc, out = run("doctor", env=env)
    check("neg: doctor after uninstall reports not installed", rc != 0 and "not installed" in out)

    # MSI mode: --quiet prints nothing, --no-copy uses the exe in place and removes an older copied bin
    stale_bin = os.path.join(root, "home", "bin")
    os.makedirs(stale_bin, exist_ok=True)
    open(os.path.join(stale_bin, "claude-wt-restore.exe"), "wb").write(b"old copy")
    qargs = ["install", "--quiet", "--no-copy", "--no-auto-detect", "--config-dir", cfg, "--profile", prof_crlf]
    rc, out = run(*qargs, env=env)
    check("quiet install rc=0", rc == 0)
    check("quiet install prints nothing", out == "")
    s = json.load(open(settings, encoding="utf-8"))
    ours = [h["command"] for ev in s["hooks"].values() for g in ev for h in g["hooks"] if "claude-wt-restore.exe" in h["command"]]
    exe_fwd = os.path.abspath(EXE).replace("\\", "/").lower()
    check("no-copy: hooks point to the exe in place", len(ours) == 4 and all(exe_fwd in c.lower() for c in ours))
    check("no-copy: older copied bin removed", not os.path.exists(stale_bin))
    rc, out = run("install", "--quiet", "--bogus-option", env=env)
    check("neg: quiet install with a bad option fails and says why", rc != 0 and "--bogus-option" in out)
    rc, out = run("uninstall", "--quiet", env=env)
    check("quiet uninstall rc=0", rc == 0)
    check("quiet uninstall prints nothing", out == "")
    check("quiet uninstall: settings original bytes", open(settings, "rb").read() == settings_before)
    check("quiet uninstall: profile original bytes", open(prof_crlf, "rb").read() == prof_body)
finally:
    if run_before is None and run_key() is not None:
        subprocess.run(["reg", "delete", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run", "/v", RUN_NAME, "/f"],
                       capture_output=True)
    shutil.rmtree(root, ignore_errors=True)

# guard: nothing outside the sandbox changed
real_after = real_files()
changed = [p for p in real_before if real_before[p] != real_after.get(p)]
check("guard: real settings/profiles/bashrc/Run value untouched (%d checked)" % len(real_before), not changed)
for p in changed:
    print("   changed: " + p)
if GUARD_SELFTEST:
    shutil.rmtree(GUARD_DIR, ignore_errors=True)

print("INSTALL CHECK " + ("OK" if OK else "FAILED"))
sys.exit(0 if OK else 1)
