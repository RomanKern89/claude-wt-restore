//! Locations, settings file and the log.

use serde::{Deserialize, Serialize};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APP: &str = "claude-wt-restore";
pub const EXE_NAME: &str = "claude-wt-restore.exe";
pub const LOGON_EXE_NAME: &str = "claude-wt-restore-logon.exe";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const REPO_URL: &str = "https://github.com/RomanKern89/claude-wt-restore";

/// Root of everything the tool owns: `%LOCALAPPDATA%\claude-wt-restore`
/// (`CLAUDE_WT_RESTORE_HOME` overrides it - used by tests).
static QUIET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_quiet(q: bool) {
    QUIET.store(q, std::sync::atomic::Ordering::Relaxed);
}

pub fn is_quiet() -> bool {
    QUIET.load(std::sync::atomic::Ordering::Relaxed)
}

/// Name of the HKCU Run value (tests use their own name so they never touch a real installation).
pub fn run_value_name() -> String {
    std::env::var("CLAUDE_WT_RESTORE_RUN_NAME").ok().filter(|v| !v.is_empty()).unwrap_or_else(|| APP.to_string())
}

pub fn home() -> PathBuf {
    if let Some(h) = std::env::var_os("CLAUDE_WT_RESTORE_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(h);
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| user_home().join("AppData").join("Local"));
    base.join(APP)
}

pub fn user_home() -> PathBuf {
    std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."))
}

pub fn bin_dir() -> PathBuf {
    home().join("bin")
}
pub fn state_dir() -> PathBuf {
    home().join("state")
}
pub fn panes_dir() -> PathBuf {
    state_dir().join("panes")
}
pub fn claimed_dir() -> PathBuf {
    state_dir().join("claimed")
}
pub fn lock_path() -> PathBuf {
    state_dir().join("restore.lock")
}
pub fn log_path() -> PathBuf {
    home().join("log.txt")
}
pub fn config_path() -> PathBuf {
    home().join("config.json")
}
pub fn manifest_path() -> PathBuf {
    home().join("install.json")
}

pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}

/// UTC timestamp "YYYY-MM-DDTHH:MM:SSZ" without external crates.
pub fn utc_stamp(t: f64) -> String {
    let secs = t as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let (y, m, d) = civil_from_days(days);
    format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z", y, m, d, rem / 3600, (rem % 3600) / 60, rem % 60)
}

/// Compact UTC stamp for file names: YYYYMMDD-HHMMSS
pub fn file_stamp() -> String {
    utc_stamp(now()).replace(['-', ':'], "").replace('T', "-").trim_end_matches('Z').to_string()
}

// Howard Hinnant's days -> civil date
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Config {
    /// Offer to restore closed sessions when a new interactive tab starts.
    pub auto_restore: bool,
    /// Countdown before the automatic restore starts (Enter = now, N = skip, F = forget).
    pub auto_delay_seconds: u64,
    /// Orphans older than this are not offered automatically (`restore --all` still sees them).
    pub max_age_days: f64,
    /// Put restored windows back to their old position / size / maximized state.
    pub restore_placement: bool,
    /// Windows Terminal moves a new window by itself during start-up; keep our placement this long.
    pub placement_hold_ms: u64,
    /// "auto" (Windows display language), "en" or "ru".
    pub language: String,
    /// Shell for restored tabs when the original one is unknown: "powershell", "pwsh" or "cmd".
    pub default_shell: String,
    /// What a restored tab does after Claude exits: "shell" (stay open in the folder) or "close".
    pub after_exit: String,
    /// Explicit Claude Code executable; empty = the one the session originally ran, then PATH.
    pub claude_command: String,
    /// Logon restore (opt-in, see `install --at-logon`): wait this long after sign-in.
    pub logon_delay_seconds: u64,
    /// Log rotation size.
    pub log_max_kb: u64,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            auto_restore: true,
            auto_delay_seconds: 4,
            max_age_days: 3.0,
            restore_placement: true,
            placement_hold_ms: 6000,
            language: "auto".into(),
            default_shell: "powershell".into(),
            after_exit: "shell".into(),
            claude_command: String::new(),
            logon_delay_seconds: 15,
            log_max_kb: 1024,
        }
    }
}

impl Config {
    pub fn load() -> Config {
        fs::read(config_path())
            .ok()
            .and_then(|b| serde_json::from_slice::<Config>(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> std::io::Result<()> {
        let mut s = serde_json::to_string_pretty(self).unwrap_or_default();
        s.push('\n');
        write_atomic(&config_path(), s.as_bytes())
    }

    /// Set one key from a command-line string; the type comes from the current value.
    pub fn set_key(&mut self, key: &str, value: &str) -> Result<(), String> {
        let mut v = serde_json::to_value(&*self).map_err(|e| e.to_string())?;
        let obj = v.as_object_mut().ok_or("config is not an object")?;
        let cur = obj.get(key).ok_or_else(|| format!("unknown key: {key}"))?;
        let newv = match cur {
            serde_json::Value::Bool(_) => match value.to_ascii_lowercase().as_str() {
                "true" | "1" | "yes" | "on" => serde_json::Value::Bool(true),
                "false" | "0" | "no" | "off" => serde_json::Value::Bool(false),
                _ => return Err(format!("{key}: expected true/false")),
            },
            serde_json::Value::Number(n) if n.is_f64() => {
                serde_json::json!(value.parse::<f64>().map_err(|_| format!("{key}: expected a number"))?)
            }
            serde_json::Value::Number(_) => {
                serde_json::json!(value.parse::<u64>().map_err(|_| format!("{key}: expected a whole number"))?)
            }
            _ => serde_json::Value::String(value.to_string()),
        };
        obj.insert(key.to_string(), newv);
        let cfg: Config = serde_json::from_value(v).map_err(|e| e.to_string())?;
        cfg.validate()?;
        *self = cfg;
        Ok(())
    }

    pub fn validate(&self) -> Result<(), String> {
        if !["auto", "en", "ru"].contains(&self.language.as_str()) {
            return Err("language: auto | en | ru".into());
        }
        if !["powershell", "pwsh", "cmd"].contains(&self.default_shell.as_str()) {
            return Err("default_shell: powershell | pwsh | cmd".into());
        }
        if !["shell", "close"].contains(&self.after_exit.as_str()) {
            return Err("after_exit: shell | close".into());
        }
        if self.max_age_days <= 0.0 {
            return Err("max_age_days must be > 0".into());
        }
        Ok(())
    }
}

/// Write a file through a temporary sibling + rename, so a crash never leaves it half written.
pub fn write_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    // a symbolic link (for example into a dotfiles repository) is written through, not replaced
    let resolved;
    let path = if fs::symlink_metadata(path).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
        resolved = fs::canonicalize(path)?;
        resolved.as_path()
    } else {
        path
    };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("tmp{}", std::process::id()));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all().ok();
    }
    // A running Claude Code (or an antivirus scan) can hold the target for a moment: replacing it then
    // fails with "access denied". Retry for up to ~4 s before giving up.
    let mut last = None;
    for _ in 0..20 {
        match fs::rename(&tmp, path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => {
                last = Some(e);
                break;
            }
        }
    }
    let _ = fs::remove_file(&tmp);
    Err(last.unwrap_or_else(|| std::io::Error::other("rename failed")))
}

/// Append one line to the log (UTC time first). Rotates to log.1.txt above `log_max_kb`.
/// Only metadata is logged: ids, pids, folders, window handles - never conversation text.
pub fn log(msg: &str) {
    let path = log_path();
    let _ = fs::create_dir_all(home());
    let max = Config::load().log_max_kb.max(16) * 1024;
    if fs::metadata(&path).map(|m| m.len() > max).unwrap_or(false) {
        let _ = fs::rename(&path, home().join("log.1.txt"));
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(f, "{} [{}] {}", utc_stamp(now()), std::process::id(), msg);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_stamp_known_values() {
        assert_eq!(utc_stamp(0.0), "1970-01-01T00:00:00Z");
        assert_eq!(utc_stamp(951782400.0), "2000-02-29T00:00:00Z"); // leap day
        assert_eq!(utc_stamp(1797675599.0), "2026-12-19T10:19:59Z");
    }

    #[test]
    fn config_set_types() {
        let mut c = Config::default();
        c.set_key("auto_restore", "off").unwrap();
        assert!(!c.auto_restore);
        c.set_key("auto_delay_seconds", "9").unwrap();
        assert_eq!(c.auto_delay_seconds, 9);
        c.set_key("max_age_days", "1.5").unwrap();
        assert_eq!(c.max_age_days, 1.5);
        c.set_key("language", "ru").unwrap();
        assert_eq!(c.language, "ru");
        // negative controls
        assert!(c.set_key("language", "de").is_err());
        assert!(c.set_key("auto_delay_seconds", "-1").is_err());
        assert!(c.set_key("no_such_key", "1").is_err());
        assert!(c.set_key("auto_restore", "maybe").is_err());
        assert_eq!(c.language, "ru", "a failed set must not change the config");
    }

    #[test]
    fn config_tolerates_unknown_and_missing_keys() {
        let c: Config = serde_json::from_str(r#"{"auto_delay_seconds": 7, "future_key": 1}"#).unwrap();
        assert_eq!(c.auto_delay_seconds, 7);
        assert!(c.auto_restore);
    }
}
