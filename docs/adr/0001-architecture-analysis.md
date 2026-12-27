# ADR-0001: Архитектурный анализ Zapret GUI

## Статус
Принято

## Контекст
Необходимо проанализировать архитектуру приложения с точки зрения глубины модулей, их интерфейсов и тестируемости. Приложение должно соответствовать оригинальному funcionalу zapret-discord-youtube.

## Решение

### Анализ модулей по principle "Deep vs Shallow"

#### 1. AppState (Глубина: 7/10)
**Интерфейс:**
```rust
pub struct AppState {
    pub active_section: Section,
    pub active_strategy: Option<String>,
    pub service_installed: bool,
    pub service_running: bool,
    pub is_admin: bool,
    // ... поля для списков и логов
}
```

**Реализация:**
- Управление состоянием UI
- Координация между адаптерами
- Автообновление статусов

**Оценка:** Глубина средняя. Интерфейс простой, но реализация координирует много адаптеров. Можно улучшить, вынеся бизнес-логику в отдельные модули.

**Рекомендация:** Вынести логику управления службой в `ServiceManager`, логику стратегий в `StrategyManager`.

---

#### 2. ServiceAdapter (Глубина: 9/10) ✅
**Интерфейс:**
```rust
impl ServiceAdapter {
    pub fn install_service(service_name: &str, bin_path: &str, args: &str) -> Result<(), ServiceError>
    pub fn remove_service(service_name: &str) -> Result<(), ServiceError>
    pub fn query_service(service_name: &str) -> Result<ServiceStatus, ServiceError>
    pub fn start_service(service_name: &str) -> Result<(), ServiceError>
    pub fn stop_service(service_name: &str) -> Result<(), ServiceError>
}
```

**Реализация:**
- Вызовы `sc.exe` для управления службами
- Парсинг вывода `sc query`
- Обработка ошибок

**Оценка:** Глубокий модуль. Маленький интерфейс (5 методов), сложная реализация (вызовы WinAPI, парсинг). Отлично спроектирован.

---

#### 3. ProcessAdapter (Глубина: 8/10)
**Интерфейс:**
```rust
impl ProcessAdapter {
    pub fn run_strategy(&self, args: &[String]) -> Result<ProcessOutput, ProcessError>
    pub fn spawn_strategy(&self, args: &[String]) -> Result<Child, ProcessError>
    pub fn run_service_bat(&self, command: &str) -> Result<ProcessOutput, ProcessError>
}
```

**Реализация:**
- Запуск `winws2.exe` с параметрами
- Перехват stdout/stderr
- Управление процессами

**Оценка:** Хорошая глубина. Интерфейс простой, реализация скрывает сложность управления процессами.

**Рекомендация:** Добавить метод `kill_strategy()` для принудительной остановки.

---

#### 4. UserLists (Глубина: 6/10) ⚠️
**Интерфейс:**
```rust
impl UserLists {
    pub fn read_list(&self, name: &str) -> Result<String, ConfigError>
    pub fn write_list(&self, name: &str, content: &str) -> Result<(), ConfigError>
    pub fn append_to_list(&self, name: &str, line: &str) -> Result<(), ConfigError>
    pub fn list_files(&self) -> Result<Vec<String>, ConfigError>
}
```

**Реализация:**
- Чтение/запись файлов
- Управление путями

**Оценка:** Поверхностный модуль. Интерфейс почти так же сложен, как реализация. Нет валидации, нет кэширования.

**Рекомендация:** Добавить валидацию формата списков, кэширование, метод `edit_list()` для UI.

---

#### 5. Diagnostics (Глубина: 5/10) ⚠️
**Интерфейс:**
```rust
impl Diagnostics {
    pub fn reset_winsock() -> Result<String, DiagnosticsError>
    pub fn reset_ip() -> Result<String, DiagnosticsError>
    pub fn flush_dns() -> Result<String, DiagnosticsError>
    pub fn run_service_diagnostics(bin_path: &str) -> Result<String, DiagnosticsError>
}
```

**Реализация:**
- Вызовы `netsh`, `ipconfig`
- Парсинг вывода

**Оценка:** Поверхностный модуль. Каждый метод — просто вызов команды. Нет агрегации результатов, нет анализа.

**Рекомендация:** Добавить метод `run_full_diagnostics()` который запускает все проверки и возвращает агрегированный отчёт.

---

### Seam анализ (точки изменения поведения)

#### Seam 1: Адаптеры служб
**Где:** `ServiceAdapter` изолирует вызовы `sc.exe`
**Что можно менять:** Версия Windows, способ управления службами
**Тестируемость:** Можно создать mock `ServiceAdapter` для тестов

#### Seam 2: Адаптеры процессов
**Где:** `ProcessAdapter` изолирует запуск `winws2.exe`
**Что можно менять:** Путь к бинарникам, параметры запуска
**Тестируемость:** Можно создать mock `ProcessAdapter`

#### Seam 3: Хранилище списков
**Где:** `UserLists` изолирует файловые операции
**Что можно менять:** Формат хранения (файлы → база данных)
**Тестируемость:** Можно создать in-memory реализацию

**Проблема:** Нет seam для UI! Вся UI-логика в `main.rs`, нельзя тестировать без запуска приложения.

**Рекомендация:** Вынести UI-логику в отдельный модуль `ui::views` с интерфейсом `ViewAdapter`.

---

### Тестируемость

#### Что тестируется хорошо:
- ✅ `ServiceAdapter` — можно мокать `sc.exe`
- ✅ `ProcessAdapter` — можно мокать `winws2.exe`
- ✅ `UserLists` — можно использовать temp目录
- ✅ `AppState` — можно тестировать логику без UI

#### Что тестируется плохо:
- ❌ UI — вся логика в `main.rs`, нельзя тестировать
- ❌ Диагностика — нет агрегации результатов
- ❌ Стратегии — нет валидации параметров

**Рекомендация:** 
1. Вынести UI в отдельный модуль
2. Добавить интерфейсы для тестирования
3. Использовать dependency injection

---

### Соответствие оригинальному funcionalу

#### Реализовано (40%):
- ✅ Управление службой
- ✅ Запуск стратегий
- ✅ Диагностика (базовая)
- ✅ Логи

#### Отсутствует (60%):
- ❌ Game Filter
- ❌ IPSet Filter
- ❌ Auto-Update Check
- ❌ YouTube WS
- ❌ Replace Active Fakes
- ❌ Update IPSet List
- ❌ Update Hosts File
- ❌ Check for Updates
- ❌ Run Tests
- ❌ Редактирование списков

**Приоритет реализации:**
1. **Критично:** Редактирование списков, Game Filter, IPSet Filter
2. **Важно:** Update IPSet List, Update Hosts File, Auto-Update Check
3. **Желательно:** YouTube WS, Replace Active Fakes, Run Tests

---

## Последствия

### Позитивные:
- ✅ Глубокие модули для служб и процессов
- ✅ Хорокая тестируемость адаптеров
- ✅ Чёткие seam точки

### Негативные:
- ⚠️ Поверхностные модули для списков и диагностики
- ⚠️ Нет seam для UI
- ⚠️ Только 40% функционала оригинала

### Действия:
1. Вынести UI в отдельный модуль
2. Углубить `UserLists` и `Diagnostics`
3. Реализовать недостающий функционал
4. Добавить тесты для UI

## Альтернативы

### Альтернатива 1: Переписать на Tauri
**Плюсы:** Лучшая UI экосистема, больше компонентов
**Минусы:** Потеря нативности, сложнее интеграция с Windows API
**Вердикт:** Не стоит, текущая архитектура на Rune достаточна

### Альтернатива 2: Использовать opencode-ui
**Плюсы:** Готовые компоненты из OpenCode
**Минусы:** Сложные зависимости, не совместимо с нашей версией Rune
**Вердикт:** Не стоит, лучше писать свои компоненты

### Альтернатива 3: Оставить как есть
**Плюсы:** Быстрее, меньше кода
**Минусы:** Не соответствует оригинальному функционалу
**Вердикт:** Не стоит, нужно completar функционал
