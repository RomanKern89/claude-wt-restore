//! install / uninstall: copy the binaries, merge hooks into Claude Code settings, add a marked block
//! to the PowerShell profiles (and optionally ~/.bashrc), optionally restore at Windows sign-in.
//! Everything is idempotent; every file that is changed is backed up first.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};

use crate::config::{self, file_stamp, log, write_atomic, Config, APP, EXE_NAME, LOGON_EXE_NAME, VERSION};
use crate::i18n::t;
use crate::win;

pub const HOOK_EVENTS: &[&str] = &["SessionStart", "UserPromptSubmit", "Stop", "SessionEnd"];
pub const BLOCK_BEGIN: &str = "# >>> claude-wt-restore >>>";
pub const BLOCK_END: &str = "# <<< claude-wt-restore <<<";
const MARKER: &str = "claude-wt-restore.exe";

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
#[serde(default)]
pub struct Manifest {
    pub version: String,
    pub exe: String,
    pub logon_exe: String,
    pub config_dirs: Vec<String>,
    pub profiles: Vec<String>,
    pub bashrc: String,
    pub at_logon: bool,
    pub installed_at: String,
}

impl Manifest {
    pub fn load() -> Option<Manifest> {
        serde_json::from_slice(&fs::read(config::manifest_path()).ok()?).ok()
    }
}

// ------------------------------------------------------------------ settings.json

pub fn hook_command(exe: &str) -> String {
    // forward slashes: Claude Code runs hook commands through Git Bash when it is installed
    format!("\"{}\" hook", exe.replace('\\', "/"))
}

fn is_ours(hook: &Value) -> bool {
    hook.get("command").and_then(|c| c.as_str()).map(|c| c.to_ascii_lowercase().contains(MARKER)).unwrap_or(false)
}

/// Remove our hooks from a settings object. Returns true if something changed.
pub fn remove_hooks(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(|h| h.as_object_mut()) else { return false };
    let mut changed = false;
    let events: Vec<String> = hooks.keys().cloned().collect();
    for ev in events {
        let Some(groups) = hooks.get_mut(&ev).and_then(|g| g.as_array_mut()) else { continue };
        let mut emptied = vec![false; groups.len()];
        for (i, g) in groups.iter_mut().enumerate() {
            if let Some(list) = g.get_mut("hooks").and_then(|l| l.as_array_mut()) {
                let before = list.len();
                list.retain(|h| !is_ours(h));
                if list.len() != before {
                    changed = true;
                    emptied[i] = list.is_empty();
                }
            }
        }
        // drop only the groups that became empty because our hook left them; foreign empty ones stay
        if emptied.iter().any(|e| *e) {
            let mut i = 0;
            groups.retain(|_| {
                let keep = !emptied[i];
                i += 1;
                keep
            });
            if groups.is_empty() {
                hooks.remove(&ev);
            }
        }
    }
    if changed && hooks.is_empty() {
        settings.as_object_mut().map(|o| o.remove("hooks"));
    }
    changed
}

/// Make sure exactly our current hooks are present (old paths are replaced). Other hooks are untouched.
pub fn merge_hooks(settings: &mut Value, exe: &str) -> Result<(), String> {
    if !settings.is_object() {
        return Err("settings.json is not a JSON object".into());
    }
    remove_hooks(settings);
    let obj = settings.as_object_mut().unwrap();
    let hooks = obj.entry("hooks").or_insert_with(|| json!({}));
    let hooks = hooks.as_object_mut().ok_or("\"hooks\" is not an object")?;
    for ev in HOOK_EVENTS {
        let groups = hooks.entry(ev.to_string()).or_insert_with(|| json!([]));
        let groups = groups.as_array_mut().ok_or_else(|| format!("\"hooks.{ev}\" is not an array"))?;
        groups.push(json!({"hooks": [{"type": "command", "command": hook_command(exe), "timeout": 10}]}));
    }
    Ok(())
}

pub fn count_our_hooks(settings: &Value) -> (usize, Vec<String>) {
    let mut n = 0;
    let mut cmds = Vec::new();
    if let Some(hooks) = settings.get("hooks").and_then(|h| h.as_object()) {
        for ev in HOOK_EVENTS {
            for g in hooks.get(*ev).and_then(|g| g.as_array()).into_iter().flatten() {
                for h in g.get("hooks").and_then(|l| l.as_array()).into_iter().flatten() {
                    if is_ours(h) {
                        n += 1;
                        cmds.push(h.get("command").and_then(|c| c.as_str()).unwrap_or("").to_string());
                    }
                }
            }
        }
    }
    (n, cmds)
}

/// Text helpers that keep the file's line endings and trailing newline.
fn uses_crlf(s: &str) -> bool {
    s.contains("\r\n")
}

fn with_eol(s: &str, crlf: bool) -> String {
    let lf = s.replace("\r\n", "\n");
    if crlf {
        lf.replace('\n', "\r\n")
    } else {
        lf
    }
}

fn backup(path: &Path) -> std::io::Result<PathBuf> {
    let b = PathBuf::from(format!("{}.cwr-backup-{}", path.display(), file_stamp()));
    fs::copy(path, &b)?;
    Ok(b)
}

#[derive(Debug, PartialEq, Eq)]
pub enum Change {
    Updated,
    Unchanged,
}

/// Apply `f` to a JSON settings file; write (with backup) only when the content really changes.
pub fn edit_settings(path: &Path, f: impl FnOnce(&mut Value) -> Result<(), String>) -> Result<Change, String> {
    let original = match fs::read(path) {
        Ok(b) => Some(String::from_utf8(b).map_err(|_| format!("{}: not UTF-8", path.display()))?),
        Err(_) => None,
    };
    let text = original.clone().unwrap_or_else(|| "{}".into());
    let bom = text.starts_with('\u{feff}');
    let body = text.trim_start_matches('\u{feff}');
    let mut v: Value = if body.trim().is_empty() {
        json!({})
    } else {
        serde_json::from_str(body).map_err(|e| format!("{}: invalid JSON ({e}); not changed", path.display()))?
    };
    let before = v.clone();
    f(&mut v)?;
    if v == before && original.is_some() {
        return Ok(Change::Unchanged);
    }
    let mut out = serde_json::to_string_pretty(&v).map_err(|e| e.to_string())?;
    if original.as_ref().map(|o| o.ends_with('\n')).unwrap_or(true) {
        out.push('\n');
    }
    let mut out = with_eol(&out, original.as_deref().map(uses_crlf).unwrap_or(false));
    if bom {
        out.insert(0, '\u{feff}');
    }
    if original.is_some() {
        backup(path).map_err(|e| format!("{}: backup failed: {e}", path.display()))?;
    }
    write_atomic(path, out.as_bytes()).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Change::Updated)
}

// ------------------------------------------------------------------ profile blocks

/// PowerShell string literal for a path. Windows PowerShell 5.1 reads a profile without BOM in the
/// ANSI code page, so non-ASCII characters are emitted as char codes and the block stays pure ASCII.
pub fn ps_literal(s: &str) -> String {
    if s.is_ascii() {
        format!("'{}'", s.replace('\'', "''"))
    } else {
        let codes: Vec<String> = s.encode_utf16().map(|c| format!("0x{c:04x}")).collect();
        format!("([string]::new([char[]]@({})))", codes.join(","))
    }
}

pub fn powershell_block(exe: &str) -> String {
    format!(
        r#"{BLOCK_BEGIN}
# Managed by {APP} ({url}). Reinstall replaces this block,
# "{APP} uninstall" removes it. Restores Claude Code sessions after Windows Terminal was closed.
$global:ClaudeWtRestoreExe = {lit}
if (Test-Path -LiteralPath $global:ClaudeWtRestoreExe) {{
    function global:claude-restore  {{ & $global:ClaudeWtRestoreExe restore @args }}
    function global:claude-sessions {{ & $global:ClaudeWtRestoreExe list @args }}
    function global:claude-forget   {{ & $global:ClaudeWtRestoreExe forget @args }}
    # Offer a restore only in a plain interactive tab: no -Command / -File (scripts, restored tabs,
    # tools that start PowerShell) and not in the shell a restored tab opens after Claude exits.
    $cwrArgs = @([Environment]::GetCommandLineArgs() | Select-Object -Skip 1 | Where-Object {{ $_ -notmatch '^-nol' }})
    if ($env:WT_SESSION -and -not $env:CLAUDE_WT_RESTORE_CHILD -and $cwrArgs.Count -eq 0) {{
        try {{ & $global:ClaudeWtRestoreExe auto }} catch {{ }}
    }}
    Remove-Variable cwrArgs -ErrorAction SilentlyContinue
}}
{BLOCK_END}
"#,
        url = config::REPO_URL,
        lit = ps_literal(exe)
    )
}

/// `C:\a b\x.exe` -> `/c/a b/x.exe` (Git Bash path)
pub fn to_bash_path(p: &str) -> String {
    let p = p.replace('\\', "/");
    let b = p.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        format!("/{}{}", (b[0] as char).to_ascii_lowercase(), &p[2..])
    } else {
        p
    }
}

pub fn bash_block(exe: &str) -> String {
    let p = to_bash_path(exe).replace('\'', r"'\''");
    format!(
        r#"{BLOCK_BEGIN}
# Managed by {APP} ({url}); "{APP} uninstall" removes this block.
CLAUDE_WT_RESTORE_EXE='{p}'
if [ -x "$CLAUDE_WT_RESTORE_EXE" ]; then
  claude-restore()  {{ "$CLAUDE_WT_RESTORE_EXE" restore "$@"; }}
  claude-sessions() {{ "$CLAUDE_WT_RESTORE_EXE" list "$@"; }}
  claude-forget()   {{ "$CLAUDE_WT_RESTORE_EXE" forget "$@"; }}
  case $- in *i*)
    if [ -n "$WT_SESSION" ] && [ -z "$CLAUDE_WT_RESTORE_CHILD" ]; then "$CLAUDE_WT_RESTORE_EXE" auto; fi ;;
  esac
fi
{BLOCK_END}
"#,
        url = config::REPO_URL
    )
}

/// Remove our block (if any) from a text. Lines outside the markers are kept byte for byte.
pub fn remove_block(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let l = line.trim_end_matches(['\r', '\n']);
        if !inside && l.trim() == BLOCK_BEGIN {
            inside = true;
            // drop the one empty separator line that upsert_block put before the block
            if out.ends_with("\r\n\r\n") {
                out.truncate(out.len() - 2);
            } else if out.ends_with("\n\n") {
                out.truncate(out.len() - 1);
            }
            continue;
        }
        if inside {
            if l.trim() == BLOCK_END {
                inside = false;
            }
            continue;
        }
        out.push_str(line);
    }
    if inside {
        // unterminated block: refuse to guess, keep the text as it was
        return text.to_string();
    }
    out
}

/// Replace our block or append it at the end (separated by an empty line).
pub fn upsert_block(text: &str, block: &str) -> String {
    let crlf = uses_crlf(text);
    let mut base = remove_block(text);
    while base.ends_with("\n\n") || base.ends_with("\r\n\r\n") {
        base.truncate(base.len() - if base.ends_with("\r\n") { 2 } else { 1 });
    }
    let mut out = base;
    if !out.is_empty() {
        if !out.ends_with('\n') {
            out.push_str(if crlf { "\r\n" } else { "\n" });
        }
        out.push_str(if crlf { "\r\n" } else { "\n" });
    }
    out.push_str(&with_eol(block, crlf));
    out
}

pub fn has_block(text: &str) -> bool {
    text.lines().any(|l| l.trim() == BLOCK_BEGIN)
}

/// Text encodings a profile may have. Windows PowerShell 5.1 writes UTF-16 with `>` / `Out-File`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TextEnc {
    /// UTF-8 or the ANSI code page: handled as bytes, so nothing but our ASCII block changes
    Bytes { bom: bool },
    Utf16Le,
    Utf16Be,
}

/// Decode a text file into a string of the same "units" (bytes or UTF-16 code points).
pub fn decode_text(raw: &[u8]) -> Result<(TextEnc, String), String> {
    if raw.starts_with(&[0xFF, 0xFE]) || raw.starts_with(&[0xFE, 0xFF]) {
        let le = raw[0] == 0xFF;
        let body = &raw[2..];
        if body.len() % 2 != 0 {
            return Err("odd length UTF-16 file".into());
        }
        let units: Vec<u16> = body
            .chunks(2)
            .map(|c| if le { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect();
        let text = String::from_utf16(&units).map_err(|_| "invalid UTF-16".to_string())?;
        return Ok((if le { TextEnc::Utf16Le } else { TextEnc::Utf16Be }, text));
    }
    if raw.contains(&0) {
        return Err("contains NUL bytes (UTF-16 without a byte order mark?)".into());
    }
    let (bom, body) = if raw.starts_with(&[0xEF, 0xBB, 0xBF]) { (true, &raw[3..]) } else { (false, raw) };
    // a profile may be in the ANSI code page; our block is pure ASCII, so work on bytes losslessly
    Ok((TextEnc::Bytes { bom }, body.iter().map(|&b| b as char).collect()))
}

pub fn encode_text(enc: TextEnc, text: &str) -> Vec<u8> {
    match enc {
        TextEnc::Bytes { bom } => {
            let mut v: Vec<u8> = if bom { vec![0xEF, 0xBB, 0xBF] } else { Vec::new() };
            v.extend(text.chars().map(|c| c as u32 as u8));
            v
        }
        TextEnc::Utf16Le => {
            let mut v = vec![0xFF, 0xFE];
            text.encode_utf16().for_each(|u| v.extend(u.to_le_bytes()));
            v
        }
        TextEnc::Utf16Be => {
            let mut v = vec![0xFE, 0xFF];
            text.encode_utf16().for_each(|u| v.extend(u.to_be_bytes()));
            v
        }
    }
}

/// Text of a file for searching our markers, whatever its encoding.
pub fn read_text_any(path: &Path) -> String {
    fs::read(path).ok().and_then(|b| decode_text(&b).ok()).map(|(_, t)| t).unwrap_or_default()
}

/// Write `block` (Some) or remove it (None) in a text file, keeping encoding, BOM and line endings.
pub fn edit_text_block(path: &Path, block: Option<&str>) -> Result<Change, String> {
    let raw = fs::read(path).ok();
    if raw.is_none() && block.is_none() {
        return Ok(Change::Unchanged);
    }
    let raw = raw.unwrap_or_default();
    let (enc, text) = decode_text(&raw).map_err(|e| format!("{}: {e}; not changed", path.display()))?;
    let new = match block {
        Some(b) => upsert_block(&text, b),
        None => remove_block(&text),
    };
    if new == text && path.exists() {
        return Ok(Change::Unchanged);
    }
    let bytes = encode_text(enc, &new);
    if path.exists() {
        backup(path).map_err(|e| format!("{}: backup failed: {e}", path.display()))?;
    }
    write_atomic(path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(Change::Updated)
}

// ------------------------------------------------------------------ discovery

/// Claude Code configuration folders: ~/.claude, $CLAUDE_CONFIG_DIR, every ~/.claude* folder that has
/// settings.json or .credentials.json, plus explicit ones.
pub fn find_config_dirs(extra: &[String], auto: bool) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = Vec::new();
    let home = config::user_home();
    let mut push = |p: PathBuf| {
        let key = p.display().to_string().to_ascii_lowercase();
        if !v.iter().any(|x| x.display().to_string().to_ascii_lowercase() == key) {
            v.push(p);
        }
    };
    if auto {
        push(home.join(".claude"));
        if let Some(d) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
            push(PathBuf::from(d));
        }
        if let Ok(rd) = fs::read_dir(&home) {
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                let p = f.path();
                if name.starts_with(".claude") && p.is_dir() && (p.join("settings.json").exists() || p.join(".credentials.json").exists()) {
                    push(p);
                }
            }
        }
    }
    for e in extra {
        push(PathBuf::from(e));
    }
    v
}

pub fn pwsh_installed() -> bool {
    crate::restore::which("pwsh.exe").is_some()
        || std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("PowerShell").join("7").join("pwsh.exe").exists()).unwrap_or(false)
}

/// Current-user, all-hosts profiles: Windows PowerShell 5.1 always, PowerShell 7 if present.
pub fn default_profiles() -> Vec<PathBuf> {
    let Some(docs) = win::documents_dir() else { return Vec::new() };
    let mut v = vec![docs.join("WindowsPowerShell").join("profile.ps1")];
    let ps7 = docs.join("PowerShell");
    if pwsh_installed() || ps7.is_dir() {
        v.push(ps7.join("profile.ps1"));
    }
    v
}

// ------------------------------------------------------------------ install / uninstall

#[derive(Default, Debug)]
pub struct InstallOpts {
    pub config_dirs: Vec<String>,
    pub no_auto_detect: bool,
    pub profiles: Vec<String>,
    pub no_profile: bool,
    pub bash: bool,
    pub bashrc: Option<String>,
    pub at_logon: bool,
    pub no_at_logon: bool,
    pub import: Vec<String>,
    pub no_copy: bool,
    pub quiet: bool,
}

pub fn parse_install(argv: &[String]) -> Result<InstallOpts, String> {
    let mut o = InstallOpts::default();
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].as_str();
        let mut val = || -> Result<String, String> {
            i += 1;
            argv.get(i).cloned().ok_or_else(|| format!("{a} needs a value"))
        };
        match a {
            "--config-dir" => o.config_dirs.push(val()?),
            "--no-auto-detect" => o.no_auto_detect = true,
            "--profile" => o.profiles.push(val()?),
            "--no-profile" => o.no_profile = true,
            "--bash" => o.bash = true,
            "--bashrc" => {
                o.bash = true;
                o.bashrc = Some(val()?)
            }
            "--at-logon" => o.at_logon = true,
            "--no-at-logon" => o.no_at_logon = true,
            "--import" => o.import.push(val()?),
            "--no-copy" => o.no_copy = true,
            "--quiet" => o.quiet = true,
            _ => return Err(format!("unknown option: {a}")),
        }
        i += 1;
    }
    Ok(o)
}

fn same_file(a: &Path, b: &Path) -> bool {
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

/// Copy `src` over `dst`, moving a locked old copy aside (a running hook keeps the file open).
fn place_binary(src: &Path, dst: &Path) -> Result<(), String> {
    if same_file(src, dst) {
        return Ok(());
    }
    if dst.exists() && fs::copy(src, dst).is_ok() {
        return Ok(());
    }
    if dst.exists() {
        let aside = dst.with_extension(format!("old-{}", file_stamp()));
        fs::rename(dst, &aside).map_err(|e| format!("{}: {e}", dst.display()))?;
    }
    fs::copy(src, dst).map(|_| ()).map_err(|e| format!("{}: {e}", dst.display()))
}

fn clean_old_binaries(bin: &Path) {
    if let Ok(rd) = fs::read_dir(bin) {
        for f in rd.flatten() {
            if f.file_name().to_string_lossy().contains(".old-") {
                let _ = fs::remove_file(f.path());
            }
        }
    }
}

fn state_word(c: &Change) -> String {
    match c {
        Change::Updated => t("changed", &[]),
        Change::Unchanged => t("unchanged", &[]),
    }
}

pub fn install(o: &InstallOpts) -> Result<(), String> {
    config::set_quiet(o.quiet);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let bin = config::bin_dir();
    fs::create_dir_all(config::panes_dir()).map_err(|e| e.to_string())?;
    let exe = if o.no_copy { me.clone() } else { bin.join(EXE_NAME) };
    let logon_exe = exe.with_file_name(LOGON_EXE_NAME);
    if o.no_copy {
        // installed in place (for example by the MSI): a copy left by an earlier script install is no longer used
        let same = fs::canonicalize(&bin).ok().zip(me.parent().and_then(|p| fs::canonicalize(p).ok())).map(|(a, b)| a == b);
        if bin.exists() && same == Some(false) {
            let gone = fs::remove_dir_all(&bin).is_ok();
            log(&format!("install --no-copy: old copy {} removed={gone}", bin.display()));
        }
    } else {
        fs::create_dir_all(&bin).map_err(|e| format!("{}: {e}", bin.display()))?;
        clean_old_binaries(&bin);
        place_binary(&me, &exe)?;
        let logon_src = me.with_file_name(LOGON_EXE_NAME);
        if logon_src.exists() {
            place_binary(&logon_src, &logon_exe)?;
        }
    }
    if !config::config_path().exists() {
        Config::default().save().map_err(|e| e.to_string())?;
    }
    let exe_s = exe.display().to_string();
    crate::say!("{}", t("installed", &[("app", APP), ("ver", VERSION), ("dir", &exe.parent().unwrap_or(&bin).display().to_string())]));

    let mut m = Manifest::load().unwrap_or_default();
    // hooks
    let dirs = find_config_dirs(&o.config_dirs, !o.no_auto_detect);
    let mut errors = Vec::new();
    for d in &dirs {
        let _ = fs::create_dir_all(d);
        match edit_settings(&d.join("settings.json"), |v| merge_hooks(v, &exe_s)) {
            Ok(c) => {
                crate::say!("{}", t("hooks_ok", &[("dir", &d.display().to_string()), ("state", &state_word(&c))]));
                let s = d.display().to_string();
                if !m.config_dirs.contains(&s) {
                    m.config_dirs.push(s);
                }
            }
            Err(e) => errors.push(e),
        }
    }
    // profiles
    if !o.no_profile {
        let profiles: Vec<PathBuf> = if o.profiles.is_empty() { default_profiles() } else { o.profiles.iter().map(PathBuf::from).collect() };
        let block = powershell_block(&exe_s);
        for p in profiles {
            if let Some(dir) = p.parent() {
                let _ = fs::create_dir_all(dir);
            }
            match edit_text_block(&p, Some(&block)) {
                Ok(c) => {
                    crate::say!("{}", t("profile_ok", &[("path", &p.display().to_string()), ("state", &state_word(&c))]));
                    let s = p.display().to_string();
                    if !m.profiles.contains(&s) {
                        m.profiles.push(s);
                    }
                }
                Err(e) => errors.push(e),
            }
        }
    }
    if o.bash {
        let p = o.bashrc.clone().map(PathBuf::from).unwrap_or_else(|| config::user_home().join(".bashrc"));
        match edit_text_block(&p, Some(&bash_block(&exe_s))) {
            Ok(c) => {
                crate::say!("{}", t("profile_ok", &[("path", &p.display().to_string()), ("state", &state_word(&c))]));
                m.bashrc = p.display().to_string();
            }
            Err(e) => errors.push(e),
        }
    }
    // restore at sign-in
    if o.at_logon {
        if logon_exe.exists() {
            if win::reg::set(win::reg::RUN_KEY, &config::run_value_name(), &format!("\"{}\"", logon_exe.display())) {
                m.at_logon = true;
                crate::say!("{}", t("logon_on", &[]));
            } else {
                errors.push("could not write HKCU Run key".into());
            }
        } else {
            errors.push(format!("{} not found next to {}", LOGON_EXE_NAME, exe.display()));
        }
    } else if o.no_at_logon {
        win::reg::delete(win::reg::RUN_KEY, &config::run_value_name());
        m.at_logon = false;
        crate::say!("{}", t("logon_off", &[]));
    } else if m.at_logon {
        crate::say!("{}", t("logon_on", &[]));
    }
    for dir in &o.import {
        crate::restore::cmd_import(dir);
    }
    m.version = VERSION.into();
    m.exe = exe_s.clone();
    m.logon_exe = logon_exe.display().to_string();
    m.installed_at = config::utc_stamp(config::now());
    let data = serde_json::to_vec_pretty(&m).unwrap_or_default();
    write_atomic(&config::manifest_path(), &data).map_err(|e| e.to_string())?;
    log(&format!("install {VERSION} exe={exe_s} dirs={:?} profiles={:?} errors={}", m.config_dirs, m.profiles, errors.len()));
    crate::say!("{}", t("install_next", &[]));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Removes what `install` recorded in its manifest (plus `extra_dirs`). Without a manifest, or with
/// `scan`, it also looks in the places `install` would pick by itself.
pub fn uninstall(purge: bool, extra_dirs: &[String], scan: bool) -> Result<(), String> {
    let manifest = Manifest::load();
    let scan = scan || manifest.is_none();
    let m = manifest.unwrap_or_default();
    let mut errors = Vec::new();
    let mut dirs: Vec<String> = m.config_dirs.clone();
    for d in find_config_dirs(extra_dirs, scan) {
        let s = d.display().to_string();
        if !dirs.iter().any(|x| x.eq_ignore_ascii_case(&s)) {
            dirs.push(s);
        }
    }
    for d in dirs {
        let p = Path::new(&d).join("settings.json");
        if !p.exists() {
            continue;
        }
        let mut changed = false;
        match edit_settings(&p, |v| {
            changed = remove_hooks(v);
            Ok(())
        }) {
            Ok(_) if changed => crate::say!("{}", t("hooks_ok", &[("dir", &d), ("state", &t("removed", &[]))])),
            Ok(_) => {}
            Err(e) => errors.push(e),
        }
    }
    let mut profiles: Vec<String> = m.profiles.clone();
    if !m.bashrc.is_empty() {
        profiles.push(m.bashrc.clone());
    }
    if scan {
        let mut more: Vec<String> = default_profiles().iter().map(|p| p.display().to_string()).collect();
        more.push(config::user_home().join(".bashrc").display().to_string());
        for s in more {
            if !profiles.contains(&s) {
                profiles.push(s);
            }
        }
    }
    for p in profiles {
        let path = Path::new(&p);
        let had = has_block(&read_text_any(path));
        if !had {
            continue;
        }
        match edit_text_block(path, None) {
            Ok(_) => crate::say!("{}", t("profile_ok", &[("path", &p), ("state", &t("removed", &[]))])),
            Err(e) => errors.push(e),
        }
    }
    if win::reg::get(win::reg::RUN_KEY, &config::run_value_name()).is_some() {
        win::reg::delete(win::reg::RUN_KEY, &config::run_value_name());
        crate::say!("{}", t("logon_off", &[]));
    }
    let _ = fs::remove_file(config::manifest_path());
    log(&format!("uninstall purge={purge} errors={}", errors.len()));
    if purge {
        let _ = fs::remove_dir_all(config::state_dir());
        let _ = fs::remove_file(config::config_path());
        let _ = fs::remove_file(config::log_path());
        let _ = fs::remove_file(config::home().join("log.1.txt"));
    }
    remove_binaries(purge);
    crate::say!("{}", t("uninstalled", &[("app", APP)]));
    if !purge {
        crate::say!("{}", t("state_kept", &[("dir", &config::home().display().to_string())]));
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

/// Delete the bin folder. A running exe cannot delete itself, so when we run from there a detached
/// `cmd /c` finishes the job two seconds after we exit.
fn remove_binaries(purge: bool) {
    let bin = config::bin_dir();
    let me = std::env::current_exe().ok();
    let inside = me.as_ref().and_then(|m| fs::canonicalize(m).ok()).zip(fs::canonicalize(&bin).ok()).map(|(m, b)| m.starts_with(b)).unwrap_or(false);
    if !inside {
        let _ = fs::remove_dir_all(&bin);
        if purge {
            let _ = fs::remove_dir(config::home());
        }
        return;
    }
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    let mut script = format!("ping 127.0.0.1 -n 3 >nul & rd /s /q \"{}\" >nul 2>&1", bin.display());
    if purge {
        // only removes the folder if it is empty (a custom home may hold other files)
        script.push_str(&format!(" & rd \"{}\" >nul 2>&1", config::home().display()));
    }
    let _ = std::process::Command::new("cmd.exe")
        .arg("/d")
        .arg("/c")
        .raw_arg(&script)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS)
        .spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hooks_merge_is_idempotent_and_keeps_foreign_hooks() {
        let mut v: Value = serde_json::from_str(
            r#"{"model":"opus","hooks":{"Stop":[{"matcher":"","hooks":[{"type":"command","command":"other.exe"}]}]}}"#,
        )
        .unwrap();
        merge_hooks(&mut v, r"C:\A\claude-wt-restore.exe").unwrap();
        let once = v.clone();
        merge_hooks(&mut v, r"C:\A\claude-wt-restore.exe").unwrap();
        assert_eq!(v, once, "second install changes nothing");
        assert_eq!(count_our_hooks(&v).0, HOOK_EVENTS.len());
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "other.exe");
        assert_eq!(v["model"], "opus");
        // moving the exe replaces the old path instead of adding a second hook
        merge_hooks(&mut v, r"D:\B\claude-wt-restore.exe").unwrap();
        let (n, cmds) = count_our_hooks(&v);
        assert_eq!(n, HOOK_EVENTS.len());
        assert!(cmds.iter().all(|c| c.contains("D:/B/")));
        // removal leaves the foreign hook and nothing of ours
        assert!(remove_hooks(&mut v));
        assert_eq!(count_our_hooks(&v).0, 0);
        assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["command"], "other.exe");
        assert!(v["hooks"].get("SessionStart").is_none());
        assert!(!remove_hooks(&mut v), "nothing left to remove");
    }

    #[test]
    fn merge_rejects_bad_shapes() {
        assert!(merge_hooks(&mut json!([1, 2]), "x").is_err());
        assert!(merge_hooks(&mut json!({"hooks": {"Stop": "oops"}}), "x").is_err());
    }

    #[test]
    fn key_order_is_preserved() {
        let mut v: Value = serde_json::from_str(r#"{"z":1,"a":2,"m":3}"#).unwrap();
        merge_hooks(&mut v, "x\\claude-wt-restore.exe").unwrap();
        let keys: Vec<&String> = v.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["z", "a", "m", "hooks"]);
    }

    #[test]
    fn block_roundtrip() {
        let orig = "line1\r\nline2\r\n";
        let b = powershell_block(r"C:\Tools\claude-wt-restore.exe");
        let with = upsert_block(orig, &b);
        assert!(has_block(&with));
        assert!(with.starts_with(orig));
        assert!(!with.replace("\r\n", "").contains('\n'), "CRLF file stays CRLF");
        assert_eq!(upsert_block(&with, &b), with, "idempotent");
        assert_eq!(remove_block(&with), orig, "removal restores the exact text");
        // newer block replaces older, never duplicates
        let b2 = powershell_block(r"D:\Other\claude-wt-restore.exe");
        let with2 = upsert_block(&with, &b2);
        assert_eq!(with2.matches(BLOCK_BEGIN).count(), 1);
        assert!(with2.contains(r"D:\Other") && !with2.contains(r"C:\Tools"));
        // negative control: an unterminated block is left alone
        let broken = format!("a\n{BLOCK_BEGIN}\nb\n");
        assert_eq!(remove_block(&broken), broken);
        // empty file
        assert_eq!(upsert_block("", &b), b);
    }

    #[test]
    fn ps_literals_are_ascii() {
        assert_eq!(ps_literal(r"C:\it's"), r"'C:\it''s'");
        let l = ps_literal("C:\\Users\\Иван\\x.exe");
        assert!(l.is_ascii());
        assert!(l.contains("0x0418")); // И
        assert!(powershell_block("C:\\Users\\Иван\\x.exe").is_ascii());
    }

    #[test]
    fn bash_paths() {
        assert_eq!(to_bash_path(r"C:\a b\x.exe"), "/c/a b/x.exe");
        assert_eq!(to_bash_path("/already/posix"), "/already/posix");
        assert!(bash_block(r"C:\x\claude-wt-restore.exe").contains("CLAUDE_WT_RESTORE_EXE='/c/x/claude-wt-restore.exe'"));
    }

    #[test]
    fn foreign_empty_groups_survive() {
        let mut v: Value =
            serde_json::from_str(r#"{"hooks":{"Stop":[{"matcher":"x","hooks":[]}],"PreToolUse":[]}}"#).unwrap();
        let orig = v.clone();
        merge_hooks(&mut v, r"C:\A\claude-wt-restore.exe").unwrap();
        assert!(remove_hooks(&mut v));
        assert_eq!(v, orig, "install + uninstall leave foreign (even empty) entries exactly as they were");
    }

    #[test]
    fn utf16_profiles() {
        let b = powershell_block(r"C:\T\claude-wt-restore.exe");
        for enc in [TextEnc::Utf16Le, TextEnc::Utf16Be, TextEnc::Bytes { bom: true }, TextEnc::Bytes { bom: false }] {
            let orig = encode_text(enc, "Set-Alias x y\r\n# Привет\r\n");
            let (e2, text) = decode_text(&orig).unwrap();
            assert_eq!(e2, enc);
            let with = encode_text(e2, &upsert_block(&text, &b));
            let (e3, t3) = decode_text(&with).unwrap();
            assert_eq!(e3, enc, "encoding kept");
            assert!(has_block(&t3), "block readable in {enc:?}");
            assert_eq!(encode_text(e3, &remove_block(&t3)), orig, "byte-exact roundtrip in {enc:?}");
        }
        // negative control: UTF-16 without BOM is refused, not corrupted
        let raw: Vec<u8> = "abc".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
        assert!(decode_text(&raw).is_err());
    }

    #[test]
    fn install_options() {
        let o = parse_install(&["--config-dir".into(), "X".into(), "--at-logon".into(), "--no-profile".into()]).unwrap();
        assert_eq!(o.config_dirs, vec!["X"]);
        assert!(o.at_logon && o.no_profile && !o.bash);
        assert!(parse_install(&["--config-dir".into()]).is_err());
        assert!(parse_install(&["--bogus".into()]).is_err());
    }
}
