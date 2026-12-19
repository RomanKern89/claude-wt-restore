//! `claude-wt-restore hook`: called by Claude Code (SessionStart / UserPromptSubmit / Stop / SessionEnd)
//! with the event JSON on stdin. Records which session runs in which Windows Terminal pane and window.
//! Must be fast and must never fail in a way that disturbs Claude: every error is only logged.

use serde_json::Value;
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

use crate::args;
use crate::config::{self, log, now};
use crate::entry::{self, Entry};
use crate::win::{self, ProcInfo};

/// Exit reasons that mean "the user closed Claude on purpose" -> do not restore.
const CLEAN_REASONS: &[&str] = &["prompt_input_exit", "logout"];

pub fn run() -> i32 {
    let mut raw = Vec::new();
    let _ = std::io::stdin().take(4 << 20).read_to_end(&mut raw);
    if let Err(e) = handle(&raw) {
        log(&format!("hook error: {e}"));
    }
    0
}

fn s<'a>(v: &'a Value, k: &str) -> &'a str {
    v.get(k).and_then(|x| x.as_str()).unwrap_or("")
}

fn handle(raw: &[u8]) -> Result<(), String> {
    let data: Value = if raw.iter().all(|b| b.is_ascii_whitespace()) {
        Value::Object(Default::default())
    } else {
        serde_json::from_slice(raw).map_err(|e| format!("bad json: {e}"))?
    };
    // events of sub-agents / teammates carry agent_id: the pane belongs to the main session
    if data.get("agent_id").map(|v| !v.is_null()).unwrap_or(false) {
        return Ok(());
    }
    let ev = s(&data, "hook_event_name");
    win::set_dpi_aware();
    let table = win::process_table();
    let Some(claude_pid) = find_claude(std::process::id(), &table) else {
        log(&format!("{ev}: no Claude process among the ancestors"));
        return Ok(());
    };
    let wt = std::env::var("WT_SESSION").unwrap_or_default();
    let sid = s(&data, "session_id");
    if sid.is_empty() {
        return Ok(());
    }
    let cwd = match s(&data, "cwd") {
        "" => std::env::current_dir().map(|p| p.display().to_string()).unwrap_or_default(),
        c => c.to_string(),
    };
    let transcript = s(&data, "transcript_path");
    match ev {
        "SessionStart" => {
            register(sid, &cwd, transcript, claude_pid, s(&data, "source"), &wt, &table, "hook");
        }
        "Stop" | "UserPromptSubmit" => {
            let found = candidates(&wt, claude_pid);
            match found.iter().find(|e| e.session_id == sid) {
                Some(e) => touch(e.clone(), claude_pid, &wt),
                None if found.is_empty() && ev == "UserPromptSubmit" && looks_like_main_transcript(transcript) => {
                    // installed while this session was already running: register it now
                    register(sid, &cwd, transcript, claude_pid, "late", &wt, &table, "late");
                }
                None => {}
            }
        }
        "SessionEnd" => end(sid, s(&data, "reason"), claude_pid, &wt),
        _ => {}
    }
    Ok(())
}

/// Records this Claude process may own: the tab's key and, for a Claude outside a terminal window
/// that still inherited WT_SESSION, its per-process key.
fn candidates(wt: &str, claude_pid: u32) -> Vec<Entry> {
    let mut keys = vec![entry::pane_key(wt, claude_pid)];
    let own = entry::pane_key("", claude_pid);
    if !keys.contains(&own) {
        keys.push(own);
    }
    keys.iter().filter_map(|k| entry::load(k)).collect()
}

/// `.../projects/<project>/<session>.jsonl` is a main-session transcript; sub-agent ones live deeper.
fn looks_like_main_transcript(p: &str) -> bool {
    let p = Path::new(p);
    p.extension().map(|x| x == "jsonl").unwrap_or(false)
        && p.parent().and_then(|d| d.parent()).and_then(|d| d.file_name()).map(|n| n == "projects").unwrap_or(false)
}

/// Nearest ancestor of `start` that is Claude Code.
pub fn find_claude(start: u32, table: &HashMap<u32, ProcInfo>) -> Option<u32> {
    let mut pid = table.get(&start)?.ppid;
    let mut seen = std::collections::HashSet::new();
    while pid != 0 && seen.insert(pid) {
        let p = table.get(&pid)?;
        let cmd = if p.exe == "node.exe" || p.exe == "bun.exe" { win::proc_cmdline(pid).unwrap_or_default() } else { String::new() };
        if args::is_claude(&p.exe, &cmd) {
            return Some(pid);
        }
        pid = p.ppid;
    }
    None
}

/// The interactive shell the user started Claude from (skipping npm's claude.cmd shim and this tool).
fn find_shell(claude_pid: u32, table: &HashMap<u32, ProcInfo>) -> (String, String) {
    if let Ok(v) = std::env::var("CLAUDE_WT_RESTORE_SHELL") {
        if let Some((k, p)) = v.split_once('|') {
            return (k.to_string(), p.to_string());
        }
    }
    let mut pid = table.get(&claude_pid).map(|p| p.ppid).unwrap_or(0);
    for _ in 0..6 {
        let Some(p) = table.get(&pid) else { break };
        if p.exe == config::EXE_NAME {
            pid = p.ppid;
            continue;
        }
        if p.exe == "cmd.exe" && win::proc_cmdline(pid).map(|c| c.to_ascii_lowercase().contains("claude")).unwrap_or(false) {
            pid = p.ppid;
            continue;
        }
        if let Some(kind) = args::shell_kind(&p.exe) {
            return (kind.to_string(), win::proc_image(pid).unwrap_or_default());
        }
        break;
    }
    (String::new(), String::new())
}

#[allow(clippy::too_many_arguments)]
pub fn register(
    sid: &str,
    cwd: &str,
    transcript: &str,
    claude_pid: u32,
    source: &str,
    wt: &str,
    table: &HashMap<u32, ProcInfo>,
    why: &str,
) -> Option<Entry> {
    let cmdline = win::proc_cmdline(claude_pid).unwrap_or_default();
    let image = win::proc_image(claude_pid).unwrap_or_default();
    let argv = win::split_cmdline(&cmdline);
    let (launcher, flags) = args::split_launcher(&image, &argv);
    let Some(kept) = args::keep_args(&flags) else {
        log(&format!("skip headless pid={claude_pid}"));
        return None;
    };
    let ctime = win::proc_ctime(claude_pid);
    let hwnd = if wt.is_empty() { None } else { win::wt_window_of(claude_pid) };
    // WT_SESSION is inherited by everything started from a tab (VS Code, `start cmd`, ...): a Claude
    // that does not live in a Windows Terminal window gets its own key and never takes over the tab's
    let key = if hwnd.is_some() { entry::pane_key(wt, claude_pid) } else { entry::pane_key("", claude_pid) };
    let old = entry::load(&key);
    if let Some(o) = &old {
        if source == "startup" && o.claude_pid == claude_pid && o.claude_ctime == ctime && o.session_id != sid && !o.closed {
            // a second "startup" inside the same claude process = sub-agent / teammate, not the pane owner
            log(&format!("skip nested startup sid={sid} pane={key} owner={}", o.session_id));
            return None;
        }
        if !o.closed && o.claude_pid != claude_pid && win::proc_alive(o.claude_pid, o.claude_ctime) {
            // another Claude still owns this tab (for example `claude` started inside Claude)
            log(&format!("skip: pane {key} owned by live pid={} (this pid={claude_pid})", o.claude_pid));
            return None;
        }
    }
    let (shell, shell_path) = find_shell(claude_pid, table);
    let pane_started = old
        .as_ref()
        .map(|o| o.pane_started)
        .filter(|v| *v > 0.0)
        .or_else(|| std::env::var("CLAUDE_WT_RESTORE_PANE_STARTED").ok().and_then(|v| v.parse::<f64>().ok()))
        .unwrap_or_else(now);
    let e = Entry {
        version: 1,
        key: key.clone(),
        wt_session: wt.to_string(),
        session_id: sid.to_string(),
        transcript_path: transcript.to_string(),
        cwd: cwd.to_string(),
        config_dir: std::env::var("CLAUDE_CONFIG_DIR").unwrap_or_default(),
        args: kept,
        launcher,
        shell,
        shell_path,
        claude_pid,
        claude_ctime: ctime,
        hwnd,
        placement: hwnd.and_then(win::get_placement),
        window_title: hwnd.map(win::window_title).unwrap_or_default(),
        pane_started,
        updated_at: now(),
        source: source.to_string(),
        registered_by: why.to_string(),
        closed: false,
        closed_reason: String::new(),
        restoring_at: 0.0,
    };
    if let Err(err) = entry::save(&e) {
        log(&format!("save failed {key}: {err}"));
        return None;
    }
    log(&format!("register {key} sid={sid} pid={claude_pid} hwnd={hwnd:?} src={source} cwd={cwd}"));
    Some(e)
}

fn touch(mut e: Entry, claude_pid: u32, wt: &str) {
    if !wt.is_empty() {
        if let Some(h) = win::wt_window_of(claude_pid) {
            e.hwnd = Some(h); // the tab may have been dragged into another window
            e.placement = win::get_placement(h);
            e.window_title = win::window_title(h);
        }
    }
    e.updated_at = now();
    let _ = entry::save(&e);
}

fn end(sid: &str, reason: &str, claude_pid: u32, wt: &str) {
    let Some(mut e) = candidates(wt, claude_pid).into_iter().find(|e| e.session_id == sid) else {
        log(&format!("end sid={sid} reason={reason} pane={} known=false", entry::pane_key(wt, claude_pid)));
        return;
    };
    log(&format!("end sid={sid} reason={reason} pane={} known=true", e.key));
    if CLEAN_REASONS.contains(&reason) {
        e.closed = true;
        e.closed_reason = reason.to_string();
    } else if e.hwnd.is_some() {
        // the window is being closed: remember its very last position if it is still there
        if let Some(h) = win::wt_window_of(claude_pid) {
            e.hwnd = Some(h);
            e.placement = win::get_placement(h).or(e.placement);
        }
    }
    e.updated_at = now();
    let _ = entry::save(&e);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_transcript_detection() {
        assert!(looks_like_main_transcript(r"C:\u\.claude\projects\C--W\0a1b.jsonl"));
        assert!(!looks_like_main_transcript(r"C:\u\.claude\projects\C--W\0a1b\subagents\agent-1.jsonl"));
        assert!(!looks_like_main_transcript(""));
    }

    #[test]
    fn ancestor_search() {
        let mut t = HashMap::new();
        let p = |pp: u32, exe: &str| ProcInfo { ppid: pp, exe: exe.to_string() };
        t.insert(10, p(9, "claude-wt-restore.exe"));
        t.insert(9, p(8, "bash.exe"));
        t.insert(8, p(7, "claude.exe"));
        t.insert(7, p(1, "powershell.exe"));
        assert_eq!(find_claude(10, &t), Some(8));
        // negative control: no claude in the chain
        t.insert(8, p(7, "python.exe"));
        assert_eq!(find_claude(10, &t), None);
        // a loop in the table must terminate
        t.insert(7, p(9, "x.exe"));
        assert_eq!(find_claude(10, &t), None);
    }
}
