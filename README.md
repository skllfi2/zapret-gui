
# zapret-discord-youtube GUI (Rune)

Нативное Windows-приложение на **Rune + anomaly-rune-ui + windows-rs**, которое управляет
обходом блокировок Discord/YouTube/Telegram из репозитория
[flowseal/zapret-discord-youtube](https://github.com/flowseal/zapret-discord-youtube).

## Архитектура: обёртка, а не порт

Исходный репозиторий zapret остаётся «источником истины» и используется **как есть**:

- `bin/` — `winws2.exe`, `WinDivert.dll`, `WinDivert64.sys` — берутся без изменений.
- `lua/` — скрипты стратегий — берутся без изменений.
- `list-*.txt`, `ipset-*.txt`, `utils/targets.txt` — списки доменов/IP — читаются и пишутся как есть.
- Логика `service.bat` (Install/Remove/Start/Stop, диагностика, обновление hosts) — вызывается из Rust
  через `std::process::Command`, не переносится на Rust.

На Rust пишется только GUI-оболочка:

| Модуль | Отвечает за |
|--------|-------------|
| `zapret::process` | Запуск `winws2.exe`, перехват stdout/stderr |
| `zapret::service` | `sc create/delete/query`, установка/удаление службы |
| `config::lists` | Чтение/запись `list-*-user.txt`, `ipset-*.txt`, hosts |
| `ui::main_view` | Список стратегий, кнопки Install/Remove/Start/Stop, статус службы |
| `ui::settings_view` | Редактирование user-листов и hosts |
| `ui::logs_view` | Логи дочерних процессов |
| `diagnostics` | Запуск `netsh` / `ipconfig` / `service.bat → Run Diagnostics` |

## Стек

- **Rune** — нативный GPU-интерфейс (git-pinned, rev `dev`).
- **anomaly-rune-ui** — страница настроек, переключатели, модалки, палитра команд.
- **windows-rs** — Win32 API там, где `Command` недостаточно.
- **Rust 1.101.0**, MSVC-тулчейн (Windows).

## Состояние (Plan mode)

Репозиторий инициализирован, созданы `GLOSSARY.md` и два ADR. Реализация ещё не начата —
будем добавлять модули по этапам:

1. Скелет Rune-приложения (`Cargo.toml`, `src/main.rs`).
2. `ProcessAdapter` + `ServiceAdapter`.
3. `UserLists` (чтение/запись конфигов).
4. `MainView` — стратегии, кнопки, индикатор статуса.
5. `LogsView` — перехват вывода.
6. `SettingsView` — редактирование списков.
7. `Diagnostics` — системные проверки.
8. `build.rs` — копирование `bin/` и `lua/` рядом с `.exe`.

## Откат

Все этапы фиксируются коммитами. Если на каком-то этапе нужно вернуться назад —
`git revert <commit>` или `git checkout <commit> -- <path>`.

