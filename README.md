# Zapret GUI

Нативное Windows-приложение на **Rust + [Rune](https://github.com/anomalyco/rune) + [anomaly-rune-ui](https://github.com/anomalyco/anomaly-rune-ui) + windows-rs** — графическая оболочка для обхода DPI-блокировок на базе [zapret](https://github.com/bol-van/zapret) (сборка бинарников: [flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)).

![Zapret GUI](docs/screenshot.png)

Интерфейс повторяет стиль OpenCode Desktop: titlebar с кнопками окна и правами администратора, сайдбар с закреплёнными внизу «Настройками» и «О программе», тёмная и светлая темы.

## Возможности

- **Служба zapret** — установка/переустановка/удаление, запуск/остановка, живой статус (пилюля на строке «Служба»).
- **Права администратора** — индикатор и кнопка мгновенного повышения (UAC) прямо в titlebar.
- **Стратегии обхода** — все `general*.bat` из каталога приложения (24 штуки) с **реальным парсингом командной строки winws2** (подстановки Game Filter и YouTube WS, как в оригинальном `service.bat`); поиск по имени, панель с фактической командой выбранной стратегии, запуск/остановка, чтение стратегии из реестра.
- **Фильтры и режимы** — Game Filter (Выкл/TCP/UDP/TCP+UDP), IPSet-фильтр, профиль YouTube WebSocket (Выкл/ws-fake/ws-disorder/ws-disorder2) — выбор из оригинальных меню `service.bat`.
- **Диагностика** — 18 проверок только для чтения (BFE, прокси, TCP timestamps, Adguard, Killer, Intel, Check Point, SmartByte, кириллица в пути, OneDrive, WinDivert, VPN, DNS-over-HTTPS, hosts, конфликтующие обходы, кэши Discord) — отчёт без изменений системы; деструктивные очистки оригинала выводятся командами для ручного выполнения.
- **Проверка стратегий** (на странице «Стратегии», между выбором и запуском) — нативный порт интерактивной `utils/test zapret.ps1` из оригинала: два вида тестов (стандартные HTTP/1.1+TLS 1.2/1.3+ping по целям из `utils/targets.txt`; DPI — замер «freeze» на 16-20 КБ по suite [dpi-checkers](https://github.com/hyperion-cs/dpi-checkers)), прогон по всем стратегиям или выбранной, аналитика и «лучшая стратегия», отчёт-файл как в оригинале. Нужны права администратора (служба и winws2 останавливаются на время теста и запускаются обратно).
- **Активные фейки** — оригинальная функция `Replace Active Fakes` (`service.bat`): активные десинхрон-блобы `ACTIVE_DISCORD_UDP.bin` / `ACTIVE_GAME_UDP.bin` (стратегии ссылаются на них как `blob=ACTIVE_DISCORD/ACTIVE_GAME`) сопоставляются с остальными `.bin` в `bin/` по SHA256, и любой из них можно заменить выбранным файлом — новый паттерн вступит в силу при следующем запуске стратегии или переустановке службы.
- **Списки** — отдельная секция в «Настройках»: редактирование `list-general.txt`, `list-exclude.txt`, `ipset-all.txt`, обновление IPSet и hosts (результат — тостом). Обновление hosts **не затирает файл целиком**: управляемые записи (Telegram web, Discord voice) пишутся маркер-блоком `# BEGIN/END Zapret GUI managed entries`, остальные ваши записи сохраняются, повторное обновление заменяет блок на месте.
- **Обновления бинарников** — проверка релизов Flowseal с верификацией SHA256 (digest из GitHub API); перед обновлением служба останавливается, после — перезапускается. Переключатель «Автообновление» запускает фоновую проверку при старте приложения. Механизм self-update самого GUI готов (репозиторий релизов не опубликован).
- **Журнал событий** — внутри «Настроек»: очистка, копирование в буфер.
- **О программе** — сведения о системе (ОС с определением Windows 10/11 по номеру сборки, версии, путь установки), ссылки на проекты, текущий статус.
- **«Стиль Windows 11» (Mica)** — опциональное оформление во «Настройках → Программа»: системный материал Mica виден сквозь titlebar, сайдбар и панель, акцентный цвет читается из реестра Windows, переключается мгновенно без перезапуска приложения (окно не пересоздаётся). Требует Windows 11 22H2+; на других системах и при выключенном стиле — стандартная непрозрачная тема (архитектура — `docs/adr/0003-win11-style-mica.md`).

## Требования

- Windows 10/11 x64
- Права администратора — для установки/остановки службы и замены бинарников
- Rust (актуальный stable, MSVC-тулчейн) — только для сборки

## Установка

### Готовый установщик (рекомендуется)

`setup.exe` (self-extracting, формат `RNWINSETUP_V1` от [rune-update](https://github.com/anomalyco/rune/tree/fe9b5cf/crates/rune-update))
становит приложение в `%LOCALAPPDATA%\Programs\Zapret GUI` **вместе с бинарниками zapret** —
самодостаточная установка без ручных шагов:

- ярлык в Пуске и запись в «Приложения и компоненты» (удаление — оттуда же, приложение
  само и есть свой деинсталлятор: `--uninstall`);
- настройки живут в `%APPDATA%\Zapret GUI` — переустановка и обновления их не трогают;
- URL-схема `zapret-gui://` и identity toast-уведомлений регистрируются при установке.

Сборка установщика (нужен установленный [`rune`](https://github.com/anomalyco/rune) CLI):

```powershell
powershell -ExecutionPolicy Bypass -File tools\make-setup.ps1          # release
powershell -ExecutionPolicy Bypass -File tools\make-setup.ps1 -Debug   # debug-бинарник
```

Готовый файл — `target\release\bundle\zapret-gui-windows-x86_64-setup.exe`.

### Релиз

`tools\make-release.ps1` собирает GitHub-релиз сразу с **двумя** ассетами для self-update:

```powershell
powershell -ExecutionPolicy Bypass -File tools\make-release.ps1              # тег v<версия из Cargo.toml>
powershell -ExecutionPolicy Bypass -File tools\make-release.ps1 -Tag v0.2.0  # явный тег
```

Публикуются `zapret-gui.exe` (голый бинарник) и `zapret-gui-windows-x86_64-setup.exe`
(установщик). Нужны `cargo`, CLI [`rune`](https://github.com/anomalyco/rune) и авторизованный `gh`.

**Self-update GUI** — «Настройки → Программа → Проверить» опрашивает релизы `skllfi2/zapret-gui`
(неблокирующе, с таймаутом 15 с; пока релизов нет — честный ответ «релизов пока нет»). Способ
обновления зависит от типа копии: **установленная** (рядом с exe есть receipt `install.json`)
передаётся установщику (`--install-windows` — он закрывает старую копию, подменяет корень и
перезапускает); **копия из дерева сборки** — подмена exe на лету (rename-swap) и перезапуск.
Оба пути с верификацией SHA256 по digest из GitHub.

### Из исходников

1. **Положите бинарники zapret в каталог `zapret/`** — они не коммитятся в git. Скачайте релиз
   [flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube/releases/latest)
   и распакуйте `bin/`, `lua/`, списки и `utils/` по инструкции в [`zapret/README.md`](zapret/README.md).
2. Соберите проект:

   ```powershell
   cargo build --release
   ```

   `build.rs` копирует `bin/`, `lua/`, `lists/`, `utils/` и все `general*.bat` рядом с исполняемым
   файлом — `target\release\zapret-gui.exe` становится самодостаточным каталогом (zapret root).
3. Запустите `target\release\zapret-gui.exe`.

При первом запуске нажмите **«Повысить права»** в titlebar (UAC) — без администратора служба
не установится и не перезапустится. Стратегии, статусы и диагностика работают и без
администратора; Elevated-режим нужен для службы.

## Горячие клавиши

| Комбинация | Действие |
|------------|----------|
| `Ctrl+1` | Служба |
| `Ctrl+2` | Стратегии |
| `Ctrl+3` / `Ctrl+5` | Настройки (журнал событий — внутри) |
| `Ctrl+4` | Диагностика |
| `Ctrl+6` | О программе |
| `Ctrl+R` | Обновить статусы |
| `Ctrl+K` | Палитра команд (переходы, действия) |
| `Ctrl+Alt+T` | Переключить тему (Light/Dark) |

## Архитектура: обёртка, а не порт

Репозиторий zapret остаётся «источником истины» и используется **как есть** — бинарники, Lua-скрипты
и списки не модифицируются. Логика оригинального `service.bat` вызывается через `sc.exe`, `reg.exe`,
`netsh` и напрямую `winws2.exe`; на Rust написана только GUI-оболочка:

| Модуль | Отвечает за |
|--------|-------------|
| `src/app.rs` | Состояние приложения и вся логика: служба, стратегии, диагностика, обновления, UAC |
| `src/zapret/process.rs` | Неблокирующий запуск `winws2.exe` с реальными аргументами |
| `src/zapret/service.rs` | `sc.exe create/delete/query/start/stop` (ошибки sc читаются из stdout) |
| `src/zapret/strategy.rs` | Перечисление `general*.bat` и парсинг командной строки winws2 (порт picker'а `service.bat`) |
| `src/zapret/settings.rs` | Game Filter и YouTube WS — оригинальные `utils\*.enabled` |
| `src/config/` | Пользовательские списки и настройки (персист темы, раздела) |
| `src/diagnostics.rs` | 18 read-only проверок + чистые парсеры выводимых инструментов |
| `src/updater.rs` | Обновление бинарников (Flowseal releases, SHA256, version.txt) и GUI self-update |
| `src/ui/views.rs` | Все экраны: titlebar, SettingsShell, стратегии, настройки, диагностика, «О программе» |

## Структура репозитория

```
├── src/            # исходники (lib + bin)
├── tests/          # интеграционные тесты (83 теста суммарно)
├── build.rs        # копирование бинарников zapret/ рядом с exe
├── zapret/         # бинарники zapret (в git не попали — см. zapret/README.md)
├── docs/           # ADR, исследования, сравнение с оригиналом, аудит UI, скриншот
├── GLOSSARY.md     # глоссарий предметной области
└── UI_AUDIT.md     # аудит интерфейса
```

## Разработка

```powershell
cargo build          # debug-сборка
cargo test           # 83 теста: lib, app, config, diagnostics, strategy, ui
```

UI-слой — git-pinned ревизии `rune` и `anomaly-rune-ui` (см. `Cargo.toml`); компоненты (SettingsShell,
NavItem, Segmented, StatusPill, ModalPanel, CommandPalette) берутся из `anomaly-rune-ui` без форков.

## Лицензия

[MIT](LICENSE) — на код GUI. Бинарники zapret и скрипты принадлежат своим проектам
([bol-van/zapret](https://github.com/bol-van/zapret),
[Flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube)) и в репозиторий не включаются.

## Благодарности

- [bol-van/zapret](https://github.com/bol-van/zapret) — оригинальный обход DPI
- [Flowseal/zapret-discord-youtube](https://github.com/Flowseal/zapret-discord-youtube) — готовые сборки winws2/WinDivert
- [anomalyco/rune](https://github.com/anomalyco/rune) и [anomalyco/anomaly-rune-ui](https://github.com/anomalyco/anomaly-rune-ui) — UI-фреймворк и компоненты
