# claude-wt-restore

**Closed the Windows Terminal window by accident? Get your Claude Code sessions back - same windows, same tabs, same conversations.**

[Русская версия](README.ru.md)

`claude-wt-restore` remembers which [Claude Code](https://docs.anthropic.com/en/docs/claude-code) session runs in which
Windows Terminal tab and window. When a window is closed with the X button, Windows Terminal crashes or the PC
reboots, the next new tab offers to reopen everything: one window per old window, the tabs in their old order, each
tab in its old folder running `claude --resume <session>` with the same flags and the same account, and the window
back at its old position and size (maximized stays maximized). A session you ended on purpose with `/exit` is not
reopened.

It is a single native exe (Rust, no Python or Node needed, ~0.8 MB) plus a few lines in your PowerShell profile.

```
PS> # a new Windows Terminal tab after the window was closed
Claude: closed sessions found - 3 (windows: 2; folders: C:\work\api, C:\work\web).
Restoring in 4 s.  Enter = now,  N = not now,  F = never offer these.
Restored window "api": 2 tab(s).
Restored window "web": 1 tab(s).
```

## Features

| | |
|---|---|
| Same windows and tabs | one new window per old window, tabs in the old order (also after a second and third restore) |
| Same conversation | `claude --resume <id>` in the old folder; flags such as `--model`, `--permission-mode`, `--dangerously-skip-permissions`, `--add-dir`, `--settings`, `--mcp-config` are repeated |
| Same account | `CLAUDE_CONFIG_DIR` of the session is restored, so several Claude accounts/config folders work side by side |
| Same place on screen | position, size, maximized state; per-monitor DPI aware (correct on scaled and secondary monitors) |
| Knows what you meant | `/exit` (or logout) = do not restore; a closed window, a crash or a reboot = restore |
| After a reboot | opt-in: restore right after signing in to Windows (`-AtLogon`), no terminal tab needed |
| Safe install | SHA-256 checked download, hooks merged into `settings.json` without touching other hooks, every changed file backed up, idempotent reinstall, full uninstall |
| Shells | Windows PowerShell 5.1 and PowerShell 7 profiles; optional Git Bash (`~/.bashrc`); a restored tab drops back to the original shell (PowerShell / pwsh / cmd / Git Bash) when Claude exits |
| Tools | `restore --pick` (choose), `list`, `forget`, `doctor` (checks install and Windows Terminal settings), `selftest`, `config` |
| Languages | English and Russian messages (Windows display language, or `config set language`) |
| Private | only metadata is stored locally (ids, folders, flags, window positions); never conversation text; no network use |

## Requirements

* Windows 10 or 11, [Windows Terminal](https://aka.ms/terminal) (Store or unpackaged; the `wt.exe` alias must exist)
* Claude Code (native `claude.exe` or the npm package)

## Install

In Windows PowerShell or PowerShell 7:

```powershell
irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1 | iex
```

With options (for example restore at sign-in, extra config folder, Git Bash):

```powershell
& ([scriptblock]::Create((irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1))) -AtLogon -ConfigDir D:\claude-work -Bash
```

The script downloads `claude-wt-restore.exe`, `claude-wt-restore-logon.exe` and `SHA256SUMS.txt` from the release,
refuses to continue if a hash does not match, then runs `claude-wt-restore.exe install` and `doctor`.
Open a new Windows Terminal tab afterwards to get the commands. Sessions that were already running are picked up
on their next prompt.

Manual install: download the release files, check `Get-FileHash -Algorithm SHA256`, run
`.\claude-wt-restore.exe install [--at-logon] [--config-dir DIR] [--bash]`.

What `install` changes:

| Where | What |
|---|---|
| `%LOCALAPPDATA%\claude-wt-restore\bin` | the two exe files |
| `settings.json` in `~/.claude`, `$env:CLAUDE_CONFIG_DIR`, every `~/.claude*` folder with a `settings.json` or `.credentials.json`, and each `--config-dir` | hooks `SessionStart`, `UserPromptSubmit`, `Stop`, `SessionEnd` -> `"...\claude-wt-restore.exe" hook` (your other hooks and keys stay as they are) |
| `Documents\WindowsPowerShell\profile.ps1` (and `Documents\PowerShell\profile.ps1` if PowerShell 7 is installed) | a block between `# >>> claude-wt-restore >>>` and `# <<< claude-wt-restore <<<` (pure ASCII, safe for PowerShell 5.1) |
| `~/.bashrc` (only with `-Bash`) | the same kind of block for Git Bash |
| `HKCU\...\CurrentVersion\Run` (only with `-AtLogon`) | value `claude-wt-restore` -> the windowless logon helper |

Each changed file is first copied to `<file>.cwr-backup-<UTC time>`. Profiles in UTF-8, ANSI and UTF-16 keep their
encoding; a file behind a symbolic link is written through the link.

### Install with the MSI package

Download `claude-wt-restore-x64.msi` from the [latest release](https://github.com/RomanKern89/claude-wt-restore/releases/latest)
and run it, or install silently:

```powershell
msiexec /i claude-wt-restore-x64.msi /qn                    # same as the default script install
msiexec /i claude-wt-restore-x64.msi /qn AT_LOGON=1         # also restore right after signing in to Windows
msiexec /i claude-wt-restore-x64.msi /qn CWR_INSTALL_ARGS="--config-dir D:\claude-work --bash"
```

* Per-user package: no administrator rights, installs to `%LOCALAPPDATA%\Programs\claude-wt-restore` and shows up in
  Settings > Apps (and in Control Panel > Programs) as `claude-wt-restore`.
* The integration (hooks, profile blocks, the sign-in entry) is done by the exe itself: after copying the files the
  package runs `claude-wt-restore.exe install --quiet --no-copy`, and before removing them `uninstall --quiet`. If the
  integration step fails, the installation is rolled back. A newer MSI upgrades in place and keeps the integration.
* Remove it in Settings > Apps, or `msiexec /x claude-wt-restore-x64.msi /qn`. Session records stay (as with
  `uninstall` without `--purge`).
* Use one way of installing: if the script version is installed, the MSI takes it over (the old copy in
  `%LOCALAPPDATA%\claude-wt-restore\bin` is removed); `install.ps1` refuses to run over an MSI installation and
  `uninstall.ps1` removes the MSI product.
* The MSI is not code-signed. Windows SmartScreen may show "Windows protected your PC": click **More info -> Run
  anyway**, or unblock the downloaded file first: `Unblock-File .\claude-wt-restore-x64.msi`. Check the file against
  `SHA256SUMS.txt` from the same release: `(Get-FileHash .\claude-wt-restore-x64.msi).Hash`.

## Uninstall

```powershell
irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/uninstall.ps1 | iex
# or
& "$env:LOCALAPPDATA\claude-wt-restore\bin\claude-wt-restore.exe" uninstall [--purge]
```

Removes what `install` recorded (hooks, profile blocks, the Run value) and the binaries. Session records stay unless
`--purge` is given. `--scan` also cleans the default places (every `~/.claude*` folder, the default profiles,
`~/.bashrc`), for example after the install folder was deleted by hand.

## Commands

After install these PowerShell functions exist: `claude-restore`, `claude-sessions`, `claude-forget`
(they call `claude-wt-restore.exe restore | list | forget`).

| Command | What it does |
|---|---|
| `restore` | reopen all closed sessions now |
| `restore --pick` | list closed sessions and choose (`1 3`, Enter = all, `0` = cancel) |
| `restore --all` | include sessions older than `max_age_days` |
| `restore --dry-run` | show what would be opened and the exact `wt.exe` command |
| `restore --check` | one JSON line: how many sessions / windows / which folders |
| `list [--json]` | every recorded pane: `running`, `orphan` (will be restored), `closed`, `too-old`, `empty`, `no-window`, `restoring` |
| `forget [KEY \| --all-orphans \| --all]` | never offer these (a `KEY` prefix of 4+ characters is enough) |
| `doctor` | check binaries, hooks, profile blocks, sign-in entry, `wt.exe`, Windows Terminal version and settings |
| `selftest` | built-in checks with negative controls |
| `config [get \| set KEY VALUE \| reset \| path]` | settings, see below |
| `install` / `uninstall` | see above (`install --no-at-logon` turns restore at sign-in off; `uninstall --scan` also cleans the default places) |
| `import DIR` | import records from another state folder (older records are converted) |
| `hook`, `auto`, `resume KEY`, `logon` | internal: used by the hooks, the profile block and restored tabs |

## Configuration

`%LOCALAPPDATA%\claude-wt-restore\config.json`, change with `claude-wt-restore config set KEY VALUE`:

| Key | Default | Meaning |
|---|---|---|
| `auto_restore` | `true` | offer the restore when a new interactive tab starts |
| `auto_delay_seconds` | `4` | countdown before the restore (Enter = now, N = skip, F = forget) |
| `max_age_days` | `3` | older closed sessions are not offered automatically (`restore --all` still sees them) |
| `restore_placement` | `true` | put windows back to their old position / size / maximized state |
| `placement_hold_ms` | `6000` | Windows Terminal moves new windows during start-up; the position is held this long |
| `language` | `auto` | `auto` (Windows display language), `en`, `ru` |
| `default_shell` | `powershell` | shell of a restored tab when the original one is unknown: `powershell`, `pwsh`, `cmd` |
| `after_exit` | `shell` | when Claude exits in a restored tab: `shell` = stay in the folder, `close` = close the tab |
| `claude_command` | empty | explicit path to Claude Code; empty = the exe the session originally ran, then `PATH` |
| `logon_delay_seconds` | `15` | wait after signing in before the restore (`-AtLogon` only) |
| `log_max_kb` | `1024` | log rotation size (`log.txt` -> `log.1.txt`) |

`CLAUDE_WT_RESTORE_LANG=en|ru` overrides the language for one call; `CLAUDE_WT_RESTORE_HOME` moves all state
(used by the tests).

## How it works

```
 Windows Terminal window (HWND)                         %LOCALAPPDATA%\claude-wt-restore\state\panes\<pane>.json
 +-- tab / pane  (env WT_SESSION = pane id)              session id, folder, account, flags, launcher,
      +-- powershell / pwsh / cmd                        shell, claude pid + creation time, window, position
           +-- claude.exe  --hooks-->  claude-wt-restore.exe hook  ------------^
```

1. **Recording.** Claude Code calls `claude-wt-restore.exe hook` on `SessionStart`, `UserPromptSubmit`, `Stop` and
   `SessionEnd`. The hook finds the Claude process among its ancestors, reads its command line (to repeat the
   flags; headless `claude -p` runs are ignored) and finds the terminal window: it attaches to the console of the
   Claude process; in Windows Terminal that console window is owned by the top-level terminal window, which gives the
   right window even with many windows open. The window placement is refreshed on every prompt and answer and once
   more when the window is being closed.
2. **Classifying.** `/exit` and logout send `SessionEnd` with a "clean" reason: the record is marked closed.
   Closing the window kills Claude (`SessionEnd` with reason `other`): the record stays; once the process (checked by
   pid **and** creation time, so a reused pid never counts as alive) is gone it is an *orphan*.
3. **Restoring.** A new interactive tab runs `auto` from the profile block (never in `-Command`/`-File` shells, scripts
   or the tabs it opens itself). Orphans are grouped by their old window and opened with
   `wt.exe -w new new-tab -d <folder> claude-wt-restore.exe resume <pane> ; new-tab ...`. Each tab atomically claims
   its record (a rename - two tabs can never resume the same session), restores `CLAUDE_CONFIG_DIR`, starts Claude
   with `--resume <session id>` and the saved flags, and when Claude exits, starts the original shell in that folder.
   The new window is moved to the saved placement and held there for a few seconds, because Windows Terminal positions
   new windows itself during start-up.
4. **At sign-in** (opt-in) the windowless `claude-wt-restore-logon.exe` waits a few seconds and restores all orphans.
   It is an explicit choice and does not look at `auto_restore`; turn it off with `claude-wt-restore install --no-at-logon`.

## Limitations

* **Windows Terminal only.** Sessions in conhost, VS Code or other terminals are not restored (a Claude that inherited
  `WT_SESSION` but does not run in a Windows Terminal window is recorded separately and never replaces a tab's record).
* **Split panes come back as tabs.** Windows Terminal offers no way to read the pane layout of a window from outside,
  so a restore cannot rebuild splits reliably; every pane becomes its own tab in the same window.
* **Tab order is the opening order.** Tabs reordered by dragging come back in the order they were opened.
* **Other tabs are not restored**, only tabs that ran Claude Code. Windows Terminal's own
  `"firstWindowPreference": "persistedWindowLayout"` restores everything - using both gives sessions twice;
  `doctor` warns about it.
* **The folder must still exist** - Claude Code keeps sessions per folder. If it was deleted, the tab starts in your
  profile folder and `--resume` may not find the session.
* A session that never received a message has nothing to resume and is skipped (`empty`).
* Claude Code may read hooks only at start-up: sessions started before the installation are recorded at their next prompt.
* Restored tabs run with normal (not elevated) rights.

## Privacy and security

* Stored locally only: session id, transcript path (not its content), folder, `CLAUDE_CONFIG_DIR`, the kept flags,
  Claude pid and creation time, window handle, position and title. **No conversation text is read or stored.**
  Note that flags like `--append-system-prompt` are part of the command line and are therefore stored as given.
* The exe never uses the network. Only `install.ps1` downloads the release files from GitHub over HTTPS and verifies
  them against `SHA256SUMS.txt`.
* Hooks run with your rights. The tool reads the command lines of its own ancestor processes only (to find Claude
  Code and its flags), never of unrelated processes.
* Records of `/exit`-ed and dead sessions are deleted after 7 days, claimed records after 14 days.

## FAQ

**Sessions open twice.** Windows Terminal restores its own layout (`firstWindowPreference`). Set it to
`defaultProfile`, or turn the automatic offer off: `claude-wt-restore config set auto_restore false` (manual
`claude-restore` still works).

**How do I stop it for one session?** End it with `/exit`, or run `claude-forget` afterwards.

**I don't want the countdown.** `config set auto_delay_seconds 0` restores immediately, `config set auto_restore false`
turns the offer off.

**It restored nothing.** `claude-wt-restore doctor` and `claude-wt-restore list` show what is recorded and why
(for example `too-old`, `no-window`). The log is `%LOCALAPPDATA%\claude-wt-restore\log.txt`.

**Several Claude accounts?** Supported: each session keeps its `CLAUDE_CONFIG_DIR`; install finds `~/.claude*`
folders automatically, others can be added with `-ConfigDir`.

**npm install of Claude Code?** Supported: the original `node.exe ...\cli.js` launcher is recorded and reused.

## Building from source

```powershell
cargo test --release
cargo build --release                  # target\release\claude-wt-restore.exe, claude-wt-restore-logon.exe
.\scripts\build-release.ps1            # tests + build + dist\ with SHA256SUMS.txt
.\scripts\build-msi.ps1                # dist\claude-wt-restore-x64.msi (WiX Toolset v5, see the script header)
.\scripts\install.ps1 -FromDir dist    # install the local build
python tests\e2e\install_check.py target\release\claude-wt-restore.exe   # sandboxed install/uninstall check
python tests\e2e\e2e.py --dir C:\work\cwr-a --dir2 C:\work\cwr-b         # real windows, real Claude (see file header)
```

## License

[MIT](LICENSE). Not affiliated with Anthropic or Microsoft. "Claude" is a trademark of Anthropic.
