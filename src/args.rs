//! Which Claude Code command-line flags are repeated when a session is resumed, and how Claude was
//! launched (native claude.exe or the npm package under node).

/// Flags without a value.
const KEEP_BOOL: &[&str] = &[
    "--dangerously-skip-permissions",
    "--allow-dangerously-skip-permissions",
    "--verbose",
    "--ide",
    "--chrome",
    "--no-chrome",
    "--strict-mcp-config",
];
/// Flags with exactly one value.
const KEEP_VALUE: &[&str] = &[
    "--model",
    "--permission-mode",
    "--agent",
    "--settings",
    "--agents",
    "--fallback-model",
    "--append-system-prompt",
    "--append-system-prompt-file",
    "--system-prompt",
    "--plugin-dir",
];
/// Flags with one or more values (until the next flag).
const KEEP_MULTI: &[&str] = &[
    "--add-dir",
    "--mcp-config",
    "--tools",
    "--allowedTools",
    "--allowed-tools",
    "--disallowedTools",
    "--disallowed-tools",
];
/// Flags that pick or create a session; they and their value are dropped (resume adds its own).
const SESSION_FLAGS: &[&str] = &["-r", "--resume", "--session-id", "--from-pr"];

/// `argv` without the program name -> flags worth repeating on resume.
/// `None` means a headless run (`-p` / `--print`) that must not be registered at all.
pub fn keep_args(argv: &[String]) -> Option<Vec<String>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < argv.len() {
        let a = argv[i].as_str();
        let (name, has_eq) = match a.split_once('=') {
            Some((n, _)) if n.starts_with("--") => (n, true),
            _ => (a, false),
        };
        if a == "-p" || a == "--print" {
            return None;
        }
        if KEEP_BOOL.contains(&name) && !has_eq {
            out.push(a.to_string());
        } else if KEEP_VALUE.contains(&name) {
            if has_eq {
                out.push(a.to_string());
            } else if i + 1 < argv.len() {
                out.push(a.to_string());
                out.push(argv[i + 1].clone());
                i += 1;
            }
        } else if KEEP_MULTI.contains(&name) {
            out.push(a.to_string());
            if !has_eq {
                while i + 1 < argv.len() && !argv[i + 1].starts_with('-') {
                    out.push(argv[i + 1].clone());
                    i += 1;
                }
            }
        } else if SESSION_FLAGS.contains(&name) && !has_eq && i + 1 < argv.len() && !argv[i + 1].starts_with('-') {
            i += 1; // skip the optional session id / PR value
        }
        // everything else (-c, --fork-session, a positional prompt, unknown flags) is dropped
        i += 1;
    }
    Some(out)
}

/// Is this process (exe name + command line) Claude Code?
pub fn is_claude(exe: &str, cmdline: &str) -> bool {
    let exe = exe.to_ascii_lowercase();
    if exe == "claude.exe" {
        return true;
    }
    if exe == "node.exe" || exe == "bun.exe" {
        let c = cmdline.to_ascii_lowercase().replace('\\', "/");
        return c.contains("@anthropic-ai/claude-code/") || c.contains("/claude-code/cli");
    }
    false
}

/// Split the full argv of a Claude process into (launcher, flags).
/// Native: [claude.exe] + flags. npm: [node.exe, ...node options, cli.js] + flags.
pub fn split_launcher(image: &str, argv: &[String]) -> (Vec<String>, Vec<String>) {
    let exe = std::path::Path::new(image)
        .file_name()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    if exe == "node.exe" || exe == "bun.exe" {
        // the first argument that is not a runtime option is the script
        let mut launcher = vec![image.to_string()];
        let mut i = 1;
        while i < argv.len() {
            launcher.push(argv[i].clone());
            if !argv[i].starts_with('-') {
                i += 1;
                break;
            }
            i += 1;
        }
        return (launcher, argv.get(i..).unwrap_or_default().to_vec());
    }
    (vec![image.to_string()], argv.get(1..).unwrap_or_default().to_vec())
}

/// Map a shell process (exe name) to the shell a restored tab returns to.
pub fn shell_kind(exe: &str) -> Option<&'static str> {
    match exe.to_ascii_lowercase().as_str() {
        "powershell.exe" => Some("powershell"),
        "pwsh.exe" => Some("pwsh"),
        "cmd.exe" => Some("cmd"),
        "bash.exe" => Some("bash"),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn keeps_session_flags() {
        assert_eq!(
            keep_args(&v(&["--dangerously-skip-permissions", "--model", "opus", "hello"])).unwrap(),
            v(&["--dangerously-skip-permissions", "--model", "opus"])
        );
        assert_eq!(keep_args(&v(&["--model=sonnet", "--permission-mode", "plan"])).unwrap(), v(&["--model=sonnet", "--permission-mode", "plan"]));
        assert_eq!(keep_args(&v(&["--add-dir", "A", "B", "--verbose"])).unwrap(), v(&["--add-dir", "A", "B", "--verbose"]));
        assert_eq!(keep_args(&v(&["--mcp-config", "a.json", "b.json", "-c"])).unwrap(), v(&["--mcp-config", "a.json", "b.json"]));
    }

    #[test]
    fn drops_resume_continue_prompt() {
        assert!(keep_args(&v(&["-c", "-r", "abc", "--session-id", "x", "--fork-session", "do it"])).unwrap().is_empty());
        assert!(keep_args(&v(&["--resume", "--verbose"])).unwrap() == v(&["--verbose"]), "-r without value keeps next flag");
        // negative control: a prompt is never repeated
        assert!(!keep_args(&v(&["hello"])).unwrap().contains(&"hello".to_string()));
        // unknown flag is dropped, its value is not mistaken for a kept flag
        assert!(keep_args(&v(&["--debug", "api"])).unwrap().is_empty());
    }

    #[test]
    fn headless_is_not_registered() {
        assert!(keep_args(&v(&["-p", "x"])).is_none());
        assert!(keep_args(&v(&["--model", "opus", "--print"])).is_none());
    }

    #[test]
    fn claude_detection() {
        assert!(is_claude("claude.exe", ""));
        assert!(is_claude("CLAUDE.EXE", ""));
        assert!(is_claude("node.exe", r#""C:\n\node.exe" C:\n\node_modules\@anthropic-ai\claude-code\cli.js"#));
        assert!(!is_claude("node.exe", "node server.js"));
        assert!(!is_claude("python.exe", "claude"));
    }

    #[test]
    fn launcher_split() {
        let (l, a) = split_launcher(r"C:\x\claude.exe", &v(&["claude", "--model", "opus"]));
        assert_eq!(l, v(&[r"C:\x\claude.exe"]));
        assert_eq!(a, v(&["--model", "opus"]));
        let (l, a) = split_launcher(r"C:\n\node.exe", &v(&["node", "--no-warnings", r"C:\m\cli.js", "--verbose"]));
        assert_eq!(l, v(&[r"C:\n\node.exe", "--no-warnings", r"C:\m\cli.js"]));
        assert_eq!(a, v(&["--verbose"]));
    }

    #[test]
    fn shells() {
        assert_eq!(shell_kind("PowerShell.exe"), Some("powershell"));
        assert_eq!(shell_kind("pwsh.exe"), Some("pwsh"));
        assert_eq!(shell_kind("cmd.exe"), Some("cmd"));
        assert_eq!(shell_kind("bash.exe"), Some("bash"));
        assert_eq!(shell_kind("node.exe"), None);
    }
}
