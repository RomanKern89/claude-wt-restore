# Changelog

## 1.1.0 - 2026-12-19

* MSI package `claude-wt-restore-x64.msi` (WiX Toolset v5): per-user, no administrator rights, installs to
  `%LOCALAPPDATA%\Programs\claude-wt-restore`, listed in Settings > Apps, upgrades in place. The integration is done by
  `claude-wt-restore.exe install --quiet --no-copy` / `uninstall --quiet`; a failed integration rolls the installation
  back. Properties `AT_LOGON=1` and `CWR_INSTALL_ARGS`.
* `install --quiet`, `uninstall --quiet` print nothing; `install --no-copy` works from the exe's own folder and removes
  an older copy in `%LOCALAPPDATA%\claude-wt-restore\bin`.
* `install.ps1` refuses to run over an MSI installation; `uninstall.ps1` removes the MSI product.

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
