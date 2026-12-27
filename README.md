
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

✅ **Этап 2 завершён**: интеграция Rune UI с `anomaly-rune-ui`.

Создано базовое окно (800x600) с секциями:
- Статус службы (установлена/запущена) с переключателем
- Права администратора
- Активная стратегия

3. **Подключение `ProcessAdapter`** — реально запускать `winws2.exe` и перехватывать вывод
4. **Подключение `ServiceAdapter`** — реально устанавливать/удалять службу через `sc.exe`
5. **UI: главная панель** — список стратегий, кнопки Install/Remove/Start/Stop, индикатор статуса
6. **UI: логи** — перехват stdout/stderr в текстовое поле
7. **UI: настройки** — редактирование user-листов и hosts
8. **Диагностика** — кнопка "Run Diagnostics", вывод результатов

### Бинарники zapret

✅ **Установлены** из релиза [flowseal/zapret-discord-youtube 2.0.0](https://github.com/Flowseal/zapret-discord-youtube/releases/tag/2.0.0):

```
zapret/
├── bin/
│   ├── winws2.exe (657 KB)
│   ├── WinDivert.dll (47 KB)
│   ├── WinDivert64.sys (94 KB)
│   ├── cygwin1.dll
│   └── *.bin (fake packets для стратегий)
├── lua/
│   ├── zapret-lib.lua (96 KB)
│   ├── zapret-antidpi.lua (53 KB)
│   └── *.lua (остальные скрипты)
├── lists/
│   ├── list-general.txt
│   ├── list-exclude.txt
│   ├── ipset-all.txt
│   └── ipset-exclude.txt
├── utils/
├── general.bat
├── service.bat
└── general (ALT).bat, general (FAKE TLS AUTO).bat, etc.
```

Файлы добавлены в `.gitignore` и не коммитятся в репозиторий.

## Откат

Все этапы фиксируются коммитами. Если на каком-то этапе нужно вернуться назад —
`git revert <commit>` или `git checkout <commit> -- <path>`.

