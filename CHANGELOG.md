# Changelog

## 1.0.0 - 2026-12-19

First public release.

* Records every interactive Claude Code session per Windows Terminal pane through hooks
  (`SessionStart`, `UserPromptSubmit`, `Stop`, `SessionEnd`): session id, folder, `CLAUDE_CONFIG_DIR`, flags,
  launcher (native or npm), shell, window and its placement.
* Restores closed windows: one window per old window, tabs in the old order, `claude --resume` with the same flags
  and account, old position / size / maximized state; `/exit` is never restored.
* Automatic offer in a new interactive tab (countdown: Enter / N / F), `restore --pick`, `--all`, `--dry-run`, `--check`.
* Optional restore at Windows sign-in through a windowless helper (`install --at-logon`).
* Per-monitor DPI awareness; pid reuse safe liveness check (pid + creation time).
* `install` / `uninstall`: hooks merged into every Claude config folder without touching other hooks, marked
  ASCII-only blocks in PowerShell 5.1 / 7 profiles (optional Git Bash), backups, idempotent; `install.ps1` verifies
  SHA-256 before installing.
* `doctor`, `selftest`, `config`, `list --json`, `forget`, `import` (converts records of the earlier
  DPI-unaware prototype format).
* English and Russian messages.
