//! claude-wt-restore: reopen Claude Code sessions in Windows Terminal after the window was closed,
//! the terminal crashed or the PC rebooted - same windows, same tabs, same conversations.

/// `println!` that stays silent under `--quiet` (used when the MSI runs install / uninstall).
#[macro_export]
macro_rules! say {
    ($($t:tt)*) => {
        if !$crate::config::is_quiet() {
            println!($($t)*)
        }
    };
}

pub mod args;
pub mod config;
pub mod doctor;
pub mod entry;
pub mod hook;
pub mod i18n;
pub mod install;
pub mod restore;
pub mod selftest;
pub mod win;

pub const HELP_EN: &str = r#"claude-wt-restore - reopen Claude Code sessions in Windows Terminal after the window was closed

USAGE
  claude-wt-restore <command> [options]

EVERYDAY (also available as PowerShell functions after install)
  restore [--pick] [--all] [--dry-run]   reopen closed sessions (claude-restore)
                                         --pick choose interactively, --all include ones older than max_age_days
  list [--json]                          show recorded sessions and their state (claude-sessions)
  forget [KEY | --all-orphans | --all]   do not restore these sessions (claude-forget)

SETUP
  install [options]       copy to %LOCALAPPDATA%\claude-wt-restore, add hooks and profile blocks
      --config-dir DIR    extra Claude config folder (repeatable; ~/.claude, $CLAUDE_CONFIG_DIR and
                          ~/.claude* folders are found automatically unless --no-auto-detect)
      --profile FILE      PowerShell profile to use instead of the default ones (repeatable)
      --no-profile        do not touch PowerShell profiles
      --bash / --bashrc F also add a block to ~/.bashrc (Git Bash) / to file F
      --at-logon          restore automatically after signing in to Windows
      --no-at-logon       turn that off again
      --import DIR        import session records from another state folder
      --no-copy           use the exe where it is instead of copying it (the MSI does this)
      --quiet             print nothing (also for uninstall)
  uninstall [--purge] [--scan] [--config-dir DIR]
                          remove hooks, profile blocks, sign-in entry and binaries recorded at install
                          (--purge: also session records; --scan: also look in the default places)
  doctor                  check installation, hooks, profiles, Windows Terminal settings
  selftest                built-in checks with negative controls
  config [get | set KEY VALUE | reset | path]

INTERNAL (called by hooks and restored tabs)
  hook | auto | resume KEY | logon | import DIR | version

Docs: https://github.com/RomanKern89/claude-wt-restore
"#;

pub const HELP_RU: &str = r#"claude-wt-restore - восстановление сессий Claude Code в Windows Terminal после закрытия окна

ИСПОЛЬЗОВАНИЕ
  claude-wt-restore <команда> [параметры]

КАЖДЫЙ ДЕНЬ (после установки есть и как функции PowerShell)
  restore [--pick] [--all] [--dry-run]   открыть закрытые сессии (claude-restore)
                                         --pick выбрать вручную, --all включая старше max_age_days
  list [--json]                          записанные сессии и их состояние (claude-sessions)
  forget [КЛЮЧ | --all-orphans | --all]  не восстанавливать эти сессии (claude-forget)

УСТАНОВКА
  install [параметры]     копирует в %LOCALAPPDATA%\claude-wt-restore, добавляет хуки и блоки профилей
      --config-dir DIR    доп. каталог конфигурации Claude (можно несколько; ~/.claude, $CLAUDE_CONFIG_DIR
                          и каталоги ~/.claude* находятся сами, если нет --no-auto-detect)
      --profile FILE      профиль PowerShell вместо стандартных (можно несколько)
      --no-profile        не трогать профили PowerShell
      --bash / --bashrc F добавить блок и в ~/.bashrc (Git Bash) / в файл F
      --at-logon          восстанавливать автоматически после входа в Windows
      --no-at-logon       выключить это
      --import DIR        импортировать записи сессий из другого каталога
      --no-copy           не копировать exe, работать с места установки (так делает MSI)
      --quiet             ничего не печатать (и для uninstall)
  uninstall [--purge] [--scan] [--config-dir DIR]
                          снять хуки, блоки профилей, автозапуск и файлы, записанные при установке
                          (--purge: и записи сессий; --scan: искать и в стандартных местах)
  doctor                  проверка установки, хуков, профилей, настроек Windows Terminal
  selftest                встроенные проверки с отрицательными контролями
  config [get | set КЛЮЧ ЗНАЧЕНИЕ | reset | path]

СЛУЖЕБНЫЕ (вызываются хуками и восстановленными вкладками)
  hook | auto | resume КЛЮЧ | logon | import DIR | version

Документация: https://github.com/RomanKern89/claude-wt-restore
"#;
