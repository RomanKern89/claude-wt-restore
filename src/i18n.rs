//! User-facing messages in English and Russian.

use crate::config::Config;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    En,
    Ru,
}

pub fn lang() -> Lang {
    // CLAUDE_WT_RESTORE_LANG (en / ru) overrides the config, e.g. for scripts that parse the output
    let setting = std::env::var("CLAUDE_WT_RESTORE_LANG").ok().filter(|v| v == "en" || v == "ru");
    lang_from(&setting.unwrap_or_else(|| Config::load().language), crate::win::ui_primary_lang())
}

pub fn lang_from(setting: &str, ui_primary: u16) -> Lang {
    match setting {
        "ru" => Lang::Ru,
        "en" => Lang::En,
        _ if ui_primary == 0x19 => Lang::Ru, // LANG_RUSSIAN
        _ => Lang::En,
    }
}

/// Message by key; `{name}` placeholders are replaced from `args`.
pub fn t(key: &str, args: &[(&str, &str)]) -> String {
    tl(lang(), key, args)
}

pub fn tl(l: Lang, key: &str, args: &[(&str, &str)]) -> String {
    let (en, ru) = text(key);
    let mut s = if l == Lang::Ru { ru } else { en }.to_string();
    for (k, v) in args {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

fn text(key: &str) -> (&'static str, &'static str) {
    match key {
        "nothing" => ("No closed Claude sessions to restore.", "Закрытых сессий Claude для восстановления нет."),
        "busy" => ("A restore is already running in another tab.", "Восстановление уже идёт в другой вкладке."),
        "restored" => ("Restored window \"{title}\": {n} tab(s).", "Восстановлено окно «{title}»: вкладок {n}."),
        "restore_failed" => ("Could not start Windows Terminal: {err}", "Не удалось запустить Windows Terminal: {err}"),
        "found" => (
            "Claude: closed sessions found - {n} (windows: {w}; folders: {f}).",
            "Claude: найдено закрытых сессий — {n} (окон: {w}; папки: {f}).",
        ),
        "countdown" => (
            "Restoring in {d} s.  Enter = now,  N = not now,  F = never offer these.",
            "Восстанавливаю через {d} с.  Enter — сразу,  N — не сейчас,  F — больше не предлагать.",
        ),
        "skipped" => ("Skipped. Restore later with: claude-restore", "Пропущено. Восстановить позже: claude-restore"),
        "forgot_auto" => (
            "These sessions will not be offered again (open one manually with: claude -r).",
            "Эти сессии больше не будут предлагаться (открыть вручную: claude -r).",
        ),
        "claim_failed" => (
            "Claude: this session is already restored in another tab (or there is nothing to restore).",
            "Claude: эта сессия уже восстановлена в другой вкладке (или восстанавливать нечего).",
        ),
        "resuming" => ("Claude: resuming session {sid} in {cwd}", "Claude: продолжаю сессию {sid} в папке {cwd}"),
        "cwd_missing" => (
            "Folder {cwd} no longer exists; starting in {alt}.",
            "Папки {cwd} больше нет; запускаю в {alt}.",
        ),
        "no_claude" => (
            "Claude Code executable not found. Set it with: claude-wt-restore config set claude_command <path>",
            "Не найден исполняемый файл Claude Code. Укажите его: claude-wt-restore config set claude_command <путь>",
        ),
        "forgotten" => ("Will not be restored: {n}", "Не восстанавливать: {n}"),
        "no_entries" => ("No sessions recorded yet.", "Записанных сессий пока нет."),
        "pick_header" => ("Closed sessions:", "Закрытые сессии:"),
        "pick_prompt" => (
            "Numbers to restore (e.g. 1 3), Enter = all, 0 = cancel: ",
            "Номера для восстановления (например 1 3), Enter — все, 0 — отмена: ",
        ),
        "cancelled" => ("Cancelled.", "Отменено."),
        "imported" => ("Imported entries: {n} (skipped: {s}).", "Импортировано записей: {n} (пропущено: {s})."),
        "installed" => ("Installed {app} {ver} to {dir}", "Установлен {app} {ver} в {dir}"),
        "hooks_ok" => ("  hooks: {dir}\\settings.json ({state})", "  хуки: {dir}\\settings.json ({state})"),
        "profile_ok" => ("  profile: {path} ({state})", "  профиль: {path} ({state})"),
        "logon_on" => ("  restore at sign-in: on", "  восстановление при входе в Windows: включено"),
        "logon_off" => ("  restore at sign-in: off", "  восстановление при входе в Windows: выключено"),
        "install_next" => (
            "Open a new Windows Terminal tab to load the commands: claude-restore, claude-sessions, claude-forget.",
            "Откройте новую вкладку Windows Terminal, чтобы появились команды: claude-restore, claude-sessions, claude-forget.",
        ),
        "uninstalled" => ("Removed {app}. Hooks and profile blocks are gone.", "{app} удалён. Хуки и блоки профилей сняты."),
        "state_kept" => (
            "Session records kept in {dir} (delete with: uninstall --purge).",
            "Записи сессий оставлены в {dir} (удалить: uninstall --purge).",
        ),
        "changed" => ("updated", "обновлено"),
        "unchanged" => ("already up to date", "без изменений"),
        "removed" => ("removed", "снято"),
        "absent" => ("nothing to remove", "снимать нечего"),
        _ => ("?", "?"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_choice() {
        assert_eq!(lang_from("auto", 0x19), Lang::Ru);
        assert_eq!(lang_from("auto", 0x09), Lang::En);
        assert_eq!(lang_from("en", 0x19), Lang::En);
        assert_eq!(lang_from("ru", 0x09), Lang::Ru);
    }

    #[test]
    fn placeholders() {
        assert_eq!(tl(Lang::En, "forgotten", &[("n", "3")]), "Will not be restored: 3");
        assert_eq!(tl(Lang::Ru, "restored", &[("title", "X"), ("n", "2")]), "Восстановлено окно «X»: вкладок 2.");
        assert_eq!(tl(Lang::En, "no-such-key", &[]), "?");
    }
}
