//! `doctor`: check the installation and the environment, explain what is wrong.

use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, now, Config, APP, VERSION};
use crate::entry::{self, State};
use crate::install::{self, Manifest};
use crate::restore;
use crate::win;

struct Report {
    fails: usize,
    warns: usize,
}

impl Report {
    fn ok(&mut self, msg: &str) {
        println!("  OK    {msg}");
    }
    fn warn(&mut self, msg: &str) {
        self.warns += 1;
        println!("  WARN  {msg}");
    }
    fn fail(&mut self, msg: &str) {
        self.fails += 1;
        println!("  FAIL  {msg}");
    }
}

/// Windows Terminal settings files (Store, Preview, unpackaged).
fn wt_settings_files() -> Vec<PathBuf> {
    let Some(la) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return Vec::new() };
    [
        la.join("Packages").join("Microsoft.WindowsTerminal_8wekyb3d8bbwe").join("LocalState").join("settings.json"),
        la.join("Packages").join("Microsoft.WindowsTerminalPreview_8wekyb3d8bbwe").join("LocalState").join("settings.json"),
        la.join("Microsoft").join("Windows Terminal").join("settings.json"),
    ]
    .into_iter()
    .filter(|p| p.exists())
    .collect()
}

/// `"firstWindowPreference": "persistedWindowLayout"` makes Windows Terminal reopen its own windows
/// on start - together with this tool that gives every session twice. The file is JSON with comments,
/// so a plain text search is used (comment lines are skipped).
pub fn wt_persists_layout(text: &str) -> bool {
    text.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| {
        let c: String = l.chars().filter(|c| !c.is_whitespace()).collect();
        c.contains("\"firstWindowPreference\":\"persistedWindowLayout\"")
    })
}

/// Version from a WindowsApps path like ...\Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe\...
pub fn wt_version_from_path(p: &str) -> Option<String> {
    let i = p.find("WindowsTerminal")?;
    let rest = &p[i..];
    let start = rest.find('_')? + 1;
    let ver: String = rest[start..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    if ver.is_empty() {
        None
    } else {
        Some(ver)
    }
}

pub fn run() -> i32 {
    let mut r = Report { fails: 0, warns: 0 };
    let cfg = Config::load();
    println!("{APP} {VERSION} doctor");
    let me = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
    println!("  exe:   {me}");
    println!("  home:  {}", config::home().display());

    // installation
    match Manifest::load() {
        Some(m) => {
            if Path::new(&m.exe).exists() {
                r.ok(&format!("installed {} at {}", m.version, m.exe));
            } else {
                r.fail(&format!("installed exe is missing: {} (run install again)", m.exe));
            }
            if m.version != VERSION {
                r.warn(&format!("this exe is {VERSION}, the installed one is {}", m.version));
            }
            check_hooks(&mut r, &m);
            check_profiles(&mut r, &m);
            match (m.at_logon, win::reg::get(win::reg::RUN_KEY, &config::run_value_name())) {
                (true, Some(v)) => r.ok(&format!("restore at sign-in: {v}")),
                (true, None) => r.fail("restore at sign-in is enabled but the Run key is missing (run install --at-logon)"),
                (false, Some(v)) => r.warn(&format!("Run key present but not in manifest: {v}")),
                (false, None) => r.ok("restore at sign-in: off (enable with install --at-logon)"),
            }
        }
        None => r.fail("not installed (no install.json) - run: claude-wt-restore install"),
    }

    // Windows Terminal
    match restore::wt_exe() {
        Some(p) => r.ok(&format!("wt.exe: {}", p.display())),
        None => r.fail("wt.exe not found - install Windows Terminal (or enable its app execution alias)"),
    }
    let ver = win::wt_windows().into_iter().find_map(|h| win::proc_image(win::window_pid(h)).and_then(|p| wt_version_from_path(&p)));
    match ver {
        Some(v) => r.ok(&format!("Windows Terminal version {v}")),
        None => println!("  INFO  Windows Terminal version unknown (no terminal window open)"),
    }
    for f in wt_settings_files() {
        let text = fs::read_to_string(&f).unwrap_or_default();
        if wt_persists_layout(&text) {
            r.warn(&format!(
                "{}: firstWindowPreference = persistedWindowLayout. Windows Terminal reopens its own windows too, \
                 so sessions may open twice. Either set it to \"defaultProfile\" or run: claude-wt-restore config set auto_restore false",
                f.display()
            ));
        } else {
            r.ok(&format!("{}: no conflicting window persistence", f.display()));
        }
    }

    // environment
    if win::set_dpi_aware() {
        r.ok("per-monitor DPI awareness available");
    } else {
        r.warn("per-monitor DPI awareness not available (window positions may be off on scaled monitors)");
    }
    match restore::claude_launcher(&cfg, &entry::Entry::default()) {
        Some(l) => r.ok(&format!("claude: {}", l.join(" "))),
        None => r.warn("claude not found in PATH (restored tabs use the path recorded per session)"),
    }
    if std::env::var_os("WT_SESSION").is_none() {
        println!("  INFO  this shell is not inside Windows Terminal (WT_SESSION is not set)");
    }
    if let Err(e) = cfg.validate() {
        r.fail(&format!("config.json: {e}"));
    } else {
        r.ok(&format!("config: {} (auto_restore={}, max_age_days={})", config::config_path().display(), cfg.auto_restore, cfg.max_age_days));
    }
    let probe = config::state_dir().join(format!("probe{}", std::process::id()));
    match fs::create_dir_all(config::state_dir()).and_then(|_| fs::write(&probe, b"x")) {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            r.ok(&format!("state folder writable: {}", config::state_dir().display()));
        }
        Err(e) => r.fail(&format!("state folder not writable: {e}")),
    }

    // sessions
    let t = now();
    let es = entry::all();
    let count = |s: State| es.iter().filter(|e| entry::state_of(e, t, cfg.max_age_days) == s).count();
    println!(
        "  INFO  sessions: running {}, orphan {}, closed {}, other {}",
        count(State::Running),
        count(State::Orphan),
        count(State::Closed),
        es.len() - count(State::Running) - count(State::Orphan) - count(State::Closed)
    );
    println!("doctor: {} failure(s), {} warning(s)", r.fails, r.warns);
    if r.fails > 0 {
        1
    } else {
        0
    }
}

fn check_hooks(r: &mut Report, m: &Manifest) {
    for d in &m.config_dirs {
        let p = Path::new(d).join("settings.json");
        let v: serde_json::Value = match fs::read(&p).ok().and_then(|b| serde_json::from_slice(&b).ok()) {
            Some(v) => v,
            None => {
                r.fail(&format!("{}: missing or invalid JSON", p.display()));
                continue;
            }
        };
        let (n, cmds) = install::count_our_hooks(&v);
        let want = install::HOOK_EVENTS.len();
        let current = cmds.iter().all(|c| c.contains(&m.exe.replace('\\', "/")));
        if n == want && current {
            r.ok(&format!("{}: {n} hooks", p.display()));
        } else {
            r.fail(&format!("{}: {n} of {want} hooks{} (run install again)", p.display(), if current { "" } else { ", wrong exe path" }));
        }
        if v.get("disableAllHooks").and_then(|x| x.as_bool()).unwrap_or(false) {
            r.warn(&format!("{}: disableAllHooks is true - nothing will be recorded", p.display()));
        }
    }
}

fn check_profiles(r: &mut Report, m: &Manifest) {
    let mut list = m.profiles.clone();
    if !m.bashrc.is_empty() {
        list.push(m.bashrc.clone());
    }
    for p in list {
        let text = install::read_text_any(std::path::Path::new(&p));
        if install::has_block(&text) {
            r.ok(&format!("{p}: block present"));
        } else {
            r.fail(&format!("{p}: block missing (run install again)"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn persisted_layout_detection() {
        assert!(wt_persists_layout("{\n  \"firstWindowPreference\": \"persistedWindowLayout\",\n}"));
        assert!(!wt_persists_layout("{\n  // \"firstWindowPreference\": \"persistedWindowLayout\",\n}"));
        assert!(!wt_persists_layout("{ \"firstWindowPreference\": \"defaultProfile\" }"));
    }

    #[test]
    fn version_parsing() {
        assert_eq!(
            wt_version_from_path(r"C:\Program Files\WindowsApps\Microsoft.WindowsTerminal_1.21.3231.0_x64__8wekyb3d8bbwe\WindowsTerminal.exe"),
            Some("1.21.3231.0".into())
        );
        assert_eq!(wt_version_from_path(r"C:\x\WindowsTerminal.exe"), None);
    }
}
