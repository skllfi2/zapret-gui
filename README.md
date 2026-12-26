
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

## Состояние реализации

**Этап 1 завершён**: создан скелет проекта с модульной структурой.

### Что реализовано

- ✅ `Cargo.toml` с зависимостями `rune`, `anomaly-rune-ui`, `windows-rs`
- ✅ `src/main.rs` — точка входа
- ✅ `src/app.rs` — состояние приложения (`AppState`)
- ✅ `src/zapret/` — модуль управления zapret:
  - `process.rs` — `ProcessAdapter` для запуска `winws2.exe`
  - `service.rs` — `ServiceAdapter` для `sc create/delete/query`
  - `strategy.rs` — перечисление стратегий (general, ALT, FAKE)
- ✅ `src/config/lists.rs` — `UserLists` для чтения/записи `list-*.txt`
- ✅ `src/diagnostics.rs` — запуск `netsh`/`ipconfig`/`service.bat`
- ✅ `src/ui/` — модули интерфейса (заглушки):
  - `main_view.rs` — список стратегий, статус службы
  - `settings_view.rs` — редактирование user-листов
  - `logs_view.rs` — буфер логов
  - `components.rs` — переиспользуемые компоненты
- ✅ `build.rs` — копирование `bin/` и `lua/` из `zapret/` в output
- ✅ `zapret/README.md` — инструкция по заполнению бинарниками

### Следующие этапы

2. **Интеграция Rune** — заменить заглушки на настоящий Rune UI (`rune::El`, `view()`, `poll()`)
3. **Интеграция `anomaly-rune-ui`** — использовать `Paint`, `SettingsRow`, `SettingsSection`, `page()`
4. **Подключение `ProcessAdapter`** — реально запускать `winws2.exe` и перехватывать вывод
5. **Подключение `ServiceAdapter`** — реально устанавливать/удалять службу через `sc.exe`
6. **UI: главная панель** — список стратегий, кнопки Install/Remove/Start/Stop, индикатор статуса
7. **UI: логи** — перехват stdout/stderr в текстовое поле
8. **UI: настройки** — редактирование user-листов и hosts
9. **Диагностика** — кнопка "Run Diagnostics", вывод результатов

### Требуется от пользователя

Для полноценной работы необходимо заполнить папку `zapret/` бинарниками из
[flowseal/zapret-discord-youtube](https://github.com/flowseal/zapret-discord-youtube/releases/latest):

```bash
# Скачать и распаковать релиз в zapret/
# Или клонировать репозиторий:
git clone https://github.com/flowseal/zapret-discord-youtube.git temp
cp -r temp/bin zapret/
cp -r temp/lua zapret/
cp temp/list-*.txt zapret/
cp temp/ipset-*.txt zapret/
cp -r temp/utils zapret/
rm -rf temp
```

## Откат

Все этапы фиксируются коммитами. Если на каком-то этапе нужно вернуться назад —
`git revert <commit>` или `git checkout <commit> -- <path>`.

