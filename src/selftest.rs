//! `selftest`: quick checks on the user's machine, each with a negative control.

use crate::args::keep_args;
use crate::entry::{classify, group_by_window, Entry, State};
use crate::install;
use crate::restore;
use crate::win;

pub fn run() -> i32 {
    let mut ok = true;
    let mut check = |name: &str, cond: bool| {
        ok &= cond;
        println!("{} {name}", if cond { "PASS" } else { "FAIL" });
    };
    let v = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();

    check("flags kept", keep_args(&v(&["--dangerously-skip-permissions", "--model", "opus", "hi"])) == Some(v(&["--dangerously-skip-permissions", "--model", "opus"])));
    check("neg: resume/continue/prompt dropped", keep_args(&v(&["-c", "-r", "abc", "--fork-session", "do it"])) == Some(vec![]));
    check("neg: headless (-p) not registered", keep_args(&v(&["-p", "x"])).is_none());

    let me = std::process::id();
    let ct = win::proc_ctime(me);
    check("own process alive", win::proc_alive(me, ct));
    check("neg: other creation time = dead (pid reuse)", !win::proc_alive(me, ct.map(|c| c + 1)));
    check("neg: missing pid = dead", !win::proc_alive(4_294_967_000, None));
    let cl = win::proc_cmdline(me).unwrap_or_default();
    check("command line of a process readable", cl.to_ascii_lowercase().contains("selftest"));
    check("image path readable", win::proc_image(me).map(|p| p.to_ascii_lowercase().ends_with(".exe")).unwrap_or(false));
    check("argv split like the C runtime", win::split_cmdline(r#"a "b c" d"#) == v(&["a", "b c", "d"]));
    check("process table has this process", win::process_table().contains_key(&me));
    check("Documents folder resolves", win::documents_dir().map(|d| d.is_dir()).unwrap_or(false));

    let t = 1.0e6;
    let e = Entry { key: "k".into(), wt_session: "w".into(), hwnd: Some(1), updated_at: t, ..Default::default() };
    check("orphan detected", classify(&e, t, false, true, 3.0) == State::Orphan);
    check("neg: running is not restored", classify(&e, t, true, true, 3.0) == State::Running);
    check("neg: /exit is not restored", classify(&Entry { closed: true, ..e.clone() }, t, false, true, 3.0) == State::Closed);
    check("neg: too old", classify(&Entry { updated_at: 0.0, ..e.clone() }, t, false, true, 3.0) == State::TooOld);
    check("neg: no window", classify(&Entry { hwnd: None, ..e.clone() }, t, false, true, 3.0) == State::NoWindow);
    let g = group_by_window(vec![
        Entry { key: "a".into(), hwnd: Some(1), pane_started: 3.0, ..Default::default() },
        Entry { key: "b".into(), hwnd: Some(2), pane_started: 1.0, ..Default::default() },
        Entry { key: "c".into(), hwnd: Some(1), pane_started: 2.0, ..Default::default() },
    ]);
    check("windows grouped, tabs ordered", g.iter().map(|x| x.iter().map(|e| e.key.clone()).collect::<Vec<_>>()).collect::<Vec<_>>() == vec![v(&["b"]), v(&["c", "a"])]);
    let a = restore::wt_args(&g[1], r"C:\x\claude-wt-restore.exe");
    check("wt command: one window, two tabs", a[..2] == v(&["-w", "new"]) && a.iter().filter(|x| *x == ";").count() == 1);

    let mut s: serde_json::Value = serde_json::json!({"hooks": {"Stop": [{"hooks": [{"type": "command", "command": "keep.exe"}]}]}});
    let merged = install::merge_hooks(&mut s, r"C:\x\claude-wt-restore.exe").is_ok();
    let once = s.clone();
    let _ = install::merge_hooks(&mut s, r"C:\x\claude-wt-restore.exe");
    check("hook merge idempotent", merged && s == once && install::count_our_hooks(&s).0 == install::HOOK_EVENTS.len());
    install::remove_hooks(&mut s);
    check("hook removal keeps foreign hooks", install::count_our_hooks(&s).0 == 0 && s["hooks"]["Stop"][0]["hooks"][0]["command"] == "keep.exe");
    let b = install::powershell_block(r"C:\x\claude-wt-restore.exe");
    let text = install::upsert_block("a\nb\n", &b);
    check("profile block idempotent", install::upsert_block(&text, &b) == text && install::remove_block(&text).trim_end() == "a\nb");
    check("profile block is ASCII", install::powershell_block("C:\\Users\\Иван\\x.exe").is_ascii());
    check("wt.exe found", restore::wt_exe().is_some());

    println!("SELFTEST {}", if ok { "OK" } else { "FAILED" });
    if ok {
        0
    } else {
        1
    }
}
