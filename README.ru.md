# claude-wt-restore

**Случайно закрыли окно Windows Terminal? Сессии Claude Code вернутся — те же окна, те же вкладки, те же диалоги.**

[English version](README.md)

`claude-wt-restore` запоминает, какая сессия [Claude Code](https://docs.anthropic.com/en/docs/claude-code) работает в
какой вкладке и каком окне Windows Terminal. Если окно закрыли крестиком, терминал упал или компьютер
перезагрузился, следующая новая вкладка предложит открыть всё обратно: по новому окну на каждое старое, вкладки в
прежнем порядке, в каждой — прежняя папка и `claude --resume <сессия>` с теми же флагами и той же учётной записью,
окно — на прежнем месте и того же размера (развёрнутое остаётся развёрнутым). Сессию, завершённую намеренно через
`/exit`, он не восстанавливает.

Это один нативный exe (Rust, без Python и Node, ~0,8 МБ) и несколько строк в профиле PowerShell.

```
PS> # новая вкладка Windows Terminal после закрытия окна
Claude: найдено закрытых сессий — 3 (окон: 2; папки: C:\work\api, C:\work\web).
Восстанавливаю через 4 с.  Enter — сразу,  N — не сейчас,  F — больше не предлагать.
Восстановлено окно «api»: вкладок 2.
Восстановлено окно «web»: вкладок 1.
```

## Возможности

| | |
|---|---|
| Те же окна и вкладки | новое окно на каждое старое, вкладки в прежнем порядке (и при втором, и при третьем восстановлении) |
| Тот же диалог | `claude --resume <id>` в прежней папке; повторяются флаги `--model`, `--permission-mode`, `--dangerously-skip-permissions`, `--add-dir`, `--settings`, `--mcp-config` и др. |
| Та же учётная запись | восстанавливается `CLAUDE_CONFIG_DIR` сессии — несколько учёток / каталогов конфигурации Claude работают рядом |
| То же место на экране | положение, размер, развёрнутость; учёт DPI каждого монитора (верно на мониторах с масштабом и на втором мониторе) |
| Понимает намерение | `/exit` (или выход из учётки) — не восстанавливать; закрытое окно, сбой, перезагрузка — восстановить |
| После перезагрузки | по желанию: восстановление сразу после входа в Windows (`-AtLogon`), без открытия вкладки |
| Безопасная установка | проверка SHA-256 скачанного, хуки добавляются в `settings.json`, не трогая чужие, резервная копия каждого изменённого файла, повторная установка ничего не дублирует, полное удаление |
| Оболочки | профили Windows PowerShell 5.1 и PowerShell 7; по желанию Git Bash (`~/.bashrc`); после выхода из Claude восстановленная вкладка возвращается в исходную оболочку (PowerShell / pwsh / cmd / Git Bash) |
| Команды | `restore --pick` (выбор), `list`, `forget`, `doctor` (проверка установки и настроек Windows Terminal), `selftest`, `config` |
| Языки | сообщения на русском и английском (по языку интерфейса Windows или `config set language`) |
| Приватность | хранятся только метаданные и только локально (идентификаторы, папки, флаги, положение окон); текст диалогов — никогда; сеть не используется |

## Требования

* Windows 10 или 11, [Windows Terminal](https://aka.ms/terminal) (из Store или без пакета; нужен псевдоним `wt.exe`)
* Claude Code (нативный `claude.exe` или пакет npm)

## Установка

В Windows PowerShell или PowerShell 7:

```powershell
irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1 | iex
```

С параметрами (например, восстановление при входе в Windows, дополнительный каталог конфигурации, Git Bash):

```powershell
& ([scriptblock]::Create((irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/install.ps1))) -AtLogon -ConfigDir D:\claude-work -Bash
```

Скрипт скачивает из релиза `claude-wt-restore.exe`, `claude-wt-restore-logon.exe` и `SHA256SUMS.txt`, при
несовпадении хотя бы одного хеша прекращает работу, затем запускает `claude-wt-restore.exe install` и `doctor`.
После установки откройте новую вкладку Windows Terminal — появятся команды. Уже запущенные сессии записываются при
следующем сообщении.

Вручную: скачайте файлы релиза, сверьте `Get-FileHash -Algorithm SHA256`, запустите
`.\claude-wt-restore.exe install [--at-logon] [--config-dir DIR] [--bash]`.

Что меняет `install`:

| Где | Что |
|---|---|
| `%LOCALAPPDATA%\claude-wt-restore\bin` | два exe-файла |
| `settings.json` в `~/.claude`, `$env:CLAUDE_CONFIG_DIR`, в каждом каталоге `~/.claude*`, где есть `settings.json` или `.credentials.json`, и в каждом `--config-dir` | хуки `SessionStart`, `UserPromptSubmit`, `Stop`, `SessionEnd` → `"...\claude-wt-restore.exe" hook` (остальные хуки и ключи не меняются) |
| `Documents\WindowsPowerShell\profile.ps1` (и `Documents\PowerShell\profile.ps1`, если установлен PowerShell 7) | блок между `# >>> claude-wt-restore >>>` и `# <<< claude-wt-restore <<<` (только ASCII — безопасно для PowerShell 5.1) |
| `~/.bashrc` (только с `-Bash`) | такой же блок для Git Bash |
| `HKCU\...\CurrentVersion\Run` (только с `-AtLogon`) | значение `claude-wt-restore` → безоконный помощник входа |

Каждый изменяемый файл сначала копируется в `<файл>.cwr-backup-<время UTC>`. Профили в UTF-8, ANSI и UTF-16
сохраняют кодировку; файл за символической ссылкой записывается через ссылку.

### Установка через MSI

Скачайте `claude-wt-restore-x64.msi` из [последнего релиза](https://github.com/RomanKern89/claude-wt-restore/releases/latest)
и запустите, либо установите без окон:

```powershell
msiexec /i claude-wt-restore-x64.msi /qn                    # то же, что установка скриптом по умолчанию
msiexec /i claude-wt-restore-x64.msi /qn AT_LOGON=1         # плюс восстановление сразу после входа в Windows
msiexec /i claude-wt-restore-x64.msi /qn CWR_INSTALL_ARGS="--config-dir D:\claude-work --bash"
```

* Пакет для текущего пользователя: права администратора не нужны, ставится в
  `%LOCALAPPDATA%\Programs\claude-wt-restore`, виден в «Параметры → Приложения» (и в «Программы и компоненты») как
  `claude-wt-restore`.
* Интеграцию (хуки, блоки профилей, автозапуск при входе) делает сам exe: после копирования файлов пакет запускает
  `claude-wt-restore.exe install --quiet --no-copy`, перед удалением файлов — `uninstall --quiet`. Если интеграция не
  удалась, установка откатывается. Новая версия MSI обновляет установленную, интеграция при этом сохраняется.
* Удаление — «Параметры → Приложения» или `msiexec /x claude-wt-restore-x64.msi /qn`. Записи сессий остаются (как у
  `uninstall` без `--purge`).
* Выберите один способ установки: если стоит версия из скрипта, MSI забирает её себе (старая копия в
  `%LOCALAPPDATA%\claude-wt-restore\bin` удаляется); `install.ps1` поверх MSI-установки не запускается, а
  `uninstall.ps1` удаляет MSI-продукт.
* MSI не подписан цифровой подписью. Windows SmartScreen может показать «Система Windows защитила ваш компьютер»:
  нажмите **Подробнее → Выполнить в любом случае** или заранее снимите отметку загрузки:
  `Unblock-File .\claude-wt-restore-x64.msi`. Сверьте файл с `SHA256SUMS.txt` того же релиза:
  `(Get-FileHash .\claude-wt-restore-x64.msi).Hash`.

## Удаление

```powershell
irm https://github.com/RomanKern89/claude-wt-restore/releases/latest/download/uninstall.ps1 | iex
# или
& "$env:LOCALAPPDATA\claude-wt-restore\bin\claude-wt-restore.exe" uninstall [--purge]
```

Снимает то, что записал `install` (хуки, блоки профилей, значение автозапуска), и удаляет exe. Записи сессий остаются,
если не указан `--purge`. `--scan` дополнительно чистит стандартные места (все каталоги `~/.claude*`, стандартные
профили, `~/.bashrc`) — например, если папку установки удалили вручную.

## Команды

После установки в PowerShell есть функции `claude-restore`, `claude-sessions`, `claude-forget`
(вызывают `claude-wt-restore.exe restore | list | forget`).

| Команда | Что делает |
|---|---|
| `restore` | открыть все закрытые сессии сейчас |
| `restore --pick` | показать закрытые сессии и выбрать (`1 3`, Enter — все, `0` — отмена) |
| `restore --all` | включая сессии старше `max_age_days` |
| `restore --dry-run` | показать, что будет открыто, и точную команду `wt.exe` |
| `restore --check` | одна строка JSON: сколько сессий / окон, какие папки |
| `list [--json]` | все записанные вкладки: `running`, `orphan` (будет восстановлена), `closed`, `too-old`, `empty`, `no-window`, `restoring` |
| `forget [КЛЮЧ \| --all-orphans \| --all]` | больше не предлагать (достаточно начала ключа от 4 символов) |
| `doctor` | проверить файлы, хуки, блоки профилей, автозапуск, `wt.exe`, версию и настройки Windows Terminal |
| `selftest` | встроенные проверки с отрицательными контролями |
| `config [get \| set КЛЮЧ ЗНАЧЕНИЕ \| reset \| path]` | настройки, см. ниже |
| `install` / `uninstall` | см. выше (`install --no-at-logon` выключает восстановление при входе; `uninstall --scan` чистит и стандартные места) |
| `import DIR` | импорт записей из другого каталога состояния (старые записи преобразуются) |
| `hook`, `auto`, `resume КЛЮЧ`, `logon` | служебные: их вызывают хуки, блок профиля и восстановленные вкладки |

## Настройки

`%LOCALAPPDATA%\claude-wt-restore\config.json`, менять командой `claude-wt-restore config set КЛЮЧ ЗНАЧЕНИЕ`:

| Ключ | По умолчанию | Смысл |
|---|---|---|
| `auto_restore` | `true` | предлагать восстановление при открытии новой интерактивной вкладки |
| `auto_delay_seconds` | `4` | отсчёт перед восстановлением (Enter — сразу, N — пропустить, F — забыть) |
| `max_age_days` | `3` | более старые закрытые сессии автоматически не предлагаются (`restore --all` их видит) |
| `restore_placement` | `true` | возвращать окнам прежние положение / размер / развёрнутость |
| `placement_hold_ms` | `6000` | Windows Terminal сам двигает новое окно при запуске — положение удерживается столько миллисекунд |
| `language` | `auto` | `auto` (язык интерфейса Windows), `en`, `ru` |
| `default_shell` | `powershell` | оболочка восстановленной вкладки, если исходная неизвестна: `powershell`, `pwsh`, `cmd` |
| `after_exit` | `shell` | что делает восстановленная вкладка после выхода из Claude: `shell` — остаётся в папке, `close` — закрывается |
| `claude_command` | пусто | явный путь к Claude Code; пусто — тот exe, которым сессия была запущена, затем `PATH` |
| `logon_delay_seconds` | `15` | пауза после входа в Windows перед восстановлением (только `-AtLogon`) |
| `log_max_kb` | `1024` | размер журнала до ротации (`log.txt` → `log.1.txt`) |

`CLAUDE_WT_RESTORE_LANG=en|ru` меняет язык для одного вызова; `CLAUDE_WT_RESTORE_HOME` переносит всё состояние
(используется в тестах).

## Как это работает

```
 окно Windows Terminal (HWND)                          %LOCALAPPDATA%\claude-wt-restore\state\panes\<панель>.json
 +-- вкладка / панель (env WT_SESSION = id панели)      id сессии, папка, учётка, флаги, способ запуска,
      +-- powershell / pwsh / cmd                       оболочка, pid claude + время создания, окно, положение
           +-- claude.exe  --хуки-->  claude-wt-restore.exe hook  ------------^
```

1. **Запись.** Claude Code вызывает `claude-wt-restore.exe hook` на `SessionStart`, `UserPromptSubmit`, `Stop` и
   `SessionEnd`. Хук находит процесс Claude среди предков, читает его командную строку (чтобы повторить флаги;
   безоконные запуски `claude -p` пропускаются) и находит окно терминала: подключается к консоли процесса Claude —
   в Windows Terminal владелец этого консольного окна и есть окно терминала, поэтому окно определяется верно даже при
   многих открытых окнах. Положение окна обновляется при каждом сообщении и ответе и ещё раз в момент закрытия окна.
2. **Классификация.** `/exit` и выход из учётки присылают `SessionEnd` с «чистой» причиной — запись помечается
   закрытой. Закрытие окна убивает Claude (`SessionEnd` с причиной `other`) — запись остаётся; когда процесса нет
   (проверка по pid **и** времени создания, так что повторно выданный pid не считается живым), запись — «сирота».
3. **Восстановление.** Новая интерактивная вкладка запускает `auto` из блока профиля (никогда — в оболочках с
   `-Command`/`-File`, в скриптах и во вкладках, которые открывает сам инструмент). «Сироты» группируются по старому
   окну и открываются командой `wt.exe -w new new-tab -d <папка> claude-wt-restore.exe resume <панель> ; new-tab ...`.
   Каждая вкладка атомарно забирает свою запись (переименованием — две вкладки не продолжат одну сессию),
   восстанавливает `CLAUDE_CONFIG_DIR`, запускает Claude с `--resume <id>` и сохранёнными флагами, а после выхода из
   Claude — исходную оболочку в этой папке. Новое окно ставится на сохранённое место и удерживается там несколько
   секунд, потому что Windows Terminal при запуске сам расставляет новые окна.
4. **При входе в Windows** (по желанию) безоконный `claude-wt-restore-logon.exe` ждёт несколько секунд и
   восстанавливает всех «сирот». Это отдельный явный выбор, `auto_restore` на него не влияет; отключается
   командой `claude-wt-restore install --no-at-logon`.

## Ограничения

* **Только Windows Terminal.** Сессии в conhost, VS Code и других терминалах не восстанавливаются (Claude, унаследовавший
  `WT_SESSION`, но работающий не в окне Windows Terminal, записывается отдельно и запись вкладки не перетирает).
* **Разделённые панели возвращаются вкладками.** Windows Terminal не даёт снаружи прочитать раскладку панелей окна,
  поэтому надёжно восстановить разделение нельзя; каждая панель становится отдельной вкладкой того же окна.
* **Порядок вкладок — порядок открытия.** Вкладки, переставленные перетаскиванием, вернутся в порядке, в котором их открывали.
* **Восстанавливаются только вкладки с Claude Code.** Собственная настройка Windows Terminal
  `"firstWindowPreference": "persistedWindowLayout"` восстанавливает всё; вместе получится по две копии сессий —
  `doctor` об этом предупреждает.
* **Папка должна существовать** — Claude Code хранит сессии по папкам. Если её удалили, вкладка откроется в папке
  профиля пользователя, и `--resume` может не найти сессию.
* Сессия без единого сообщения пропускается (`empty`) — продолжать нечего.
* Claude Code может читать хуки только при запуске: сессии, запущенные до установки, записываются при следующем сообщении.
* Восстановленные вкладки работают с обычными (не повышенными) правами.

## Приватность и безопасность

* Хранится только локально: id сессии, путь к журналу (без содержимого), папка, `CLAUDE_CONFIG_DIR`, сохраняемые флаги,
  pid и время создания процесса Claude, дескриптор окна, его положение и заголовок. **Текст диалогов не читается и не
  хранится.** Флаги вроде `--append-system-prompt` — часть командной строки и сохраняются как есть.
* exe не обращается к сети. Только `install.ps1` скачивает файлы релиза с GitHub по HTTPS и сверяет их с
  `SHA256SUMS.txt`.
* Хуки работают с вашими правами. Инструмент читает командные строки только своих процессов-предков (чтобы найти
  Claude Code и его флаги), но не посторонних процессов.
* Записи сессий, завершённых через `/exit`, и устаревшие удаляются через 7 дней, забранные — через 14 дней.

## Частые вопросы

**Сессии открываются дважды.** Windows Terminal восстанавливает свою раскладку (`firstWindowPreference`). Поставьте
`defaultProfile` или отключите автоматическое предложение: `claude-wt-restore config set auto_restore false`
(ручной `claude-restore` продолжит работать).

**Как не восстанавливать конкретную сессию?** Завершите её через `/exit` или выполните потом `claude-forget`.

**Не нужен отсчёт.** `config set auto_delay_seconds 0` — восстанавливать сразу, `config set auto_restore false` —
не предлагать.

**Ничего не восстановилось.** `claude-wt-restore doctor` и `claude-wt-restore list` покажут, что записано и почему
(например `too-old`, `no-window`). Журнал — `%LOCALAPPDATA%\claude-wt-restore\log.txt`.

**Несколько учётных записей Claude?** Поддерживаются: каждая сессия хранит свой `CLAUDE_CONFIG_DIR`; установщик сам
находит каталоги `~/.claude*`, другие добавляются через `-ConfigDir`.

**Claude Code поставлен через npm?** Поддерживается: записывается и повторяется исходный запуск `node.exe ...\cli.js`.

## Сборка из исходников

```powershell
cargo test --release
cargo build --release                  # target\release\claude-wt-restore.exe, claude-wt-restore-logon.exe
.\scripts\build-release.ps1            # тесты + сборка + dist\ с SHA256SUMS.txt
.\scripts\build-msi.ps1                # dist\claude-wt-restore-x64.msi (WiX Toolset v5, см. начало скрипта)
.\scripts\install.ps1 -FromDir dist    # установить свою сборку
python tests\e2e\install_check.py target\release\claude-wt-restore.exe   # установка/удаление в песочнице
python tests\e2e\e2e.py --dir C:\work\cwr-a --dir2 C:\work\cwr-b         # настоящие окна и Claude (см. начало файла)
```

## Лицензия

[MIT](LICENSE). Проект не связан с Anthropic и Microsoft. «Claude» — товарный знак Anthropic.
