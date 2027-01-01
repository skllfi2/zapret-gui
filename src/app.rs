use std::process::{Child, Command};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use rune::{AppHandle, TextEdit, Tx};
use anomaly_rune_ui::{
    PickerState, Toast, ToastHost, ConfirmState, PaletteState, SidebarState, ShellStyle,
};
#[cfg(windows)]
use crate::updater_ui::AppUpdater;
use crate::sound::{SoundService, UiSound};

/// The two active fake blobs the strategies reference (`blob=ACTIVE_DISCORD` /
/// `blob=ACTIVE_GAME` in the general*.bat command lines); the original's
/// "Replace Active Fakes" swaps their content with another .bin from `bin/`.
pub const ACTIVE_DISCORD_FAKE: &str = "ACTIVE_DISCORD_UDP.bin";
pub const ACTIVE_GAME_FAKE: &str = "ACTIVE_GAME_UDP.bin";

/// Markers wrapping the hosts block this app manages. Re-running the update
/// replaces the block in place; the user's own hosts entries are never touched.
/// Keep these stable — changing them would orphan an existing managed block and
/// a second one would be appended.
pub const HOSTS_BEGIN: &str = "# BEGIN Zapret GUI managed entries";
pub const HOSTS_END: &str = "# END Zapret GUI managed entries";
use crate::zapret::settings::{
    GameFilterMode, GameFilterSettings, YoutubeWsMode, game_filter_path, load_youtube_ws_mode,
    save_youtube_ws_mode, youtube_ws_path,
};
use crate::zapret::strategy::{Substitutions, list_strategies};
use crate::zapret::{ProcessAdapter, ServiceAdapter, Strategy};
use crate::config::{StartupPage, ThemeMode, UserLists, UserSettings};
use crate::diagnostics::{Diagnostics, DiagnosticsReport};
use crate::updater::{
    BinaryUpdater, ProgramUpdateStatus, ProgramUpdater, UpdateCheckStatus, BinaryUpdateInfo,
    StagedUpdate, is_owned_install,
};

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// The resolved dark state of the last rendered frame. Theme toggles
/// (Ctrl+Alt+T, the command palette) get no `Cx`, so "switch to the opposite
/// of what's on screen" reads this cache — `view` writes it every frame.
pub static RESOLVED_DARK: AtomicBool = AtomicBool::new(false);

/// The zapret root: the directory holding the exe — bin/, lists/, lua/, utils/ and
/// the strategy *.bat files (build.rs copies them all next to the binary).
pub fn zapret_root() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The zapret binaries version: version.txt next to the exe (written by the
/// binary updater on install), None when the binaries were placed manually and
/// no update ever ran — the About page then says so instead of inventing one.
pub fn zapret_binary_version() -> Option<String> {
    zapret_binary_version_from(&zapret_root())
}

/// [`zapret_binary_version`] over an explicit directory — the testable half.
pub fn zapret_binary_version_from(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join("version.txt"))
        .map(|v| v.trim().to_string())
        .ok()
        .filter(|v| !v.is_empty())
}

/// The value after the `REG_SZ` type marker on a `reg query` line (None when the
/// line carries none or the value is empty).
fn reg_sz_value(line: &str) -> Option<String> {
    let t = line.trim();
    let idx = t.to_lowercase().find("reg_sz")?;
    let value = t[idx + "reg_sz".len()..].trim();
    if value.is_empty() {
        None
    } else {
        Some(value.to_string())
    }
}

/// Parse a `reg query "HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion"` dump
/// into a human-readable OS line: "Windows 11 Pro · 25H2 · сборка 26300".
///
/// The build number decides Win10 vs Win11 (22000+ = Windows 11, Microsoft's
/// official boundary) — ProductName alone is unreliable: OEM and upgrade images
/// keep "Windows 10 Pro" on a 26xxx build. Whatever parts the dump carries join
/// with " · "; an empty dump yields "Windows" (the About page's fallback).
pub fn parse_os_info(reg_output: &str) -> String {
    let mut product = String::new();
    let mut display_version = String::new();
    let mut build: Option<u64> = None;
    for line in reg_output.lines() {
        let t = line.trim().to_lowercase();
        let value = reg_sz_value(line);
        if t.starts_with("productname") {
            product = value.unwrap_or_default();
        } else if t.starts_with("displayversion") {
            display_version = value.unwrap_or_default();
        } else if (t.starts_with("currentbuildnumber") || t.starts_with("currentbuild"))
            && build.is_none()
        {
            build = value.and_then(|v| v.trim().parse::<u64>().ok());
        }
    }
    if product.is_empty() && display_version.is_empty() && build.is_none() {
        return "Windows".to_string();
    }
    // Edition: ProductName minus the OS-name prefix; an unrecognized product
    // shape (Server builds, odd images) yields no edition — the OS name alone
    // carries the line, never a doubled "Windows 11 Windows …".
    let edition = product
        .strip_prefix("Windows 10 ")
        .or_else(|| product.strip_prefix("Windows 11 "))
        .unwrap_or("")
        .trim()
        .to_string();
    let os_name = match build {
        Some(b) if b >= 22000 => "Windows 11",
        Some(_) => "Windows 10",
        // No build number — trust ProductName's own OS-name prefix.
        None if product.starts_with("Windows 11") => "Windows 11",
        None if product.starts_with("Windows 10") => "Windows 10",
        None => "Windows",
    };
    let mut parts: Vec<String> = Vec::new();
    parts.push(if edition.is_empty() {
        os_name.to_string()
    } else {
        format!("{} {}", os_name, edition)
    });
    if !display_version.is_empty() {
        parts.push(display_version);
    }
    if let Some(b) = build {
        parts.push(format!("сборка {}", b));
    }
    parts.join(" · ")
}

/// The OS description, fetched once per process (the About page's row) — the
/// reg.exe query runs at most one time no matter how many states are built.
/// `main` warms it on a background thread, so by the time the About page (or
/// the test runner) reads it the cache is populated and the read never blocks
/// on the subprocess; a cold read costs one ~100-300 ms fetch on first use.
pub fn os_info_cached() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(fetch_os_info).clone()
}

/// Warm the OS-info cache from a background thread at startup: keeps the reg
/// query subprocess off the startup path (it used to run inside
/// `AppState::new`, costing a chunk of the pre-first-frame budget).
pub fn warm_os_info_cache() {
    let _ = os_info_cached();
}

/// Read the OS description (reg.exe, no console window): the About page's
/// "Операционная система" row. Falls back to "Windows" on any failure.
pub fn fetch_os_info() -> String {
    let key = r"HKLM\SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let mut cmd = Command::new("reg");
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.args(["query", key]).output() {
        Ok(output) if output.status.success() => {
            parse_os_info(&crate::console::decode_output(&output.stdout))
        }
        _ => "Windows".to_string(),
    }
}

/// Open a URL in the default browser (ShellExecuteExW "open") — the About
/// page's project links.
pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};
        use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
        use windows::core::PCWSTR;
        // Null-terminated wide buffer outliving the call (the PCWSTR tuple-struct
        // pattern from relaunch_as_admin).
        let wide: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        unsafe {
            let mut sei = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                lpVerb: windows::core::w!("open"),
                lpFile: PCWSTR(wide.as_ptr()),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            ShellExecuteExW(&mut sei)
                .map_err(|e| format!("Не удалось открыть ссылку в браузере: {}", e))?;
        }
        Ok(())
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
        Err("Открытие ссылок поддерживается только на Windows".to_string())
    }
}

/// Application sections for navigation. The event journal lives inside
/// Settings (no separate section): logs are a settings concern, not a page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Service,
    Strategies,
    Settings,
    Diagnostics,
    About,
}

/// Which list is being edited in the Settings section
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EditingList {
    #[default]
    None,
    General,
    Exclude,
    Ipset,
}

/// Which DoH change the confirmation modal is about to apply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DohAction {
    /// Register the provider's templates + point the interfaces at it + set
    /// DohFlags (the full enable recipe).
    Enable,
    /// Delete every DohInterfaceSettings key with DohFlags > 0 + unregister
    /// the templates (DNS server assignment untouched).
    Disable,
    /// Remove the current DoH configuration (another catalog provider or a
    /// third-party one) and enable the selected provider in its place.
    Switch,
}

/// Main application state
///
/// `Debug` is deliberately not derived: `AppHandle` and the `AppUpdater` service
/// handle do not implement `Debug`, and they carry no user-visible state worth
/// printing. Tests construct and inspect fields directly rather than formatting
/// the whole state.
#[derive(Default)]
pub struct AppState {
    pub active_section: Section,
    pub active_strategy: Option<String>,
    pub service_installed: bool,
    pub service_running: bool,
    pub is_admin: bool,
    pub process: Option<Child>,
    pub logs: Vec<String>,
    pub lists: Option<UserLists>,
    pub list_general: String,
    pub list_exclude: String,
    pub ipset_all: String,
    pub diagnostics_output: String,
    /// The structured report behind `diagnostics_output`: the view renders the
    /// summary + one row per check from it, and the raw text dump lives in a
    /// collapsed disclosure instead of filling the page.
    pub diagnostics_report: Option<DiagnosticsReport>,
    /// Fold state for the raw diagnostics output disclosure (session-only).
    pub diag_raw_open: bool,
    /// The quick fix awaiting confirmation in the modal (set by the «Быстрое
    /// исправление» button on a problem row; the modal applies or cancels it).
    pub pending_fix: Option<crate::fixes::QuickFix>,
    /// The services checked in the quick-fix confirmation modal — filled when
    /// the modal opens with every discovered service pre-checked (multi-service
    /// fixes act on this selection only).
    pub pending_fix_services: Vec<String>,
    /// ALL services the quick-fix scan discovered (the modal renders the
    /// checkboxes from this; unchecking moves a name out of
    /// `pending_fix_services` but never out of this list — the rows must stay
    /// on screen so the user can re-check them).
    pub pending_fix_discovered: Vec<String>,
    /// DoH provider index into `doh::PROVIDERS` (Settings page, session-only).
    pub doh_provider: usize,
    /// Cached system DoH state — scanned at startup and refreshed after each
    /// enable/disable, so the Settings row tells the truth without a rescan
    /// per frame.
    pub doh_status: Option<crate::doh::Status>,
    /// The DoH change awaiting confirmation in its modal (Some = modal open).
    pub pending_doh: Option<DohAction>,
    /// Strategy chooser modal open state (session-only): «Выбрать стратегию»
    /// on the Strategies page opens it; a click on a list row selects the
    /// strategy and closes the modal.
    pub strategy_picker_open: bool,
    // P0: Filters (the original's game filter is mode-based: disabled/tcp/udp/all
    // + TCP/UDP port ranges, persisted in utils\game_filter.enabled)
    pub game_filter: GameFilterSettings,
    pub ipset_filter_enabled: bool,
    // P0: List editing
    pub editing_list: EditingList,
    pub editing_buffer: TextEdit,
    pub list_dirty: bool,
    // Settings disclosure fold states (session-only, like `sidebar_open`): the
    // secondary settings clusters fold behind animated `SettingsDisclosure`s
    // whose summaries carry their status while closed.
    pub updates_open: bool,
    pub fakes_open: bool,
    pub lists_open: bool,
    pub logs_open: bool,
    // P1: Updates
    pub auto_update_enabled: bool,
    /// Устанавливать завершённое обновление программы при выходе из приложения.
    pub install_on_quit: bool,
    /// Включены ли звуковые эффекты UI (клики, открытие/закрытие диалогов,
    /// тост обновления). Default true.
    pub sound_effects_enabled: bool,
    // P2: YouTube WS (the original's four modes, persisted in utils\youtube_ws.enabled)
    pub youtube_ws: YoutubeWsMode,
    // Strategies enumerated from the zapret root's *.bat files (the original's
    // picker), with their parsed winws2 command lines; selection for applying.
    pub strategies: Vec<Strategy>,
    pub selected_strategy: Option<String>,
    // Settings persistence
    pub settings: UserSettings,
    // Confirmation for destructive actions
    pub pending_remove_confirmation: bool,
    // Loading state for async operations
    pub loading: bool,
    pub loading_message: String,
    // Error state for user-facing errors
    pub last_error: Option<String>,
    // Update system
    pub binary_updater: Option<BinaryUpdater>,
    pub update_check_status: UpdateCheckStatus,
    pub available_updates: Vec<BinaryUpdateInfo>,
    // Update checks run on background threads (never block the UI); results
    // arrive through these channels and settle on the frame poll's drain.
    // `startup_update_started` gates the auto-check firing once at launch.
    pub startup_update_started: bool,
    pub binary_update_rx: Option<std::sync::mpsc::Receiver<Result<Vec<BinaryUpdateInfo>, String>>>,
    pub program_update_rx: Option<std::sync::mpsc::Receiver<Result<ProgramUpdateStatus, String>>>,
    // Applying an update also runs heavy I/O (download/verify/extract, ~100 MB)
    // on a background thread so the UI keeps rendering its loading indicator
    // instead of freezing; the drain settles the service restart + state on the
    // main thread. The binary apply STAGES while the service keeps running (the
    // download is not downtime — #6) and stops only for the brief install.
    pub binary_apply_rx: Option<std::sync::mpsc::Receiver<Result<StagedUpdate, String>>>,
    pub binary_apply_index: Option<usize>,
    pub program_apply_rx: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    pub program_apply_owned: bool,
    pub program_apply_version: String,
    // Active fake blobs (bin/ACTIVE_DISCORD_UDP.bin, ACTIVE_GAME_UDP.bin) —
    // the original's "Replace Active Fakes" (service.bat:978-1088): swap their
    // content with another .bin from bin/, identified by SHA256
    pub fakes: FakesState,
    pub discord_fake_picker: PickerState,
    pub game_fake_picker: PickerState,
    // Program (GUI) self-update status
    pub program_update_status: ProgramUpdateStatus,
    // UI: toasts, theme, confirm state
    pub toasts: ToastHost,
    /// Last status line surfaced by the updater service (Ready / DownloadRequired /
    /// Error toasts). Shown in Settings → Программа.
    pub status_message: Option<String>,
    /// Звуковой сервис (WinUI3-паттерн). Лучшее-усилие: создание и вызовы не
    /// блокируют UI; на не-Windows / без устройства звук молча отключён.
    pub sound_service: Option<SoundService>,
    /// Appearance mode: System (follow the OS theme, live) / Light / Dark.
    pub theme_mode: ThemeMode,
    /// Windows 11 style (Fluent / Mica): the translucent «layer on Mica» appearance.
    /// Session state mirroring `settings.win11_style`; the view applies the Win11
    /// palette only while the OS actually activated the backdrop (Windows 11 22H2+),
    /// so an unsupported system keeps the standard opaque theme on its own.
    pub win11_style: bool,
    /// The live `AppHandle`, captured at startup so the updater service can
    /// route quit consent through `request_quit_then(QuitReason::Update)`.
    #[cfg(windows)]
    pub app_handle: Option<AppHandle<AppState>>,
    /// The rune-update self-update service UI half (Windows only).
    #[cfg(windows)]
    pub updater: Option<AppUpdater>,
    /// Which section opens at start: Default (always «Служба») or Last (the
    /// one open when the app last closed).
    pub startup_page: StartupPage,
    pub remove_state: ConfirmState,
    // UI: modal confirming a binary update (index into available_updates)
    pub pending_update: Option<usize>,
    // UI: command palette (Ctrl+K quick jump)
    pub palette: PaletteState,
    // UI: settings shell (resizable/collapsible sidebar)
    pub sidebar: SidebarState,
    pub shell_style: ShellStyle,
    // UI: strategy search filter (case-insensitive substring over names)
    pub strategy_filter: TextEdit,
    // About page: zapret binaries version (version.txt next to the exe), read at start.
    // The OS description is NOT a field anymore: main.rs warms its cache on a
    // background thread and the About view reads the OnceLock (`os_info_cached`),
    // so startup never blocks on the reg query subprocess.
    pub zapret_version: Option<String>,
    // Strategy test suite (native port of the original's utils/test zapret.ps1):
    // kind/scope for the Settings pickers, run state, the worker's event channel,
    // and the cancel flag shared with the worker thread.
    pub test_kind: crate::testing::TestKind,
    /// 0 = all strategies, 1 = the selected one (Settings segmented index).
    pub test_scope: u8,
    pub test_running: bool,
    pub test_progress: Option<crate::testing::TestProgress>,
    pub test_report: Option<crate::testing::TestRunReport>,
    /// Live worker output (progress lines), shown while the run streams.
    pub test_output: String,
    pub test_cancel: Arc<AtomicBool>,
    pub test_progress_rx: Option<std::sync::mpsc::Receiver<crate::testing::TestEvent>>,
    /// Service/strategy state to restore once the test pass finishes (the
    /// original requires the service removed; the GUI stops it for the run).
    pub test_restore: Option<TestRestore>,
}

/// What the test runner switched off before a pass, to switch back after it.
#[derive(Debug, Clone, Default)]
pub struct TestRestore {
    /// The zapret service was running — restart it after the tests.
    pub service: bool,
    /// The app's own strategy process was running — restart it after the tests.
    pub strategy: Option<String>,
}

/// The active fake blobs and the candidate files they can be replaced with —
/// the original's "Replace Active Fakes" state (service.bat:978-1088).
#[derive(Debug, Clone, Default)]
pub struct FakesState {
    /// `bin/` .bin candidates, excluding the two active files themselves.
    pub candidates: Vec<String>,
    /// The candidate whose SHA256 matches `ACTIVE_DISCORD_UDP.bin` (None when
    /// the active file matches no candidate — a custom blob).
    pub discord_current: Option<String>,
    /// Same for `ACTIVE_GAME_UDP.bin`.
    pub game_current: Option<String>,
}

/// Which candidate's bytes hash-match each active blob — the original's SHA256
/// comparison (service.bat:999-1021). Returns `(discord_match, game_match)`;
/// `None` when the active file matches no candidate (custom or missing blob).
/// Pure so the matching is unit-testable without touching the filesystem.
pub fn match_active_fakes(
    candidates: &[(String, Vec<u8>)],
    discord_active: Option<&[u8]>,
    game_active: Option<&[u8]>,
) -> (Option<String>, Option<String>) {
    use sha2::{Digest, Sha256};
    let hash_of = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes));
    let find = |active: Option<&[u8]>| -> Option<String> {
        let hash = active.map(hash_of)?;
        candidates
            .iter()
            .find(|(_, bytes)| hash_of(bytes) == hash)
            .map(|(name, _)| name.clone())
    };
    (find(discord_active), find(game_active))
}

/// The hosts block this app manages (Telegram web + Discord voice), wrapped in
/// the [`HOSTS_BEGIN`]/[`HOSTS_END`] markers so re-running the update replaces
/// it in place instead of clobbering the user's own entries.
pub fn managed_hosts_block() -> String {
    let mut s = String::new();
    s.push_str(HOSTS_BEGIN);
    s.push('\n');
    s.push_str("# Telegram web version\n");
    s.push_str("149.154.167.99\tt.me\n");
    s.push_str("149.154.167.99\ttelegram.me\n");
    s.push_str("149.154.167.99\tweb.telegram.org\n");
    s.push_str("149.154.166.110\tt.me\n");
    s.push_str("# Discord voice\n");
    s.push_str("32.64.1.155\tvoice.discord.gg\n");
    s.push_str(HOSTS_END);
    s
}

/// Splice the managed block into `existing` at the [`HOSTS_BEGIN`]/
/// [`HOSTS_END`] markers, preserving every other line. With no markers present
/// the block is appended (separated by a blank line), so a first run never
/// destroys existing entries and later runs stay idempotent. Pure — unit-
/// testable without touching the real hosts file.
pub fn merge_managed_block(existing: &str, managed: &str) -> String {
    if let Some(start) = existing.find(HOSTS_BEGIN) {
        if let Some(rel_end) = existing[start..].find(HOSTS_END) {
            let end = start + rel_end + HOSTS_END.len();
            let mut out = String::with_capacity(existing.len() + managed.len());
            out.push_str(&existing[..start]);
            out.push_str(managed);
            out.push_str(&existing[end..]);
            return out;
        }
    }
    let mut out = String::with_capacity(existing.len() + managed.len() + 2);
    out.push_str(existing);
    if !out.is_empty() && !out.ends_with('\n') {
        out.push('\n');
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(managed);
    out.push('\n');
    out
}

impl AppState {
    pub fn new() -> Self {
        let mut state = Self::default();

        // One-time migration of the pre-installer settings location (next to the
        // exe) into %APPDATA%\Zapret GUI before loading.
        UserSettings::migrate_from_legacy();

        // Load user settings
        let settings_path = UserSettings::default_path();
        state.settings = UserSettings::load(&settings_path);

        // Theme: the persisted appearance mode (System / Light / Dark); old
        // settings files without the field map their explicit dark_mode to
        // Light/Dark so an existing choice never silently becomes "follow".
        state.theme_mode = state.settings.theme_mode_or_legacy();
        // Windows 11 style: the persisted flag (old files default to false). The
        // backdrop itself is requested at window creation in main.rs.
        state.win11_style = state.settings.win11_style;

        // Disclosure folds: the two action-oriented clusters start open, the
        // advanced/diagnostic ones folded (their summaries carry the status).
        state.updates_open = true;
        state.lists_open = true;
        // Install-on-quit for a staged program update is on by default (T-039
        // signing pending; the flow is documented in the repo).
        state.install_on_quit = true;
        state.auto_update_enabled = true;
        state.sound_effects_enabled = true;
        state.sound_service = Some(SoundService::new());

        // Clean up the replaced binary of a previous program self-update
        ProgramUpdater::cleanup_old_binary();

        // About page: zapret binaries version (version.txt next to the exe). The OS
        // description comes from the warmed cache on demand (see the field comment).
        state.zapret_version = zapret_binary_version();
        
        // Startup section: Default always opens the start page («Служба»);
        // Last restores the section open when the app last closed (4 was the
        // old standalone Logs page — the journal now lives inside Settings, so
        // it lands there). Old settings files without the field get Default.
        state.startup_page = state.settings.startup_page.unwrap_or_default();
        state.active_section = match state.startup_page {
            StartupPage::Default => Section::Service,
            StartupPage::Last => match state.settings.last_section {
                0 => Section::Service,
                1 => Section::Strategies,
                2 => Section::Settings,
                3 => Section::Diagnostics,
                4 => Section::Settings,
                5 => Section::About,
                _ => Section::Service,
            },
        };

        // Binary updater (the About page's version line and the settings'
        // update section both read its state)
        state.init_binary_updater();
        
        // Check admin privileges
        state.check_admin();
        
        // Check service status
        state.check_service_status();

        // DoH state (read-only registry scan — the Settings row and the
        // diagnostics advice both read the cache). Auto-detection: when a
        // catalog provider is already installed, the Settings segment opens
        // on THAT provider (the status line then offers «Отключить», and
        // picking another one reveals «Сменить провайдера»).
        state.refresh_doh_status();
        if let Some(crate::doh::Status {
            provider: crate::doh::Detected::Ours(p),
            ..
        }) = state.doh_status.as_ref()
        {
            if let Some(idx) = crate::doh::PROVIDERS.iter().position(|x| x.name == p.name) {
                state.doh_provider = idx;
            }
        }

        // Zapret runtime settings (the original's utils\*.enabled files) and the
        // strategy list parsed from the root's *.bat files; preselect whatever
        // strategy the service registry reports.
        let root = zapret_root();
        state.game_filter = GameFilterSettings::load(&game_filter_path(&root));
        state.youtube_ws = load_youtube_ws_mode(&youtube_ws_path(&root));
        state.reload_strategies();
        state.selected_strategy = state.active_strategy.clone();
        state.refresh_fakes();

        // Initialize UserLists with zapret/lists path
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                let lists_path = parent.join("lists");
                if lists_path.exists() {
                    state.lists = Some(UserLists::new(lists_path));
                    state.reload_lists();
                }
            }
        }
        
        state
    }
    
    /// Save user settings to disk
    pub fn save_settings(&mut self) {
        // Update settings from current state
        self.settings.last_section = match self.active_section {
            Section::Service => 0,
            Section::Strategies => 1,
            Section::Settings => 2,
            Section::Diagnostics => 3,
            Section::About => 5,
        };
        
        self.settings.theme_mode = Some(self.theme_mode);
        self.settings.startup_page = Some(self.startup_page);
        self.settings.win11_style = self.win11_style;
        // Legacy bool: the pinned mode when one is chosen; System keeps the
        // last known value so the file stays coherent for old readers.
        self.settings.dark_mode = match self.theme_mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self.settings.dark_mode,
        };

        let settings_path = UserSettings::default_path();
        if let Err(e) = self.settings.save(&settings_path) {
            self.log(format!("Failed to save settings: {}", e));
        }
    }

    /// The resolved dark state for rendering: System follows the OS (the
    /// runtime keeps `system_dark` current — it re-reads the theme on
    /// WM_SETTINGCHANGE and requests a redraw), Light/Dark are pinned.
    pub fn resolved_dark(&self, system_dark: bool) -> bool {
        match self.theme_mode {
            ThemeMode::System => system_dark,
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
        }
    }

    /// The runtime color scheme for the current mode. System hands the
    /// decision to Rune — which then follows OS theme changes live.
    pub fn color_scheme(&self) -> rune::ColorScheme {
        match self.theme_mode {
            ThemeMode::System => rune::ColorScheme::System,
            ThemeMode::Light => rune::ColorScheme::Light,
            ThemeMode::Dark => rune::ColorScheme::Dark,
        }
    }

    /// Export settings to a specific file
    pub fn export_settings(&mut self, path: &Path) -> Result<(), String> {
        // Update settings from current state before export
        self.settings.last_section = match self.active_section {
            Section::Service => 0,
            Section::Strategies => 1,
            Section::Settings => 2,
            Section::Diagnostics => 3,
            Section::About => 5,
        };
        
        self.settings.theme_mode = Some(self.theme_mode);
        self.settings.startup_page = Some(self.startup_page);
        self.settings.win11_style = self.win11_style;
        self.settings.dark_mode = match self.theme_mode {
            ThemeMode::Light => false,
            ThemeMode::Dark => true,
            ThemeMode::System => self.settings.dark_mode,
        };

        self.settings.export_to(path)
            .map_err(|e| format!("Failed to export settings: {}", e))
    }

    /// Import settings from a specific file
    pub fn import_settings(&mut self, path: &Path) -> Result<(), String> {
        match UserSettings::import_from(path) {
            Ok(settings) => {
                self.settings = settings;
                self.theme_mode = self.settings.theme_mode_or_legacy();
                self.startup_page = self.settings.startup_page.unwrap_or_default();
                // The backdrop itself follows the flag on the next toggle or at the
                // next launch (this path has no `Tx` to hot-apply it with).
                self.win11_style = self.settings.win11_style;
                
                // Restore active section per the imported startup behaviour
                // (4 was the old standalone Logs page)
                self.active_section = match self.startup_page {
                    StartupPage::Default => Section::Service,
                    StartupPage::Last => match self.settings.last_section {
                        0 => Section::Service,
                        1 => Section::Strategies,
                        2 => Section::Settings,
                        3 => Section::Diagnostics,
                        4 => Section::Settings,
                        5 => Section::About,
                        _ => Section::Service,
                    },
                };
                
                self.log("Settings imported successfully");
                Ok(())
            }
            Err(e) => {
                self.log(format!("Failed to import settings: {}", e));
                Err(format!("Failed to import settings: {}", e))
            }
        }
    }
    
    /// Reload lists from disk
    pub fn reload_lists(&mut self) {
        if let Some(lists) = &mut self.lists {
            match lists.read_list("list-general") {
                Ok(content) => self.list_general = content,
                Err(e) => self.logs.push(format!("Failed to read list-general: {}", e)),
            }
            
            match lists.read_list("list-exclude") {
                Ok(content) => self.list_exclude = content,
                Err(e) => self.logs.push(format!("Failed to read list-exclude: {}", e)),
            }
            
            match lists.read_list("ipset-all") {
                Ok(content) => self.ipset_all = content,
                Err(e) => self.logs.push(format!("Failed to read ipset-all: {}", e)),
            }
        }
    }
    
    /// Save a list to disk
    pub fn save_list(&mut self, name: &str, content: &str) -> Result<(), String> {
        if let Some(lists) = &mut self.lists {
            match lists.write_list(name, content) {
                Ok(_) => {
                    self.logs.push(format!("List '{}' saved successfully", name));
                    Ok(())
                }
                Err(e) => {
                    self.logs.push(format!("Failed to save list '{}': {}", name, e));
                    Err(e.to_string())
                }
            }
        } else {
            Err("UserLists not initialized".to_string())
        }
    }

    /// Run diagnostics (the original's 18 read-only checks, service.bat:389-711).
    /// Returns true when every check passed — the view turns that into a success
    /// toast. Success is not an error (no red callout); failures keep one, with
    /// the full report on the page.
    pub fn run_diagnostics(&mut self) -> bool {
        self.set_loading(true, "Запуск диагностики...");
        self.clear_error();
        self.log("Running diagnostics...");

        // Use the new aggregated report API
        let report = Diagnostics::run_full_diagnostics();

        self.diagnostics_output = report.detailed_report();
        // Keep the structured report for the summary + per-check rows; the raw
        // text above stays available in the collapsed disclosure.
        self.diagnostics_report = Some(report.clone());
        self.log(report.summary());
        self.set_loading(false, "");

        if !report.all_passed() {
            self.set_error(format!(
                "Диагностика завершена с ошибками: {}/{} проверок провалено",
                report.failed_checks, report.total_checks
            ));
        }
        report.all_passed()
    }

    /// Rescan the system DoH state (a single read-only `reg query`, ~100 ms).
    /// Called at startup and after every enable/disable so the Settings row and
    /// the diagnostics advice stay truthful.
    pub fn refresh_doh_status(&mut self) {
        self.doh_status = Some(crate::doh::status());
    }

    /// Check if running with admin privileges
    pub fn check_admin(&mut self) {
        use windows::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TOKEN_ELEVATION};
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        
        unsafe {
            let mut token = HANDLE::default();
            match OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) {
                Ok(_) => {
                    let mut elevation = TOKEN_ELEVATION::default();
                    let mut return_length = 0u32;
                    
                    let result = GetTokenInformation(
                        token,
                        windows::Win32::Security::TokenElevation,
                        Some(&mut elevation as *mut _ as *mut _),
                        std::mem::size_of::<TOKEN_ELEVATION>() as u32,
                        &mut return_length,
                    );
                    
                    CloseHandle(token).ok();
                    
                    if result.is_ok() {
                        self.is_admin = elevation.TokenIsElevated != 0;
                    } else {
                        self.is_admin = false;
                    }
                }
                Err(_) => {
                    self.is_admin = false;
                }
            }
        }
    }

    /// Check if service is installed and running
    pub fn check_service_status(&mut self) {
        match ServiceAdapter::query_service("zapret") {
            Ok(status) => {
                use crate::zapret::service::ServiceStatus;
                match status {
                    ServiceStatus::Running => {
                        self.service_installed = true;
                        self.service_running = true;
                    }
                    ServiceStatus::Stopped => {
                        self.service_installed = true;
                        self.service_running = false;
                    }
                    ServiceStatus::NotFound => {
                        self.service_installed = false;
                        self.service_running = false;
                    }
                    _ => {
                        self.service_installed = true;
                        self.service_running = false;
                    }
                }
            }
            Err(_) => {
                self.service_installed = false;
                self.service_running = false;
            }
        }
        
        // Also read current strategy from registry
        self.read_current_strategy();
    }

    /// Read current strategy from Windows registry
    pub fn read_current_strategy(&mut self) {
        match ServiceAdapter::read_strategy_from_registry("zapret") {
            Ok(Some(strategy)) => {
                self.logs.push(format!("Read strategy from registry: {}", strategy));
                self.active_strategy = Some(strategy);
            }
            Ok(None) => {
                // No strategy in registry, keep current
            }
            Err(e) => {
                self.logs.push(format!("Failed to read strategy from registry: {}", e));
            }
        }
    }

    /// Write current strategy to Windows registry
    pub fn write_current_strategy(&mut self) -> Result<(), String> {
        if let Some(ref strategy) = self.active_strategy {
            match ServiceAdapter::write_strategy_to_registry("zapret", strategy) {
                Ok(_) => {
                    self.logs.push(format!("Strategy '{}' written to registry", strategy));
                    Ok(())
                }
                Err(e) => {
                    self.logs.push(format!("Failed to write strategy to registry: {}", e));
                    Err(e.to_string())
                }
            }
        } else {
            Err("No active strategy to write".to_string())
        }
    }

    /// Apply filter changes by restarting the service
    pub fn apply_filter_changes(&mut self) {
        if !self.service_installed {
            self.logs.push("Cannot apply filter changes: service not installed".to_string());
            return;
        }

        self.logs.push("Applying filter changes...".to_string());
        
        // Write current strategy to registry before restart
        if let Err(e) = self.write_current_strategy() {
            self.logs.push(format!("Warning: {}", e));
        }

        // Restart the service
        match ServiceAdapter::restart_service("zapret") {
            Ok(_) => {
                self.logs.push("Service restarted successfully".to_string());
                self.check_service_status();
            }
            Err(e) => {
                self.logs.push(format!("Failed to restart service: {}", e));
            }
        }
    }

    /// Toggle IPSet filter and apply changes
    pub fn toggle_ipset_filter_with_restart(&mut self) {
        self.toggle_ipset_filter();
        if self.service_running {
            self.apply_filter_changes();
        }
    }

    /// Install zapret as a Windows service
    pub fn install_service(&mut self) -> Result<(), String> {
        self.set_loading(true, "Установка службы...");
        self.clear_error();
        
        let bin_path = std::env::current_exe()
            .map_err(|e| {
                self.set_loading(false, "");
                self.set_error(format!("Не удалось получить путь к exe: {}", e));
                format!("Failed to get exe path: {}", e)
            })?
            .parent()
            .map(|p| p.join("bin").join("winws2.exe"))
            .ok_or_else(|| {
                self.set_loading(false, "");
                self.set_error("Не удалось построить путь к bin");
                "Failed to construct bin path"
            })?;

        if !bin_path.exists() {
            self.set_loading(false, "");
            let msg = format!("winws2.exe не найден: {:?}", bin_path);
            self.set_error(&msg);
            return Err(msg);
        }

        let bin_path_str = bin_path.to_string_lossy().to_string();

        // The original creates the service with the SELECTED strategy's parsed
        // winws2 command line (service.bat:326-340), `"` escaped to `\"` for the
        // binPath string (service.bat:324).
        let strategy_name = self
            .selected_strategy
            .clone()
            .or_else(|| self.active_strategy.clone())
            .or_else(|| self.strategies.first().map(|s| s.name.clone()));
        let Some(strategy_name) = strategy_name else {
            self.set_loading(false, "");
            let msg = "Нет доступных стратегий — проверьте *.bat в каталоге приложения".to_string();
            self.set_error(&msg);
            return Err(msg);
        };
        let Some(strategy) = self.strategy(&strategy_name).cloned() else {
            self.set_loading(false, "");
            let msg = format!("Стратегия не найдена: {}", strategy_name);
            self.set_error(&msg);
            return Err(msg);
        };
        if strategy.args.is_empty() {
            self.set_loading(false, "");
            let msg =
                format!("Не удалось прочитать командную строку winws2 из {}", strategy.file_name);
            self.set_error(&msg);
            return Err(msg);
        }
        let args = strategy.args.join(" ").replace('"', "\\\"");

        match ServiceAdapter::install_service("zapret", &bin_path_str, &args) {
            Ok(output) => {
                self.log("Installing service 'zapret'...");
                if !output.stdout.is_empty() {
                    self.log(format!("stdout: {}", output.stdout));
                }
                if !output.stderr.is_empty() {
                    self.log(format!("stderr: {}", output.stderr));
                }
                self.log("Service 'zapret' installed successfully");
                // The original records the applied strategy in the registry
                // (service.bat:337-340).
                self.active_strategy = Some(strategy_name);
                if let Err(e) = self.write_current_strategy() {
                    self.logs.push(format!("Warning: {}", e));
                }
                self.check_service_status();
                self.set_loading(false, "");
                // Success is not an error: the view pushes the success toast.
                Ok(())
            }
            Err(e) => {
                self.set_loading(false, "");
                let msg = format!("Ошибка установки службы: {}", e);
                self.set_error(&msg);
                self.log(format!("Failed to install service: {}", e));
                Err(msg)
            }
        }
    }

    /// Remove zapret service (confirmation handled by ConfirmButton in UI)
    pub fn remove_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::remove_service("zapret") {
            Ok(output) => {
                self.log("Removing service 'zapret'...");
                if !output.stdout.is_empty() {
                    self.log(format!("stdout: {}", output.stdout));
                }
                if !output.stderr.is_empty() {
                    self.log(format!("stderr: {}", output.stderr));
                }
                self.log("Service 'zapret' removed successfully");
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.log(format!("Failed to remove service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Cancel pending remove confirmation
    pub fn cancel_remove_confirmation(&mut self) {
        self.pending_remove_confirmation = false;
        self.log("Remove service operation cancelled");
    }

    /// Start the zapret service
    pub fn start_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::start_service("zapret") {
            Ok(output) => {
                self.log("Starting service 'zapret'...");
                if !output.stdout.is_empty() {
                    self.log(format!("stdout: {}", output.stdout));
                }
                if !output.stderr.is_empty() {
                    self.log(format!("stderr: {}", output.stderr));
                }
                self.log("Service 'zapret' started");
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.log(format!("Failed to start service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Stop the zapret service
    pub fn stop_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::stop_service("zapret") {
            Ok(output) => {
                self.log("Stopping service 'zapret'...");
                if !output.stdout.is_empty() {
                    self.log(format!("stdout: {}", output.stdout));
                }
                if !output.stderr.is_empty() {
                    self.log(format!("stderr: {}", output.stderr));
                }
                self.log("Service 'zapret' stopped");
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.log(format!("Failed to stop service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Re-enumerate the strategies from the zapret root, parsing each file's winws2
    /// command line with the current game filter and YouTube WS settings (the
    /// original re-lists and re-parses on every menu pass).
    pub fn reload_strategies(&mut self) {
        let subs = Substitutions::new(&self.game_filter, self.youtube_ws);
        self.strategies = list_strategies(&zapret_root(), &subs);
        if self
            .selected_strategy
            .as_ref()
            .is_some_and(|sel| !self.strategies.iter().any(|s| &s.name == sel))
        {
            self.selected_strategy = None;
        }
    }

    /// Look up a strategy by its display/registry name (the file's stem).
    pub fn strategy(&self, name: &str) -> Option<&Strategy> {
        self.strategies.iter().find(|s| s.name == name)
    }

    /// The strategies matching the search filter — a case-insensitive substring
    /// over names; an empty (or whitespace) filter matches everything.
    pub fn filtered_strategies(&self) -> Vec<&Strategy> {
        let q = self.strategy_filter.text.trim().to_lowercase();
        self.strategies
            .iter()
            .filter(|st| q.is_empty() || st.name.to_lowercase().contains(&q))
            .collect()
    }

    /// Start a strategy using winws2.exe
    pub fn start_strategy(&mut self, strategy_name: &str) -> Result<(), String> {
        self.set_loading(true, format!("Запуск стратегии {}...", strategy_name));
        self.clear_error();
        
        // Stop existing process if any
        if let Err(e) = self.stop_strategy() {
            self.set_loading(false, "");
            self.set_error(format!("Ошибка остановки предыдущей стратегии: {}", e));
            return Err(e);
        }

        // The strategy's real parsed winws2 command line (the original applies a
        // strategy by parsing the selected *.bat — service.bat:288-317).
        let Some(strategy) = self.strategy(strategy_name).cloned() else {
            self.set_loading(false, "");
            let msg = format!(
                "Стратегия не найдена: {} (доступно стратегий: {})",
                strategy_name,
                self.strategies.len()
            );
            self.set_error(&msg);
            return Err(msg);
        };
        if strategy.args.is_empty() {
            self.set_loading(false, "");
            let msg = format!(
                "Не удалось прочитать командную строку winws2 из {}",
                strategy.file_name
            );
            self.set_error(&msg);
            return Err(msg);
        }

        let bin_path = std::env::current_exe()
            .map_err(|e| {
                self.set_loading(false, "");
                self.set_error(format!("Не удалось получить путь к exe: {}", e));
                format!("Failed to get exe path: {}", e)
            })?
            .parent()
            .map(|p| p.join("bin").join("winws2.exe"))
            .ok_or_else(|| {
                self.set_loading(false, "");
                self.set_error("Не удалось построить путь к bin");
                "Failed to construct bin path"
            })?;

        if !bin_path.exists() {
            self.set_loading(false, "");
            let msg = format!("winws2.exe не найден: {:?}", bin_path);
            self.set_error(&msg);
            return Err(msg);
        }

        let adapter = ProcessAdapter::new(bin_path.to_string_lossy().to_string());

        // Non-blocking spawn with the real command line: the child stays in
        // self.process for stop_strategy; null stdio keeps a chatty winws2 from
        // stalling on a full pipe (the original runs it as a service instead).
        match adapter.spawn_strategy(&strategy.args) {
            Ok(child) => {
                self.process = Some(child);
                self.log(format!(
                    "Strategy {} started: {}",
                    strategy_name,
                    strategy.args.join(" ")
                ));
                self.active_strategy = Some(strategy_name.to_string());
                self.selected_strategy = Some(strategy_name.to_string());
                // The original records the applied strategy (the file's stem) in
                // the service registry (service.bat:337-340).
                if let Err(e) = self.write_current_strategy() {
                    self.logs.push(format!("Warning: {}", e));
                }
                self.set_loading(false, "");
                // Success is not an error: the view pushes the success toast.
                Ok(())
            }
            Err(e) => {
                self.set_loading(false, "");
                let msg = format!("Ошибка запуска стратегии {}: {}", strategy_name, e);
                self.set_error(&msg);
                self.log(format!("Failed to start strategy {}: {}", strategy_name, e));
                Err(msg)
            }
        }
    }

    /// Stop the running strategy
    pub fn stop_strategy(&mut self) -> Result<(), String> {
        if let Some(mut child) = self.process.take() {
            match child.kill() {
                Ok(_) => {
                    self.log("Strategy stopped");
                    self.active_strategy = None;
                    Ok(())
                }
                Err(e) => {
                    self.log(format!("Failed to stop strategy: {}", e));
                    Err(e.to_string())
                }
            }
        } else {
            Ok(())
        }
    }

    /// Clear logs
    pub fn clear_logs(&mut self) {
        self.logs.clear();
    }

    /// Copy all logs to clipboard
    pub fn copy_logs_to_clipboard(&mut self) -> Result<(), String> {
        let logs_text = self.logs.join("\n");
        
        let mut clipboard = arboard::Clipboard::new()
            .map_err(|e| format!("Failed to open clipboard: {}", e))?;
        
        clipboard.set_text(logs_text)
            .map_err(|e| format!("Failed to set clipboard text: {}", e))?;

        self.log("Logs copied to clipboard");
        Ok(())
    }

    /// Add a log entry with timestamp
    pub fn log(&mut self, message: impl AsRef<str>) {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        
        // Format timestamp as HH:MM:SS
        let hours = (timestamp / 3600) % 24;
        let minutes = (timestamp / 60) % 60;
        let seconds = timestamp % 60;
        
        self.logs.push(format!("[{:02}:{:02}:{:02}] {}", hours, minutes, seconds, message.as_ref()));
    }

    /// Refresh all statuses (service, admin, registry)
    pub fn refresh_statuses(&mut self) {
        self.log("Refreshing statuses...");
        self.check_admin();
        self.check_service_status();
        self.read_current_strategy();
        self.log("Statuses refreshed");
    }

    /// Set loading state
    pub fn set_loading(&mut self, loading: bool, message: impl Into<String>) {
        self.loading = loading;
        self.loading_message = if loading { message.into() } else { String::new() };
    }

    /// Set error message
    pub fn set_error(&mut self, error: impl Into<String>) {
        let msg = error.into();
        self.last_error = Some(msg.clone());
        self.log(format!("ERROR: {}", msg));
    }

    /// Clear error
    pub fn clear_error(&mut self) {
        self.last_error = None;
    }

    /// Initialize binary updater.
    ///
    /// At runtime the zapret root is the executable's directory (it contains
    /// `bin/` and `lua/`, copied there by build.rs). The installed version is
    /// tracked in `<exe_dir>/version.txt`, which the updater writes on install —
    /// manually placed binaries carry no version, and inventing one would make
    /// the updater claim "up to date" for whatever release the build happened
    /// to bundle, so the file is left absent until a real install runs.
    pub fn init_binary_updater(&mut self) {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                let zapret_dir = parent.to_path_buf();
                self.binary_updater = Some(BinaryUpdater::new(zapret_dir));
                if let Ok(binaries) = self.binary_updater.as_mut().unwrap().scan_current_binaries() {
                    self.log(format!("Found {} zapret binaries", binaries.len()));
                }
            }
        }
    }

    /// Check for binary updates. Runs on a background thread;
    /// `drain_binary_update` settles the result on the poll. Non-blocking.
    pub fn check_binary_updates(&mut self) {
        self.clear_error();
        self.spawn_binary_check();
    }

    /// Apply a binary update.
    ///
    /// Stops the zapret service first (replacing winws2.exe / WinDivert64.sys
    /// while in use is unsafe), downloads + verifies SHA256 + extracts +
    /// installs the new bundle, then restarts the service if it was running.
    /// Start applying a binary update on a background thread (#1: the ~100 MB
    /// download/verify/extract no longer runs in the button handler, so the UI
    /// keeps rendering its loading indicator instead of freezing). The service
    /// is NOT stopped here — staging happens while zapret keeps serving (#6);
    /// the brief stop→install→start happens in [`drain_binary_apply`] once the
    /// files are staged. Returns immediately; the result arrives via the drain.
    pub fn begin_binary_update(&mut self, index: usize) -> Result<(), String> {
        if index >= self.available_updates.len() {
            return Err("Invalid update index".to_string());
        }
        if self.binary_apply_rx.is_some() {
            return Ok(()); // already applying — ignore a double click
        }
        let update = self.available_updates[index].clone();
        self.set_loading(true, format!("Обновление {}...", update.name));
        self.clear_error();

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // A fresh updater on the worker thread; staging only touches the
            // temp dir, so it needs no share with the UI-thread updater.
            let updater = BinaryUpdater::new(zapret_root());
            let _ = tx.send(updater.stage_update(&update));
        });
        self.binary_apply_rx = Some(rx);
        self.binary_apply_index = Some(index);
        Ok(())
    }

    /// Drain the binary apply result on the frame poll. On success this is where
    /// the brief downtime happens (#6): stop the service → install the staged
    /// files → start it again. Returns true to redraw.
    pub fn drain_binary_apply(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = self.binary_apply_rx.take() else {
            return false;
        };
        let staged = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.binary_apply_rx = Some(rx);
                return false; // still staging — keep the loading indicator up
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.set_loading(false, "");
                self.set_error("поток обновления бинарников завершился без результата");
                self.binary_apply_index = None;
                return true;
            }
        };
        let index = self.binary_apply_index.take();
        self.binary_apply_rx = None;

        let staged = match staged {
            Ok(staged) => staged,
            Err(e) => {
                // Staging failed before the service was touched — nothing to undo.
                self.set_loading(false, "");
                self.set_error(format!("Ошибка обновления: {}", e));
                self.toasts
                    .push(Toast::danger("Ошибка обновления").description(e), tx);
                return true;
            }
        };

        let Some(index) = index else {
            let _ = std::fs::remove_dir_all(&staged.temp_dir);
            self.set_loading(false, "");
            return true;
        };
        let name = self
            .available_updates
            .get(index)
            .map(|u| u.name.clone())
            .unwrap_or_default();

        // Staged OK — now the brief downtime: stop → install → start (#6).
        // Overwriting winws2.exe / WinDivert64.sys while the service runs is
        // unsafe, so a failed stop aborts (with the admin hint, since a failed
        // stop almost always means the app isn't elevated).
        let was_running = self.service_running;
        if was_running {
            self.log("Остановка службы перед установкой...");
            if let Err(e) = self.stop_service() {
                let _ = std::fs::remove_dir_all(&staged.temp_dir);
                self.set_loading(false, "");
                self.set_error(format!(
                    "Не удалось остановить службу перед обновлением: {} — остановите службу zapret вручную или запустите приложение от имени администратора",
                    e
                ));
                self.toasts.push(
                    Toast::danger("Ошибка обновления")
                        .description("служба не остановлена"),
                    tx,
                );
                return true;
            }
        }

        let install_result = if let Some(u) = self.binary_updater.take() {
            let r = u.install_staged(&staged);
            self.binary_updater = Some(u);
            r
        } else {
            Err("обновлятор бинарников недоступен".to_string())
        };

        match install_result {
            Ok(()) => {
                self.log(format!("Zapret bundle {} установлен", name));
                self.available_updates.remove(index);
                self.log(format!("Zapret обновлён до {}", staged.version));
                self.zapret_version = zapret_binary_version();
                if self.available_updates.is_empty() {
                    self.update_check_status = UpdateCheckStatus::UpToDate;
                }
                if let Some(u) = self.binary_updater.as_mut() {
                    if let Err(e) = u.scan_current_binaries() {
                        self.log(format!("Warning: failed to rescan binaries: {}", e));
                    }
                }
                self.toasts.push(Toast::success(format!("{} обновлён", name)), tx);
            }
            Err(e) => {
                self.set_error(format!("Ошибка обновления: {}", e));
                self.toasts
                    .push(Toast::danger("Ошибка обновления").description(e), tx);
            }
        }

        if was_running {
            self.log("Запуск службы после обновления...");
            if let Err(e) = self.start_service() {
                // The binaries are installed; the restart is the part that
                // failed — say so prominently instead of a bare success.
                self.set_error(format!(
                    "Обновление установлено, но служба не запущена: {} — запустите службу zapret или приложение от имени администратора",
                    e
                ));
            }
            self.check_service_status();
        }

        self.set_loading(false, "");
        true
    }

    /// Get a summary of the current status
    pub fn status_summary(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        
        if self.service_installed {
            parts.push(if self.service_running { "Служба: запущена".to_string() } else { "Служба: остановлена".to_string() });
        } else {
            parts.push("Служба: не установлена".to_string());
        }
        
        if let Some(ref strategy) = self.active_strategy {
            parts.push(format!("Стратегия: {}", strategy));
        }
        
        if self.game_filter.mode != GameFilterMode::Disabled {
            parts.push(format!("Game Filter: {}", self.game_filter.mode.label()));
        }

        if self.youtube_ws != YoutubeWsMode::Disabled {
            parts.push(format!("YouTube WS: {}", self.youtube_ws.as_str()));
        }
        
        if self.ipset_filter_enabled {
            parts.push("IPSet Filter: ВКЛ".to_string());
        }
        
        parts.join(" | ")
    }

    // ==================== P0: Filters ====================

    /// Set the game filter mode — the original's `:game_switch` menu (Disable /
    /// TCP / UDP / TCP and UDP). Persists `utils\game_filter.enabled` and re-parses
    /// every strategy command line (the `%GameFilter*%` placeholders change).
    pub fn set_game_filter_mode(&mut self, mode: GameFilterMode) {
        if self.game_filter.mode == mode {
            return;
        }
        self.game_filter.mode = mode;
        if let Err(e) = self.game_filter.save(&game_filter_path(&zapret_root())) {
            self.log(format!("Could not save the game filter setting: {}", e));
        }
        self.log(format!("Game filter mode: {}", mode.as_str()));
        self.reload_strategies();
    }

    /// `set_game_filter_mode`, then restart the running service. A service keeps
    /// its installed command line, so a mode change fully applies on the next
    /// strategy start or service reinstall (as in the original).
    pub fn set_game_filter_mode_with_restart(&mut self, mode: GameFilterMode) {
        self.set_game_filter_mode(mode);
        if self.service_running {
            self.apply_filter_changes();
        }
    }

    /// Toggle IPSet filter (filter by ipset-all.txt ranges)
    pub fn toggle_ipset_filter(&mut self) {
        self.ipset_filter_enabled = !self.ipset_filter_enabled;
        self.log(format!(
            "IPSet filter {}",
            if self.ipset_filter_enabled { "enabled" } else { "disabled" }
        ));
    }

    // ==================== P0: List editing ====================

    /// Start editing a list
    pub fn begin_edit(&mut self, list: EditingList) {
        self.editing_list = list;
        let content = match list {
            EditingList::None => String::new(),
            EditingList::General => self.list_general.clone(),
            EditingList::Exclude => self.list_exclude.clone(),
            EditingList::Ipset => self.ipset_all.clone(),
        };
        self.editing_buffer.replace_text(content);
        self.list_dirty = false;
    }

    /// Cancel editing
    pub fn cancel_edit(&mut self) {
        self.editing_list = EditingList::None;
        self.editing_buffer.clear();
        self.list_dirty = false;
    }

    /// Save the edited list to disk
    pub fn save_editing(&mut self) -> Result<(), String> {
        let name = match self.editing_list {
            EditingList::General => "list-general",
            EditingList::Exclude => "list-exclude",
            EditingList::Ipset => "ipset-all",
            EditingList::None => return Err("No list being edited".to_string()),
        };

        let content = self.editing_buffer.text.clone();
        self.save_list(name, &content)?;

        // Update in-memory state
        match self.editing_list {
            EditingList::General => self.list_general = content,
            EditingList::Exclude => self.list_exclude = content,
            EditingList::Ipset => self.ipset_all = content,
            EditingList::None => {}
        }

        self.editing_list = EditingList::None;
        self.editing_buffer.clear();
        self.list_dirty = false;
        Ok(())
    }

    // ==================== P1: Updates ====================

    /// Toggle auto-update check
    pub fn toggle_auto_update(&mut self) {
        self.auto_update_enabled = !self.auto_update_enabled;
        self.log(format!(
            "Auto-update check {}",
            if self.auto_update_enabled { "enabled" } else { "disabled" }
        ));
    }

    /// Whether a staged program update is installed when the app quits.
    /// Persisted as part of settings in a later phase; defaults to true.
    pub fn settings_install_on_quit(&self) -> bool {
        true
    }

    /// Воспроизвести UI-звук (WinUI3-паттерн). Гейт по фону звука и наличию
    /// сервиса; никогда не блокирует действие и не пробрасывает ошибки.
    pub fn ui_sound(&self, sound: UiSound) {
        let Some(snd) = self.sound_service.as_ref() else {
            return;
        };
        let _ = snd.play_ui_sound(sound);
    }

    /// Update IPSet list from the official repository. `Err` carries the user-
    /// facing reason (the view turns it into a toast).
    pub fn update_ipset_list(&mut self) -> Result<(), String> {
        self.log("Updating IPSet list...");

        // Download from the official repository
        let url = "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/main/lists/ipset-all.txt";

        let content = crate::updater::http_client()
            .get(url)
            .send()
            .map_err(|e| format!("Не удалось скачать IPSet: {}", e))?
            .text()
            .map_err(|e| format!("Не удалось прочитать ответ: {}", e))?;

        self.save_list("ipset-all", &content)
            .map_err(|e| format!("Не удалось сохранить: {}", e))?;
        self.ipset_all = content;
        self.log("IPSet list updated successfully");
        Ok(())
    }

    /// Write the managed hosts entries (Telegram web + Discord voice) by
    /// REPLACING ONLY THE MARKER-WRAPPED BLOCK — the user's own hosts entries
    /// are preserved (the old version overwrote the whole file). `Err` carries
    /// the user-facing reason (hosts writes need admin rights).
    pub fn update_hosts_file(&mut self) -> Result<(), String> {
        self.log("Updating hosts file...");

        let hosts_path = r"C:\Windows\System32\drivers\etc\hosts";

        // Read the current file; a missing file is empty, an unexpected read
        // error is surfaced rather than risking a clobber.
        let existing = match std::fs::read_to_string(hosts_path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(format!("Не удалось прочитать hosts: {}", e)),
        };

        let merged = merge_managed_block(&existing, &managed_hosts_block());
        std::fs::write(hosts_path, merged)
            .map_err(|e| format!("Не удалось обновить hosts (нужны права администратора): {}", e))?;
        self.log("Hosts file updated successfully");
        Ok(())
    }

    // ==================== Program (GUI) self-update & elevation ====================

    /// Restart the app elevated (UAC `runas`), then exit this instance. Errors
    /// when already elevated or when UAC was declined — the process keeps running.
    pub fn relaunch_as_admin(&mut self) -> Result<(), String> {
        if self.is_admin {
            return Err("Приложение уже запущено от имени администратора".to_string());
        }
        #[cfg(target_os = "windows")]
        {
            let exe = std::env::current_exe()
                .map_err(|e| format!("Не удалось получить путь к приложению: {}", e))?;
            use windows::Win32::UI::Shell::{SHELLEXECUTEINFOW, ShellExecuteExW};
            use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
            use windows::core::PCWSTR;
            // windows-strings 0.1 (re-exported through windows::core): PCWSTR is a pub
            // tuple struct over *const u16 — build a null-terminated wide buffer that
            // outlives the call below.
            let wide: Vec<u16> = exe
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            unsafe {
                let verb = windows::core::w!("runas");
                let mut sei = SHELLEXECUTEINFOW {
                    cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                    lpVerb: verb,
                    lpFile: PCWSTR(wide.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                ShellExecuteExW(&mut sei).map_err(|e| {
                    let msg = format!("Не удалось повысить права (UAC отменён?): {}", e);
                    self.log(&msg);
                    msg
                })?;
            }
            self.log("Перезапуск от имени администратора...");
            // The elevated instance starts on its own; exit this one.
            std::process::exit(0);
        }
        #[cfg(not(target_os = "windows"))]
        {
            Err("Повышение прав поддерживается только на Windows".to_string())
        }
    }

    /// Check the program's own updates (GUI self-update) against the releases
    /// repo `updater::PROGRAM_RELEASES_LATEST` (skllfi2/zapret-gui). Runs on a
    /// background thread; `drain_program_update` settles the result on the poll.
    /// Non-blocking — the UI never waits on the network.
    pub fn check_program_update(&mut self) {
        self.clear_error();
        self.spawn_program_check();
    }

    /// Start downloading + verifying the program update on a background thread
    /// (#1: the ~50-75 MB download no longer runs in the button handler, so the
    /// UI keeps rendering its loading indicator). The finalize — handing off to
    /// the installer (owned copy) or the rename-swap (build-tree copy) — runs in
    /// [`drain_program_apply`] once the asset is staged.
    pub fn begin_program_update(&mut self) -> Result<(), String> {
        if self.program_apply_rx.is_some() {
            return Ok(()); // already applying — ignore a double click
        }
        let info = match &self.program_update_status {
            ProgramUpdateStatus::Available(info) => info.clone(),
            _ => return Err("Нет доступного обновления программы".to_string()),
        };
        let owned = is_owned_install();
        self.program_apply_owned = owned;
        self.program_apply_version = info.version.clone();
        self.set_loading(true, "Загрузка обновления программы...");
        self.clear_error();

        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ProgramUpdater.download_verify(&info, owned));
        });
        self.program_apply_rx = Some(rx);
        Ok(())
    }

    /// Drain the program-update download result on the frame poll, then finalize:
    /// an owned copy hands off to the installer (which exits this process), a
    /// build-tree copy rename-swaps the exe and relaunches. Returns true to
    /// redraw. (A successful owned handoff never returns — the process exits.)
    pub fn drain_program_apply(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = self.program_apply_rx.take() else {
            return false;
        };
        let temp = match rx.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.program_apply_rx = Some(rx);
                return false; // still downloading — keep the loading indicator up
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.set_loading(false, "");
                self.set_error("поток обновления программы завершился без результата");
                return true;
            }
        };
        self.program_apply_rx = None;
        let owned = self.program_apply_owned;
        let version = std::mem::take(&mut self.program_apply_version);

        let temp = match temp {
            Ok(temp) => temp,
            Err(e) => {
                self.set_loading(false, "");
                self.set_error(format!("Ошибка обновления программы: {}", e));
                self.toasts
                    .push(Toast::danger("Ошибка обновления программы").description(e), tx);
                return true;
            }
        };

        if owned {
            // Handoff to the installer: spawns it detached, then exits this
            // process so the installer can swap the root. Never returns on
            // success; a spawn failure is reported like any other error.
            if let Err(e) = ProgramUpdater.handoff_to_installer(&temp) {
                let _ = std::fs::remove_file(&temp);
                self.set_loading(false, "");
                self.set_error(format!("Ошибка запуска установщика обновления: {}", e));
                self.toasts
                    .push(Toast::danger("Ошибка обновления программы").description(e), tx);
            }
            return true;
        }

        match ProgramUpdater.swap_exe(&temp) {
            Ok(()) => {
                self.log(format!("Программа обновлена до v{} — перезапуск...", version));
                tx.relaunch();
            }
            Err(e) => {
                self.set_loading(false, "");
                self.set_error(format!("Ошибка установки обновления: {}", e));
                self.toasts
                    .push(Toast::danger("Ошибка обновления программы").description(e), tx);
            }
        }
        true
    }

    // ==================== P2: YouTube WS ====================

    /// Set the YouTube WS mode — the original's `:youtube_ws_switch` menu
    /// (disabled / ws-fake / ws-disorder / ws-disorder2). Persists
    /// `utils\youtube_ws.enabled` and re-parses the strategy command lines;
    /// like the original, applying it asks for a strategy restart or service
    /// reinstall (service.bat:937).
    pub fn set_youtube_ws_mode(&mut self, mode: YoutubeWsMode) {
        if self.youtube_ws == mode {
            return;
        }
        self.youtube_ws = mode;
        if let Err(e) = save_youtube_ws_mode(&youtube_ws_path(&zapret_root()), mode) {
            self.log(format!("Could not save the YouTube WS setting: {}", e));
        }
        self.log(format!("YouTube WS mode: {}", mode.as_str()));
        self.reload_strategies();
    }

    // ==================== Active fakes (original's :replace_active_fakes) ====================

    /// Scan `bin/` for the active fake blobs and their candidates, matching the
    /// active files against the candidates by SHA256 (the original's hash
    /// comparison — service.bat:999-1021). Cheap: the blobs are kilobytes.
    pub fn refresh_fakes(&mut self) {
        let bin_dir = zapret_root().join("bin");
        let mut state = FakesState::default();

        let Ok(entries) = std::fs::read_dir(&bin_dir) else {
            self.fakes = state;
            return;
        };
        let mut blobs: Vec<(String, Vec<u8>)> = Vec::new();
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".bin")
                || name == ACTIVE_DISCORD_FAKE
                || name == ACTIVE_GAME_FAKE
            {
                continue; // the active files are targets, not candidates
            }
            if let Ok(bytes) = std::fs::read(entry.path()) {
                blobs.push((name, bytes));
            }
        }
        let discord = std::fs::read(bin_dir.join(ACTIVE_DISCORD_FAKE)).ok();
        let game = std::fs::read(bin_dir.join(ACTIVE_GAME_FAKE)).ok();
        let (discord_match, game_match) =
            match_active_fakes(&blobs, discord.as_deref(), game.as_deref());

        state.candidates = blobs.iter().map(|(name, _)| name.clone()).collect();
        state.candidates.sort();
        state.discord_current = discord_match;
        state.game_current = game_match;
        self.fakes = state;
    }

    /// Replace an active fake blob's content with another .bin from `bin/` —
    /// the original's `del active + copy source → active` (service.bat:1075-1076).
    /// Strategies reference the active blobs (`blob=ACTIVE_DISCORD` /
    /// `blob=ACTIVE_GAME`), so the new pattern takes effect on the next strategy
    /// start or service reinstall.
    pub fn replace_active_fake(&mut self, discord: bool, source: &str) -> Result<(), String> {
        let active = if discord { ACTIVE_DISCORD_FAKE } else { ACTIVE_GAME_FAKE };
        let bin_dir = zapret_root().join("bin");
        let src = bin_dir.join(source);
        let dst = bin_dir.join(active);
        if !src.is_file() {
            return Err(format!("Файл не найден: {}", source));
        }
        std::fs::copy(&src, &dst)
            .map_err(|e| format!("Не удалось заменить {}: {}", active, e))?;
        let label = if discord { "Discord UDP" } else { "GameFilter UDP" };
        let msg = format!("Активный фейк {} заменён на {}", label, source);
        self.log(msg.clone());
        self.refresh_fakes();
        Ok(())
    }

    // ==================== Update checks (background, non-blocking) ====================

    /// Spawn the binary-update check on a background thread (never blocks the
    /// UI). A no-op when a check is already in flight. Shared by the startup
    /// auto-check and the manual «Проверить обновления» button.
    pub fn spawn_binary_check(&mut self) {
        if self.binary_update_rx.is_some() {
            return;
        }
        self.update_check_status = UpdateCheckStatus::Checking;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let updater = BinaryUpdater::new(zapret_root());
            let _ = tx.send(updater.check_for_updates());
        });
        self.binary_update_rx = Some(rx);
    }

    /// Drain the binary check's result on the frame poll; settle the status,
    /// log it, and toast when an update is waiting. Returns true to redraw.
    pub fn drain_binary_update(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = self.binary_update_rx.take() else {
            return false;
        };
        match rx.try_recv() {
            Ok(Ok(updates)) => {
                if updates.is_empty() {
                    self.update_check_status = UpdateCheckStatus::UpToDate;
                    self.available_updates.clear();
                    self.log("Бинарники актуальны");
                } else {
                    self.update_check_status =
                        UpdateCheckStatus::UpdateAvailable(updates.clone());
                    self.available_updates = updates.clone();
                    self.log(format!("Доступно обновлений бинарников: {}", updates.len()));
                    self.toasts.push(
                        Toast::new("Доступно обновление бинарников")
                            .description("Настройки → Обновления бинарников")
                            .tone(anomaly_rune_ui::Tone::Accent),
                        tx,
                    );
                }
                true
            }
            Ok(Err(e)) => {
                self.update_check_status = UpdateCheckStatus::Error(e.clone());
                self.log(format!("Ошибка проверки обновлений: {}", e));
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.binary_update_rx = Some(rx);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.update_check_status = UpdateCheckStatus::Error(
                    "поток проверки завершился без результата".to_string(),
                );
                true
            }
        }
    }

    /// Spawn the program (GUI) self-update check on a background thread.
    pub fn spawn_program_check(&mut self) {
        if self.program_update_rx.is_some() {
            return;
        }
        self.program_update_status = ProgramUpdateStatus::Checking;
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(ProgramUpdater.check());
        });
        self.program_update_rx = Some(rx);
    }

    /// Drain the program check's result on the frame poll; settle the status,
    /// log it, and toast when an update is waiting. Returns true to redraw.
    pub fn drain_program_update(&mut self, tx: &mut Tx) -> bool {
        let Some(rx) = self.program_update_rx.take() else {
            return false;
        };
        match rx.try_recv() {
            Ok(result) => {
                let status = result.unwrap_or_else(|e| ProgramUpdateStatus::Error(e));
                match &status {
                    ProgramUpdateStatus::UpToDate => self.log("Программа актуальна"),
                    ProgramUpdateStatus::NoReleases => {
                        self.log("Обновления программы: на GitHub-репозитории пока нет релизов")
                    }
                    ProgramUpdateStatus::Available(info) => {
                        self.log(format!("Доступно обновление программы: {}", info.version));
                        self.toasts.push(
                            Toast::new(format!("Доступна версия {}", info.version))
                                .description(
                                    "Настройки → Программа → «Установить и перезапустить»",
                                )
                                .tone(anomaly_rune_ui::Tone::Accent),
                            tx,
                        );
                    }
                    ProgramUpdateStatus::Error(e) => {
                        self.log(format!("Ошибка проверки обновлений программы: {}", e));
                    }
                    _ => {}
                }
                self.program_update_status = status;
                true
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                self.program_update_rx = Some(rx);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.program_update_status = ProgramUpdateStatus::Error(
                    "поток проверки завершился без результата".to_string(),
                );
                true
            }
        }
    }

    /// Launch the startup binary auto-check once, when enabled — called from
    /// the first frame's poll (the state constructor runs in tests too, and
    /// those must never touch the network).
    pub fn tick_auto_update(&mut self) {
        if self.startup_update_started || !self.auto_update_enabled {
            return;
        }
        self.startup_update_started = true;
        self.log("Автообновление: проверяю обновления бинарников...");
        self.spawn_binary_check();
    }

    // ==================== Strategy test suite ====================

    /// Start the strategy test pass (the native port of the original's
    /// `utils/test zapret.ps1`) on a worker thread. The zapret service and the
    /// app's own strategy process are stopped for the duration — the original
    /// requires the service removed; stopping it is the gentler equivalent —
    /// and both are restored when the pass finishes. Progress arrives through
    /// `drain_test_events`, called from the frame poll.
    pub fn start_strategy_tests(&mut self) -> Result<(), String> {
        if self.test_running {
            return Ok(());
        }

        // The original refuses without admin rights ("Run as Administrator to
        // execute tests"): stopping the service and killing its winws2 (a
        // SYSTEM process) both need elevation, and a half-stopped run would
        // leave two conflicting captures.
        if !self.is_admin {
            let msg = "Для тестирования стратегий нужны права администратора — нажмите «Повысить права» в titlebar и запустите тесты снова".to_string();
            self.set_error(&msg);
            return Err(msg);
        }

        // The configs under test: everything, or just the selected strategy.
        let configs: Vec<Strategy> = if self.test_scope == 1 {
            match self.selected_strategy.clone() {
                Some(name) => self
                    .strategies
                    .iter()
                    .filter(|s| s.name == name)
                    .cloned()
                    .collect(),
                None => Vec::new(),
            }
        } else {
            self.strategies.clone()
        };
        if configs.is_empty() {
            let msg = if self.test_scope == 1 {
                "Сначала выберите стратегию на странице «Стратегии»".to_string()
            } else {
                "Стратегии не найдены — *.bat должны лежать рядом с приложением".to_string()
            };
            self.set_error(&msg);
            return Err(msg);
        }

        // Switch the service and the app's own strategy off for the run (the
        // tests launch winws2 per config; two instances would conflict).
        let mut restore = TestRestore::default();
        if self.service_running {
            let _ = self.stop_service();
            restore.service = true;
        }
        if self.process.is_some() {
            if let Some(name) = self.active_strategy.clone() {
                restore.strategy = Some(name);
            }
            let _ = self.stop_strategy();
        }
        self.test_restore = Some(restore);

        self.test_cancel.store(false, Ordering::SeqCst);
        let (tx, rx) = std::sync::mpsc::channel();
        let cancel = Arc::clone(&self.test_cancel);
        let root = zapret_root();
        let kind = self.test_kind;
        let os_info = os_info_cached();
        let config_count = configs.len();
        std::thread::spawn(move || {
            crate::testing::run_tests(kind, configs, root, os_info, cancel, tx);
        });

        self.test_progress_rx = Some(rx);
        self.test_running = true;
        self.test_progress = None;
        self.test_report = None;
        self.test_output = format!(
            "Запуск тестов ({}), конфигураций: {}...",
            kind.label(),
            config_count
        );
        self.logs.push(self.test_output.clone());
        Ok(())
    }

    /// Ask the running test pass to stop (checked between configs and targets).
    pub fn cancel_strategy_tests(&mut self) {
        if self.test_running {
            self.test_cancel.store(true, Ordering::SeqCst);
        }
    }

    /// Drain the worker's event channel (called from the frame poll): update
    /// the progress line, the live output, and finish the run — restoring the
    /// service and strategy the pass switched off — on `Finished`/`Failed`.
    /// Returns true when the view must redraw.
    pub fn drain_test_events(&mut self) -> bool {
        let Some(rx) = self.test_progress_rx.take() else {
            return false;
        };
        let mut changed = false;
        let mut terminal: Option<Result<crate::testing::TestRunReport, String>> = None;
        let mut disconnected = false;
        loop {
            match rx.try_recv() {
                Ok(crate::testing::TestEvent::Progress(progress)) => {
                    self.test_progress = Some(progress);
                    changed = true;
                }
                Ok(crate::testing::TestEvent::Log(line)) => {
                    self.test_output.push('\n');
                    self.test_output.push_str(&line);
                    self.logs.push(line);
                    changed = true;
                }
                Ok(crate::testing::TestEvent::Finished(report)) => {
                    terminal = Some(Ok(report));
                    changed = true;
                }
                Ok(crate::testing::TestEvent::Failed(e)) => {
                    terminal = Some(Err(e));
                    changed = true;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    disconnected = true;
                    break;
                }
            }
        }

        match terminal {
            Some(Ok(report)) => {
                self.test_running = false;
                self.test_report = Some(report.clone());
                let path = report
                    .report_path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "не сохранён".to_string());
                let line = format!(
                    "Тесты завершены: проверено {}, лучшая стратегия: {}, отчёт: {}",
                    report.tested_configs,
                    report.best_strategy.as_deref().unwrap_or("нет"),
                    path
                );
                self.test_output.push('\n');
                self.test_output.push_str(&line);
                self.logs.push(line);
                self.restore_after_tests();
            }
            Some(Err(e)) => {
                self.test_running = false;
                self.test_output.push('\n');
                self.test_output.push_str(&format!("Ошибка тестов: {}", e));
                self.set_error(&e);
                self.restore_after_tests();
            }
            None if disconnected => {
                // The worker died without a terminal event (a panic): surface it.
                self.test_running = false;
                let msg = "Поток тестов завершился неожиданно — без отчёта".to_string();
                self.test_output.push('\n');
                self.test_output.push_str(&msg);
                self.set_error(&msg);
                self.restore_after_tests();
            }
            None => {
                // Still running with no new events: keep the channel for the
                // next poll.
                self.test_progress_rx = Some(rx);
            }
        }
        changed
    }

    /// Put back what the test pass switched off: the zapret service and the
    /// app's own strategy process (best effort — statuses refresh after).
    fn restore_after_tests(&mut self) {
        if let Some(restore) = self.test_restore.take() {
            if restore.service {
                let _ = self.start_service();
            }
            if let Some(name) = restore.strategy {
                let _ = self.start_strategy(&name);
            }
            self.check_service_status();
        }
    }
}
