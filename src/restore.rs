//! Reopening closed sessions: `restore`, `auto`, `resume`, `logon`, `list`, `forget`, `import`.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use crate::config::{self, log, now, Config};
use crate::entry::{self, Entry, State};
use crate::i18n::t;
use crate::win;

pub fn orphans(cfg: &Config, include_old: bool) -> Vec<Entry> {
    let t = now();
    entry::all()
        .into_iter()
        .filter(|e| match entry::state_of(e, t, cfg.max_age_days) {
            State::Orphan => true,
            State::TooOld => include_old,
            _ => false,
        })
        .collect()
}

/// Windows Terminal launcher: the app-execution alias first, then PATH.
pub fn wt_exe() -> Option<PathBuf> {
    if let Some(la) = std::env::var_os("LOCALAPPDATA") {
        let p = PathBuf::from(la).join("Microsoft").join("WindowsApps").join("wt.exe");
        if p.exists() {
            return Some(p);
        }
    }
    which("wt.exe")
}

pub fn which(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path).map(|d| d.join(name)).find(|p| p.is_file())
}

/// `;` separates commands on the wt.exe command line; a literal one must be escaped.
fn wt_escape(s: &str) -> String {
    s.replace(';', "\\;")
}

fn start_dir(e: &Entry) -> String {
    if !e.cwd.is_empty() && Path::new(&e.cwd).is_dir() {
        e.cwd.clone()
    } else {
        config::user_home().display().to_string()
    }
}

/// Arguments for wt.exe: one new window, one tab per entry, each tab runs `<self> resume <key>`.
pub fn wt_args(group: &[Entry], self_exe: &str) -> Vec<String> {
    let mut a: Vec<String> = vec!["-w".into(), "new".into()];
    for (i, e) in group.iter().enumerate() {
        if i > 0 {
            a.push(";".into());
        }
        a.extend(["new-tab".into(), "-d".into(), wt_escape(&start_dir(e)), wt_escape(self_exe), "resume".into(), e.key.clone()]);
    }
    a
}

/// "pid ctime" of this process: the lock belongs to a process, not to a point in time.
fn lock_owner_id() -> String {
    let pid = std::process::id();
    format!("{pid} {}", win::proc_ctime(pid).unwrap_or(0))
}

/// The restore lock is a folder with an `owner` file. A lock whose owner process is gone (for example
/// after Ctrl+C) is taken over at once; a lock without an owner file is taken over after 10 minutes.
fn take_lock() -> bool {
    let p = config::lock_path();
    let _ = fs::create_dir_all(config::state_dir());
    for _ in 0..2 {
        if fs::create_dir(&p).is_ok() {
            let _ = fs::write(p.join("owner"), lock_owner_id());
            return true;
        }
        let stale = match fs::read_to_string(p.join("owner")) {
            Ok(o) => {
                let mut it = o.split_whitespace().map(|x| x.parse::<u64>().unwrap_or(0));
                let (pid, ct) = (it.next().unwrap_or(0) as u32, it.next().unwrap_or(0));
                pid == 0 || !win::proc_alive(pid, if ct == 0 { None } else { Some(ct) })
            }
            Err(_) => fs::metadata(&p)
                .ok()
                .and_then(|m| m.modified().ok())
                .and_then(|x| x.elapsed().ok())
                .map(|d| d.as_secs() > 600)
                .unwrap_or(true),
        };
        if !stale {
            return false;
        }
        let _ = fs::remove_dir_all(&p);
    }
    false
}

fn release_lock() {
    let p = config::lock_path();
    if fs::read_to_string(p.join("owner")).map(|o| o == lock_owner_id()).unwrap_or(false) {
        let _ = fs::remove_dir_all(&p);
    }
}

/// Marker a restored tab writes with the handle of its own window, so the restorer moves exactly
/// that window and not some other Windows Terminal window that happened to open meanwhile.
pub fn window_marker(key: &str) -> PathBuf {
    config::claimed_dir().join(format!("{key}.hwnd"))
}

fn self_exe() -> String {
    std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_else(|_| config::EXE_NAME.into())
}

/// Path of the console exe (the logon helper lives next to it).
fn console_exe() -> String {
    let me = std::env::current_exe().unwrap_or_default();
    let sib = me.with_file_name(config::EXE_NAME);
    if sib.exists() {
        sib.display().to_string()
    } else {
        self_exe()
    }
}

pub fn restore_entries(cfg: &Config, es: Vec<Entry>, dry: bool, quiet: bool) -> i32 {
    if es.is_empty() {
        if !quiet {
            println!("{}", t("nothing", &[]));
        }
        return 0;
    }
    if !dry && !take_lock() {
        println!("{}", t("busy", &[]));
        return 0;
    }
    // re-read under the lock: another restorer may have taken some of these meanwhile
    let es: Vec<Entry> = if dry {
        es
    } else {
        let t0 = now();
        es.into_iter()
            .filter_map(|e| {
                let cur = entry::load(&e.key)?;
                let ok = cur.session_id == e.session_id
                    && matches!(entry::state_of(&cur, t0, cfg.max_age_days), State::Orphan | State::TooOld);
                ok.then_some(cur)
            })
            .collect()
    };
    if es.is_empty() {
        if !dry {
            release_lock();
        }
        if !quiet {
            println!("{}", t("nothing", &[]));
        }
        return 0;
    }
    win::set_dpi_aware();
    let exe = console_exe();
    let wt = wt_exe();
    let mut rc = 0;
    for g in entry::group_by_window(es) {
        let args = wt_args(&g, &exe);
        let title = if g[0].window_title.is_empty() { "Claude".to_string() } else { g[0].window_title.clone() };
        if dry {
            println!("[dry-run] {} - {}:", title, g.len());
            for e in &g {
                println!("   {}  --resume {}  {}", e.cwd, e.session_id, e.args.join(" "));
            }
            println!("   wt.exe {}", args.join(" "));
            continue;
        }
        let Some(wt) = wt.clone() else {
            println!("{}", t("restore_failed", &[("err", "wt.exe not found")]));
            rc = 1;
            break;
        };
        for e in &g {
            let mut e2 = e.clone();
            e2.restoring_at = now();
            let _ = entry::save(&e2);
            let _ = fs::remove_file(window_marker(&e.key));
        }
        let before = win::wt_windows();
        if let Err(err) = Command::new(&wt).args(&args).spawn() {
            println!("{}", t("restore_failed", &[("err", &err.to_string())]));
            log(&format!("restore spawn failed: {err}"));
            rc = 1;
            continue;
        }
        // the window is identified by the marker its first tab writes; a new Windows Terminal window
        // is only used as a fallback if no marker appears (for example an older exe in the tab)
        let mut new = None;
        let mut fallback = None;
        let t0 = Instant::now();
        while t0.elapsed() < Duration::from_secs(30) && new.is_none() {
            std::thread::sleep(Duration::from_millis(250));
            new = g
                .iter()
                .filter_map(|e| fs::read_to_string(window_marker(&e.key)).ok())
                .filter_map(|s| s.trim().parse::<i64>().ok())
                .find(|h| win::is_window(*h));
            if fallback.is_none() {
                fallback = win::wt_windows().into_iter().find(|h| !before.contains(h));
            }
            if new.is_none() && fallback.is_some() && t0.elapsed() > Duration::from_secs(20) {
                break;
            }
        }
        let new = new.or(fallback);
        let mut fixes = 0;
        if let (Some(h), Some(want), true) = (new, g[0].placement.as_ref(), cfg.restore_placement) {
            // Windows Terminal positions a new window itself during start-up (sometimes after our
            // first move), so the saved placement is held for a few seconds.
            let t1 = Instant::now();
            while t1.elapsed() < Duration::from_millis(cfg.placement_hold_ms) {
                if let Some(cur) = win::get_placement(h) {
                    if cur.rect != want.rect || (cur.show == 3) != (want.show == 3) {
                        win::set_placement(h, want);
                        fixes += 1;
                    }
                }
                std::thread::sleep(Duration::from_millis(300));
            }
        }
        let keys: Vec<&str> = g.iter().map(|e| e.key.as_str()).collect();
        log(&format!(
            "restore window old={:?} new={:?} tabs={:?} placement_fixes={} final={:?}",
            g[0].hwnd,
            new,
            keys,
            fixes,
            new.and_then(win::get_placement)
        ));
        println!("{}", t("restored", &[("title", &title), ("n", &g.len().to_string())]));
    }
    if !dry {
        release_lock();
    }
    rc
}

pub fn cmd_restore(argv: &[String]) -> i32 {
    let cfg = Config::load();
    let has = |f: &str| argv.iter().any(|a| a == f);
    let es = orphans(&cfg, has("--all"));
    if has("--check") {
        let mut folders: Vec<&str> = es.iter().map(|e| e.cwd.as_str()).collect();
        folders.sort();
        folders.dedup();
        let v = serde_json::json!({"sessions": es.len(), "windows": entry::group_by_window(es.clone()).len(), "folders": folders});
        println!("{v}");
        return 0;
    }
    if has("--pick") {
        return pick(&cfg, es);
    }
    restore_entries(&cfg, es, has("--dry-run"), false)
}

fn describe(e: &Entry) -> String {
    let title = if e.window_title.is_empty() { "-" } else { e.window_title.as_str() };
    format!("{}  [{}]  {}  {}", e.cwd, short(&e.session_id), config::utc_stamp(e.updated_at), title)
}

fn short(s: &str) -> String {
    s.chars().take(8).collect()
}

fn pick(cfg: &Config, es: Vec<Entry>) -> i32 {
    if es.is_empty() {
        println!("{}", t("nothing", &[]));
        return 0;
    }
    println!("{}", t("pick_header", &[]));
    for (i, e) in es.iter().enumerate() {
        println!("  {:>2}. {}", i + 1, describe(e));
    }
    print!("{}", t("pick_prompt", &[]));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    let _ = std::io::stdin().read_line(&mut line);
    let chosen = match parse_pick(&line, es.len()) {
        Some(v) => v,
        None => {
            println!("{}", t("cancelled", &[]));
            return 0;
        }
    };
    let sel: Vec<Entry> = es.into_iter().enumerate().filter(|(i, _)| chosen.contains(&(i + 1))).map(|(_, e)| e).collect();
    restore_entries(cfg, sel, false, false)
}

/// "" -> all; "0" / garbage only -> None (cancel); "1 3,4" -> [1,3,4] (out of range ignored).
pub fn parse_pick(line: &str, n: usize) -> Option<Vec<usize>> {
    let line = line.trim();
    if line.is_empty() {
        return Some((1..=n).collect());
    }
    let v: Vec<usize> = line
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|x| x.parse::<usize>().ok())
        .filter(|&x| x >= 1 && x <= n)
        .collect();
    if v.is_empty() {
        None
    } else {
        Some(v)
    }
}

/// Called from the shell profile in a fresh interactive tab.
pub fn cmd_auto() -> i32 {
    let cfg = Config::load();
    if !cfg.auto_restore || std::env::var_os("CLAUDE_WT_RESTORE_CHILD").is_some() || std::env::var_os("WT_SESSION").is_none() {
        return 0;
    }
    entry::cleanup(cfg.max_age_days);
    let es = orphans(&cfg, false);
    if es.is_empty() {
        return 0;
    }
    let mut folders: Vec<&str> = es.iter().map(|e| e.cwd.as_str()).collect();
    folders.sort();
    folders.dedup();
    let windows = entry::group_by_window(es.clone()).len();
    println!(
        "{}",
        t("found", &[("n", &es.len().to_string()), ("w", &windows.to_string()), ("f", &folders.join(", "))])
    );
    println!("{}", t("countdown", &[("d", &cfg.auto_delay_seconds.to_string())]));
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(cfg.auto_delay_seconds) {
        if let Some(ch) = win::read_key() {
            match ch.to_lowercase().next().unwrap_or(ch) {
                'n' | 'т' => {
                    println!("{}", t("skipped", &[]));
                    return 0;
                }
                'f' | 'а' => {
                    for mut e in es {
                        e.closed = true;
                        e.closed_reason = "forget".into();
                        let _ = entry::save(&e);
                    }
                    println!("{}", t("forgot_auto", &[]));
                    return 0;
                }
                '\r' | '\n' | ' ' => break,
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    restore_entries(&cfg, es, false, false)
}

/// Restore at Windows sign-in (opt-in), run by the windowless logon helper.
pub fn cmd_logon() -> i32 {
    let cfg = Config::load();
    std::thread::sleep(Duration::from_secs(cfg.logon_delay_seconds));
    let es = orphans(&cfg, false);
    log(&format!("logon: orphans={}", es.len()));
    restore_entries(&cfg, es, false, true)
}

/// Atomically take an entry (only one tab may restore it). Returns the entry and its claimed file.
pub fn claim(key: &str) -> Option<(Entry, PathBuf)> {
    if !entry::valid_key(key) {
        return None;
    }
    let src = entry::entry_path(key);
    let _ = fs::create_dir_all(config::claimed_dir());
    let dst = config::claimed_dir().join(format!("{key}.{}.json", (now() * 1000.0) as u64));
    fs::rename(&src, &dst).ok()?;
    let e = entry::read_entry(&dst)?;
    log(&format!("claim {key} sid={} by={}", e.session_id, std::env::var("WT_SESSION").unwrap_or_default()));
    Some((e, dst))
}

/// Give a claimed entry back (Claude could not be started), so it is offered again.
fn unclaim(e: &Entry, claimed: &Path) {
    if entry::entry_path(&e.key).exists() {
        return;
    }
    let mut e2 = e.clone();
    e2.restoring_at = 0.0;
    if entry::save(&e2).is_ok() {
        let _ = fs::remove_file(claimed);
        log(&format!("unclaim {} sid={}", e.key, e.session_id));
    }
}

/// The command that starts Claude Code for a restored entry.
pub fn claude_launcher(cfg: &Config, e: &Entry) -> Option<Vec<String>> {
    if !cfg.claude_command.is_empty() {
        return Some(vec![cfg.claude_command.clone()]);
    }
    if !e.launcher.is_empty() {
        let files_ok = e.launcher.iter().enumerate().all(|(i, a)| (i > 0 && a.starts_with('-')) || Path::new(a).exists());
        if files_ok {
            return Some(e.launcher.clone());
        }
    }
    if let Some(p) = which("claude.exe") {
        return Some(vec![p.display().to_string()]);
    }
    if let Some(p) = which("claude.cmd") {
        return Some(vec!["cmd.exe".into(), "/d".into(), "/c".into(), p.display().to_string()]);
    }
    None
}

fn shell_command(cfg: &Config, e: &Entry) -> Command {
    let kind = if e.shell.is_empty() { cfg.default_shell.as_str() } else { e.shell.as_str() };
    let path_ok = !e.shell_path.is_empty() && Path::new(&e.shell_path).is_file();
    // Git Bash is only reused by its recorded path; without it the tab falls back to PowerShell
    let kind = if kind == "bash" && !path_ok { "powershell" } else { kind };
    let exe = if path_ok {
        e.shell_path.clone()
    } else {
        match kind {
            "pwsh" => "pwsh.exe".into(),
            "cmd" => "cmd.exe".into(),
            _ => "powershell.exe".into(),
        }
    };
    let mut c = Command::new(exe);
    match kind {
        "cmd" => {}
        "bash" => {
            c.args(["--login", "-i"]);
        }
        _ => {
            c.arg("-NoLogo");
        }
    }
    c
}

/// Runs inside a restored tab: `claude --resume <id>` with the old folder, account and flags,
/// then (by default) the old shell, so the tab stays usable after Claude exits.
pub fn cmd_resume(key: &str) -> i32 {
    let cfg = Config::load();
    win::ignore_ctrl_c();
    let Some((e, claimed)) = claim(key) else {
        println!("{}", t("claim_failed", &[]));
        return run_shell(&cfg, &Entry::default());
    };
    if let Some(h) = win::own_wt_window() {
        let _ = fs::write(window_marker(key), h.to_string());
    }
    let dir = start_dir(&e);
    if dir != e.cwd {
        println!("{}", t("cwd_missing", &[("cwd", &e.cwd), ("alt", &dir)]));
    }
    let _ = std::env::set_current_dir(&dir);
    let shell_kind = if e.shell.is_empty() { cfg.default_shell.clone() } else { e.shell.clone() };
    let mut rc = 0;
    match claude_launcher(&cfg, &e) {
        None => {
            println!("{}", t("no_claude", &[]));
            unclaim(&e, &claimed);
        }
        Some(l) => {
            println!("{}", t("resuming", &[("sid", &e.session_id), ("cwd", &dir)]));
            let mut c = Command::new(&l[0]);
            c.args(&l[1..]).args(&e.args).arg("--resume").arg(&e.session_id);
            // the account and the hints for the hook go to Claude only, never to the shell started later
            if e.config_dir.is_empty() {
                c.env_remove("CLAUDE_CONFIG_DIR");
            } else {
                c.env("CLAUDE_CONFIG_DIR", &e.config_dir);
            }
            c.env("CLAUDE_WT_RESTORE_SHELL", format!("{}|{}", shell_kind, e.shell_path));
            c.env("CLAUDE_WT_RESTORE_PANE_STARTED", format!("{}", e.pane_started));
            match c.status() {
                Ok(st) => rc = st.code().unwrap_or(0),
                Err(err) => {
                    println!("{}: {err}", l[0]);
                    log(&format!("resume {key}: start failed: {err}"));
                    unclaim(&e, &claimed);
                }
            }
        }
    }
    if cfg.after_exit == "close" {
        return rc;
    }
    run_shell(&cfg, &e)
}

fn run_shell(cfg: &Config, e: &Entry) -> i32 {
    let mut c = shell_command(cfg, e);
    c.env("CLAUDE_WT_RESTORE_CHILD", "1");
    c.status().ok().and_then(|s| s.code()).unwrap_or(0)
}

pub fn cmd_list(argv: &[String]) -> i32 {
    let cfg = Config::load();
    let t0 = now();
    let es = entry::all();
    if argv.iter().any(|a| a == "--json") {
        let v: Vec<serde_json::Value> = es
            .iter()
            .map(|e| {
                let mut j = serde_json::to_value(e).unwrap_or_default();
                j["state"] = serde_json::json!(entry::state_of(e, t0, cfg.max_age_days).name());
                j
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
        return 0;
    }
    if es.is_empty() {
        println!("{}", t("no_entries", &[]));
        return 0;
    }
    println!("{:<9} {:<8} {:<20} {:<8} {:<10} folder", "state", "pane", "updated (UTC)", "session", "window");
    for e in &es {
        println!(
            "{:<9} {:<8} {:<20} {:<8} {:<10} {}",
            entry::state_of(e, t0, cfg.max_age_days).name(),
            short(&e.key),
            config::utc_stamp(e.updated_at),
            short(&e.session_id),
            e.hwnd.map(|h| h.to_string()).unwrap_or_else(|| "-".into()),
            e.cwd
        );
    }
    0
}

pub fn cmd_forget(argv: &[String]) -> i32 {
    let cfg = Config::load();
    let what = argv.first().map(|s| s.as_str()).unwrap_or("--all-orphans");
    let t0 = now();
    let mut n = 0;
    for mut e in entry::all() {
        let st = entry::state_of(&e, t0, cfg.max_age_days);
        let hit = match what {
            "--all-orphans" => matches!(st, State::Orphan | State::TooOld),
            "--all" => st != State::Running,
            k => e.key == k || e.key.starts_with(k) && k.len() >= 4,
        };
        if hit && !e.closed {
            e.closed = true;
            e.closed_reason = "forget".into();
            let _ = entry::save(&e);
            n += 1;
        }
    }
    println!("{}", t("forgotten", &[("n", &n.to_string())]));
    0
}

/// Copy records from another state folder (for example one written by an older version).
pub fn cmd_import(dir: &str) -> i32 {
    let (mut n, mut skipped) = (0, 0);
    let Ok(rd) = fs::read_dir(dir) else {
        crate::say!("{dir}: not a folder");
        return 1;
    };
    for f in rd.flatten() {
        let p = f.path();
        if !p.extension().map(|x| x == "json").unwrap_or(false) {
            continue;
        }
        let Some(mut e) = entry::read_entry(&p) else {
            skipped += 1;
            continue;
        };
        if !entry::valid_key(&e.key) || e.session_id.is_empty() {
            skipped += 1;
            continue;
        }
        if let Some(cur) = entry::load(&e.key) {
            if cur.updated_at >= e.updated_at {
                skipped += 1;
                continue;
            }
        }
        if e.version == 0 {
            // pre-1.0 records were written by a DPI-unaware process: convert to physical pixels
            win::set_dpi_aware();
            let dpi = win::system_dpi();
            e.placement = e.placement.as_ref().map(|p| entry::scale_placement(p, dpi));
            e.version = 1;
        }
        if e.registered_by.is_empty() {
            e.registered_by = "import".into();
        }
        if entry::save(&e).is_ok() {
            n += 1;
            log(&format!("import {} sid={} from {}", e.key, e.session_id, p.display()));
        }
    }
    crate::say!("{}", t("imported", &[("n", &n.to_string()), ("s", &skipped.to_string())]));
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wt_command_line() {
        let e = |k: &str, cwd: &str| Entry { key: k.into(), cwd: cwd.into(), ..Default::default() };
        let tmp = std::env::temp_dir().display().to_string();
        let a = wt_args(&[e("a", &tmp), e("b", &tmp)], r"C:\p q\claude-wt-restore.exe");
        assert_eq!(&a[..2], &["-w", "new"]);
        assert_eq!(a.iter().filter(|x| *x == ";").count(), 1);
        assert!(a.windows(2).any(|w| w[0] == "resume" && w[1] == "a"));
        assert!(a.windows(2).any(|w| w[0] == "resume" && w[1] == "b"));
        // a semicolon inside a value is escaped, never a separator
        assert_eq!(wt_escape(r"C:\a;b"), r"C:\a\;b");
        // missing folder falls back to the user profile
        let a = wt_args(&[e("c", r"Z:\definitely\missing\dir")], "x.exe");
        assert_eq!(a[4], config::user_home().display().to_string());
    }

    #[test]
    fn pick_parsing() {
        assert_eq!(parse_pick("", 3), Some(vec![1, 2, 3]));
        assert_eq!(parse_pick("1 3", 3), Some(vec![1, 3]));
        assert_eq!(parse_pick("2,3", 3), Some(vec![2, 3]));
        assert_eq!(parse_pick("0", 3), None);
        assert_eq!(parse_pick("9 x", 3), None);
    }
}
