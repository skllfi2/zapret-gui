# Research: Анализ оригинального zapret-discord-youtube

## Вопрос
Какой функционал есть в оригинальном проекте и чего не хватает в нашем GUI?

## Источники
1. `zapret/service.bat` — основной скрипт управления
2. `zapret/general*.bat` — скрипты запуска стратегий
3. Официальная документация: https://github.com/Flowseal/zapret-discord-youtube

## Найденная информация

### 1. Структура service.bat

#### MENU опции:
```batch
:: SERVICE
1. Install Service
2. Remove Services
3. Check Status

:: SETTINGS
4. Game Filter            [enabled/disabled]
5. IPSet Filter           [enabled/disabled]
6. Auto-Update Check      [enabled/disabled]
7. YouTube WS             [mode]
8. Replace Active Fakes

:: UPDATES
9. Update IPSet List
10. Update Hosts File
11. Check for Updates
```

#### Функции:
- `:test_service zapret soft` — проверка статуса службы
- `:tcp_enable` — включение TCP
- `:game_switch_status` — переключение Game Filter
- `:ipset_switch_status` — переключение IPSet Filter
- `:youtube_ws_status` — статус YouTube WS
- `:check_updates_switch_status` — статус автообновления
- `:get_strategy_name` — получение текущей стратегии из реестра
- `:load_user_lists` — загрузка пользовательских списков
- `:service_check_updates` — проверка обновлений

### 2. Game Filter

**Что делает:**
- Включает/выключает фильтр для игрового трафика
- Игровой трафик = UDP и TCP порты > 1023
- Полезно для игр, которые конфликтуют с zapret

**Как работает:**
```batch
:game_switch_status
if "%GameFilterStatus%"=="enabled" (
    set "GameFilterStatus=disabled"
) else (
    set "GameFilterStatus=enabled"
)
```

**Реализация в winws2.exe:**
- Параметр `--game-filter` или类似
- Фильтрует пакеты по портам

### 3. IPSet Filter

**Что делает:**
- Фильтрует трафик по IP наборам из `ipset-all.txt`
- Полезно для блокировки/разблокировки конкретных IP

**Как работает:**
```batch
:ipset_switch_status
if "%IPsetStatus%"=="enabled" (
    set "IPsetStatus=disabled"
) else (
    set "IPsetStatus=enabled"
)
```

**Реализация:**
- Читает `ipset-all.txt`
- Передаёт IP в winws2.exe через параметр

### 4. Auto-Update Check

**Что делает:**
- Автоматически проверяет обновления zapret
- Можно включить/выключить

**Как работает:**
```batch
if exist "%~dp0utils\check_updates.enabled" (
    call :service_check_updates soft
)
```

**Реализация:**
- Проверяет файл `utils/check_updates.enabled`
- Запускает `service check_updates`

### 5. YouTube WS

**Что делает:**
- WebSocket для YouTube
- Улучшает работу с YouTube

**Режимы:**
- Разные режимы работы WebSocket
- Настраивается в service.bat

### 6. Replace Active Fakes

**Что делает:**
- Заменяет активные фейки на другие из папки `bin`
- Полезно если текущий фейк перестал работать

**Как работает:**
- Читает список доступных фейков
- Заменяет активный на другой

### 7. Update IPSet List

**Что делает:**
- Обновляет `ipset-all.txt` из репозитория

**Как работает:**
```batch
:ipset_switch_status
:: Загружает актуальный список из GitHub
```

### 8. Update Hosts File

**Что делает:**
- Обновляет hosts файл для починки веб-версии Telegram
- Обновляет hosts для голосового чата Discord

**Как работает:**
- Копирует специальные записи в hosts
- Требует прав администратора

### 9. Run Tests

**Что делает:**
- Запускает тесты конфигурации через PowerShell
- Проверяет работоспособность стратегий

**Как работает:**
```batch
:run_tests
start "" powershell -NoProfile -ExecutionPolicy Bypass -File "%~dp0utils\test zapret.ps1"
```

## Выводы

### Отсутствующий функционал в нашем GUI:

1. **Game Filter** — нужно добавить переключатель
2. **IPSet Filter** — нужно добавить переключатель
3. **Auto-Update Check** — нужно добавить переключатель
4. **YouTube WS** — нужно добавить выбор режима
5. **Replace Active Fakes** — нужно добавить кнопку
6. **Update IPSet List** — нужно добавить кнопку
7. **Update Hosts File** — нужно добавить кнопку
8. **Check for Updates** — нужно добавить кнопку
9. **Run Tests** — нужно добавить кнопку

### Приоритеты реализации:

**Критично (P0):**
- Редактирование списков (сейчас только чтение)
- Game Filter
- IPSet Filter

**Важно (P1):**
- Update IPSet List
- Update Hosts File
- Auto-Update Check

**Желательно (P2):**
- YouTube WS
- Replace Active Fakes
- Run Tests

## Источники
- `zapret/service.bat` (локальная копия)
- https://github.com/Flowseal/zapret-discord-youtube
- Официальная документация проекта
