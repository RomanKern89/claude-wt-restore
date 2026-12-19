//! One record per terminal pane that runs (or ran) an interactive Claude Code session.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, now, write_atomic};
use crate::win;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Default)]
pub struct Placement {
    /// SW_* value: 1 normal, 2 minimized, 3 maximized
    pub show: u32,
    /// normal (restored) rectangle in workspace coordinates: left, top, right, bottom
    pub rect: [i32; 4],
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Entry {
    pub version: u32,
    /// file name: Windows Terminal pane id (WT_SESSION) without braces
    pub key: String,
    pub wt_session: String,
    pub session_id: String,
    pub transcript_path: String,
    pub cwd: String,
    /// CLAUDE_CONFIG_DIR of the session ("" = default account)
    pub config_dir: String,
    /// flags repeated on resume (see args.rs)
    pub args: Vec<String>,
    /// how Claude was started: [claude.exe] or [node.exe, cli.js]
    pub launcher: Vec<String>,
    /// shell of the pane: "powershell" | "pwsh" | "cmd" | "" (unknown)
    pub shell: String,
    pub shell_path: String,
    pub claude_pid: u32,
    pub claude_ctime: Option<u64>,
    pub hwnd: Option<i64>,
    pub placement: Option<Placement>,
    pub window_title: String,
    pub pane_started: f64,
    pub updated_at: f64,
    pub source: String,
    pub registered_by: String,
    pub closed: bool,
    pub closed_reason: String,
    pub restoring_at: f64,
}

pub const RESTORING_HOLD: f64 = 120.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Claude is still running in that pane
    Running,
    /// exited cleanly (/exit) or forgotten by the user
    Closed,
    /// not inside Windows Terminal - nothing to reopen
    NoWindow,
    /// the session never got a message, `claude --resume` would have nothing to load
    Empty,
    /// older than max_age_days
    TooOld,
    /// a restore was started a moment ago
    Restoring,
    /// the window was closed / the process died: this is what gets restored
    Orphan,
}

impl State {
    pub fn name(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Closed => "closed",
            State::NoWindow => "no-window",
            State::Empty => "empty",
            State::TooOld => "too-old",
            State::Restoring => "restoring",
            State::Orphan => "orphan",
        }
    }
}

/// Pure state decision; `alive` is passed in so the logic is testable without processes.
pub fn classify(e: &Entry, t: f64, alive: bool, transcript_exists: bool, max_age_days: f64) -> State {
    if e.closed {
        return State::Closed;
    }
    if alive {
        return State::Running;
    }
    if e.hwnd.is_none() || e.wt_session.is_empty() {
        return State::NoWindow;
    }
    if !e.transcript_path.is_empty() && !transcript_exists {
        return State::Empty;
    }
    if t - e.updated_at > max_age_days * 86400.0 {
        return State::TooOld;
    }
    if t - e.restoring_at < RESTORING_HOLD {
        return State::Restoring;
    }
    State::Orphan
}

pub fn state_of(e: &Entry, t: f64, max_age_days: f64) -> State {
    let alive = !e.closed && win::proc_alive(e.claude_pid, e.claude_ctime);
    let exists = e.transcript_path.is_empty() || Path::new(&e.transcript_path).exists();
    classify(e, t, alive, exists, max_age_days)
}

/// Records of format version 0 (written by a DPI-unaware process) hold window rectangles in
/// DPI-virtualized units; scale them to physical pixels at `dpi` (96 = 100 %).
pub fn scale_placement(p: &Placement, dpi: u32) -> Placement {
    let f = |v: i32| ((v as i64 * dpi as i64 + 48) / 96) as i32;
    Placement { show: p.show, rect: [f(p.rect[0]), f(p.rect[1]), f(p.rect[2]), f(p.rect[3])] }
}

pub fn pane_key(wt_session: &str, claude_pid: u32) -> String {
    let k = wt_session.trim().trim_matches(|c| c == '{' || c == '}').to_lowercase();
    if k.is_empty() || !k.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        format!("nowt-{claude_pid}")
    } else {
        k
    }
}

pub fn valid_key(k: &str) -> bool {
    !k.is_empty() && k.len() <= 64 && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn entry_path(key: &str) -> PathBuf {
    config::panes_dir().join(format!("{key}.json"))
}

pub fn read_entry(path: &Path) -> Option<Entry> {
    let b = fs::read(path).ok()?;
    serde_json::from_slice::<Entry>(&b).ok()
}

pub fn load(key: &str) -> Option<Entry> {
    if !valid_key(key) {
        return None;
    }
    read_entry(&entry_path(key))
}

pub fn save(e: &Entry) -> std::io::Result<()> {
    let mut e = e.clone();
    e.version = 1;
    let data = serde_json::to_vec_pretty(&e).unwrap_or_default();
    write_atomic(&entry_path(&e.key), &data)
}

pub fn all() -> Vec<Entry> {
    let mut out = Vec::new();
    if let Ok(rd) = fs::read_dir(config::panes_dir()) {
        for f in rd.flatten() {
            let p = f.path();
            if p.extension().map(|x| x == "json").unwrap_or(false) {
                if let Some(e) = read_entry(&p) {
                    if valid_key(&e.key) {
                        out.push(e);
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.pane_started.total_cmp(&b.pane_started));
    out
}

/// Group entries by their old window (one new window per old one), tabs in the old opening order,
/// windows in the order they were first used.
pub fn group_by_window(entries: Vec<Entry>) -> Vec<Vec<Entry>> {
    let mut groups: Vec<Vec<Entry>> = Vec::new();
    for e in entries {
        match groups.iter_mut().find(|g| g[0].hwnd == e.hwnd) {
            Some(g) => g.push(e),
            None => groups.push(vec![e]),
        }
    }
    for g in groups.iter_mut() {
        g.sort_by(|a, b| a.pane_started.total_cmp(&b.pane_started));
    }
    groups.sort_by(|a, b| a[0].pane_started.total_cmp(&b[0].pane_started));
    groups
}

/// Remove closed / dead records after a while so the folder does not grow forever.
pub fn cleanup(max_age_days: f64) {
    let t = now();
    if let Ok(rd) = fs::read_dir(config::panes_dir()) {
        for f in rd.flatten() {
            let p = f.path();
            let Some(e) = read_entry(&p) else { continue };
            let st = state_of(&e, t, max_age_days);
            let stale = matches!(st, State::Closed | State::TooOld | State::Empty | State::NoWindow);
            if stale && t - e.updated_at > 7.0 * 86400.0 {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if let Ok(rd) = fs::read_dir(config::claimed_dir()) {
        for f in rd.flatten() {
            let old = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|m| m.elapsed().ok())
                .map(|d| d.as_secs_f64() > 14.0 * 86400.0)
                .unwrap_or(false);
            if old {
                let _ = fs::remove_file(f.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base(t: f64) -> Entry {
        Entry {
            key: "k".into(),
            wt_session: "w".into(),
            hwnd: Some(1),
            claude_pid: 1,
            updated_at: t,
            ..Default::default()
        }
    }

    #[test]
    fn states() {
        let t = 1_000_000.0;
        let e = base(t);
        assert_eq!(classify(&e, t, false, true, 3.0), State::Orphan);
        assert_eq!(classify(&e, t, true, true, 3.0), State::Running);
        assert_eq!(classify(&Entry { closed: true, ..e.clone() }, t, true, true, 3.0), State::Closed);
        assert_eq!(classify(&Entry { hwnd: None, ..e.clone() }, t, false, true, 3.0), State::NoWindow);
        assert_eq!(classify(&Entry { wt_session: "".into(), ..e.clone() }, t, false, true, 3.0), State::NoWindow);
        let with_tr = Entry { transcript_path: "x.jsonl".into(), ..e.clone() };
        assert_eq!(classify(&with_tr, t, false, false, 3.0), State::Empty);
        assert_eq!(classify(&with_tr, t, false, true, 3.0), State::Orphan);
        assert_eq!(classify(&Entry { updated_at: t - 4.0 * 86400.0, ..e.clone() }, t, false, true, 3.0), State::TooOld);
        assert_eq!(classify(&Entry { updated_at: t - 4.0 * 86400.0, ..e.clone() }, t, false, true, 5.0), State::Orphan);
        assert_eq!(classify(&Entry { restoring_at: t - 5.0, ..e.clone() }, t, false, true, 3.0), State::Restoring);
        assert_eq!(classify(&Entry { restoring_at: t - 500.0, ..e }, t, false, true, 3.0), State::Orphan);
    }

    #[test]
    fn dpi_scaling() {
        let p = Placement { show: 1, rect: [794, 70, 1993, 686] };
        assert_eq!(scale_placement(&p, 120).rect, [993, 88, 2491, 858]);
        assert_eq!(scale_placement(&p, 96), p, "100 % changes nothing");
    }

    #[test]
    fn keys() {
        assert_eq!(pane_key("{3F2504E0-4F89-11D3-9A0C-0305E82C3301}", 5), "3f2504e0-4f89-11d3-9a0c-0305e82c3301");
        assert_eq!(pane_key("", 42), "nowt-42");
        assert_eq!(pane_key("..\\evil", 42), "nowt-42", "path characters never reach a file name");
        assert!(valid_key("3f2504e0-4f89"));
        assert!(!valid_key("../x"));
        assert!(!valid_key(""));
    }

    #[test]
    fn grouping_and_order() {
        let mk = |k: &str, h: i64, s: f64| Entry { key: k.into(), hwnd: Some(h), pane_started: s, ..Default::default() };
        let g = group_by_window(vec![mk("a", 1, 3.0), mk("b", 2, 1.0), mk("c", 1, 2.0)]);
        let keys: Vec<Vec<&str>> = g.iter().map(|x| x.iter().map(|e| e.key.as_str()).collect()).collect();
        assert_eq!(keys, vec![vec!["b"], vec!["c", "a"]]);
    }

    #[test]
    fn reads_prototype_records() {
        // records written by the earlier Python prototype (no version / launcher / shell fields)
        let j = r#"{"key":"3f25","wt_session":"3f25","session_id":"s","transcript_path":"","cwd":"C:\\W",
            "config_dir":"","args":["--dangerously-skip-permissions"],"claude_pid":4242,
            "claude_ctime":134421400000000000,"hwnd":65538,"placement":{"show":1,"rect":[794,70,1993,686]},
            "window_title":"t","pane_started":1797675228.8,"updated_at":1797675711.9,"source":"startup",
            "registered_by":"hook","closed":false,"claimed_at":1.0}"#;
        let e: Entry = serde_json::from_str(j).unwrap();
        assert_eq!(e.claude_ctime, Some(134421400000000000));
        assert_eq!(e.placement.unwrap().rect, [794, 70, 1993, 686]);
        assert!(e.launcher.is_empty() && e.shell.is_empty());
    }
}
