use std::process::Child;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};
use rune::TextEdit;
use anomaly_rune_ui::{ToastHost, ConfirmState, PaletteState, SidebarState, ShellStyle};
use crate::zapret::{ProcessAdapter, ServiceAdapter};
use crate::config::{UserLists, UserSettings};
use crate::diagnostics::Diagnostics;
use crate::updater::{BinaryUpdater, UpdateCheckStatus, BinaryUpdateInfo};

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Application sections for navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Service,
    Strategies,
    Settings,
    Diagnostics,
    Logs,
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

/// Main application state
#[derive(Debug, Default)]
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
    // P0: Filters
    pub game_filter_enabled: bool,
    pub ipset_filter_enabled: bool,
    // P0: List editing
    pub editing_list: EditingList,
    pub editing_buffer: TextEdit,
    pub list_dirty: bool,
    // P1: Updates
    pub update_status: String,
    pub auto_update_enabled: bool,
    // P2: YouTube WS
    pub youtube_ws_mode: String,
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
    // UI: toasts, theme, confirm state
    pub toasts: ToastHost,
    pub dark: Option<bool>,
    pub remove_state: ConfirmState,
    // UI: modal confirming a binary update (index into available_updates)
    pub pending_update: Option<usize>,
    // UI: command palette (Ctrl+K quick jump)
    pub palette: PaletteState,
    // UI: settings shell (resizable/collapsible sidebar)
    pub sidebar: SidebarState,
    pub shell_style: ShellStyle,
}

impl AppState {
    pub fn new() -> Self {
        let mut state = Self::default();
        
        // Load user settings
        let settings_path = UserSettings::default_path();
        state.settings = UserSettings::load(&settings_path);

        // Theme: resolve the runtime dark preference from persisted settings
        state.dark = Some(state.settings.dark_mode);
        
        // Restore last active section
        state.active_section = match state.settings.last_section {
            0 => Section::Service,
            1 => Section::Strategies,
            2 => Section::Settings,
            3 => Section::Diagnostics,
            4 => Section::Logs,
            5 => Section::About,
            _ => Section::Service,
        };
        
        // Check admin privileges
        state.check_admin();
        
        // Check service status
        state.check_service_status();
        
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
            Section::Logs => 4,
            Section::About => 5,
        };
        
        self.settings.dark_mode = self.dark.unwrap_or(true);

        let settings_path = UserSettings::default_path();
        if let Err(e) = self.settings.save(&settings_path) {
            self.log(format!("Failed to save settings: {}", e));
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
            Section::Logs => 4,
            Section::About => 5,
        };
        
        self.settings.dark_mode = self.dark.unwrap_or(true);

        self.settings.export_to(path)
            .map_err(|e| format!("Failed to export settings: {}", e))
    }

    /// Import settings from a specific file
    pub fn import_settings(&mut self, path: &Path) -> Result<(), String> {
        match UserSettings::import_from(path) {
            Ok(settings) => {
                self.settings = settings;
                self.dark = Some(self.settings.dark_mode);
                
                // Restore active section
                self.active_section = match self.settings.last_section {
                    0 => Section::Service,
                    1 => Section::Strategies,
                    2 => Section::Settings,
                    3 => Section::Diagnostics,
                    4 => Section::Logs,
                    5 => Section::About,
                    _ => Section::Service,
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

    /// Run diagnostics (netsh winsock reset, ipconfig /flushdns, etc.)
    pub fn run_diagnostics(&mut self) {
        self.set_loading(true, "Запуск диагностики...");
        self.clear_error();
        self.log("Running diagnostics...");
        
        // Use the new aggregated report API
        let report = Diagnostics::run_full_diagnostics();
        
        self.diagnostics_output = report.detailed_report();
        self.log(report.summary());
        self.set_loading(false, "");
        
        if report.all_passed() {
            self.set_error("Диагностика завершена успешно");
        } else {
            self.set_error(format!("Диагностика завершена с ошибками: {}/{} проверок провалено", 
                report.failed_checks, report.total_checks));
        }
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

    /// Toggle game filter and apply changes
    pub fn toggle_game_filter_with_restart(&mut self) {
        self.toggle_game_filter();
        if self.service_running {
            self.apply_filter_changes();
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
                self.set_error("Не удалось constructing путь к bin");
                "Failed to construct bin path"
            })?;

        if !bin_path.exists() {
            self.set_loading(false, "");
            let msg = format!("winws2.exe не найден: {:?}", bin_path);
            self.set_error(&msg);
            return Err(msg);
        }

        let bin_path_str = bin_path.to_string_lossy().to_string();
        
        // Build args string for the service (default to general strategy)
        let args = "--strategy=general";
        
        match ServiceAdapter::install_service("zapret", &bin_path_str, args) {
            Ok(output) => {
                self.log("Installing service 'zapret'...");
                if !output.stdout.is_empty() {
                    self.log(format!("stdout: {}", output.stdout));
                }
                if !output.stderr.is_empty() {
                    self.log(format!("stderr: {}", output.stderr));
                }
                self.log("Service 'zapret' installed successfully");
                self.check_service_status();
                self.set_loading(false, "");
                self.set_error("Служба установлена успешно");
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
                self.set_error("Не удалось constructing путь к bin");
                "Failed to construct bin path"
            })?;

        if !bin_path.exists() {
            self.set_loading(false, "");
            let msg = format!("winws2.exe не найден: {:?}", bin_path);
            self.set_error(&msg);
            return Err(msg);
        }

        let adapter = ProcessAdapter::new(bin_path.to_string_lossy().to_string());
        
        // Build arguments based on strategy
        let args = match strategy_name {
            "general" => vec!["--strategy=general".to_string()],
            "ALT" => vec!["--strategy=ALT".to_string()],
            "FAKE" => vec!["--strategy=FAKE".to_string()],
            _ => vec![format!("--strategy={}", strategy_name)],
        };

        match adapter.run_strategy(&args) {
            Ok(output) => {
                self.log(format!("Strategy {} started", strategy_name));
                for line in output.stdout.lines() {
                    self.log(line);
                }
                if !output.stderr.is_empty() {
                    for line in output.stderr.lines() {
                        self.log(line);
                    }
                }
                self.active_strategy = Some(strategy_name.to_string());
                self.set_loading(false, "");
                self.set_error(format!("Стратегия {} запущена успешно", strategy_name));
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

    /// Check for updates on startup if auto-update is enabled
    pub fn check_updates_on_startup(&mut self) {
        if self.auto_update_enabled {
            self.log("Auto-update enabled, checking for updates...");
            self.check_updates();
        }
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
    /// tracked in `<exe_dir>/version.txt`, seeded with the bundled version.
    pub fn init_binary_updater(&mut self) {
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                let zapret_dir = parent.to_path_buf();
                let version_file = zapret_dir.join("version.txt");

                // Seed version.txt with the bundled zapret version if missing
                if !version_file.exists() {
                    let _ = std::fs::write(&version_file, "2.0.0");
                }

                self.binary_updater = Some(BinaryUpdater::new(zapret_dir));
                if let Ok(binaries) = self.binary_updater.as_mut().unwrap().scan_current_binaries() {
                    self.log(format!("Found {} zapret binaries", binaries.len()));
                }
            }
        }
    }

    /// Check for binary updates
    pub fn check_binary_updates(&mut self) {
        self.set_loading(true, "Проверка обновлений бинарников...");
        self.clear_error();
        
        // Take ownership temporarily to avoid borrow issues
        let updater = self.binary_updater.take();
        
        if let Some(updater) = updater {
            match updater.check_for_updates() {
                Ok(updates) => {
                    if updates.is_empty() {
                        self.update_check_status = UpdateCheckStatus::UpToDate;
                        self.available_updates.clear();
                        self.set_error("Все бинарники актуальны");
                    } else {
                        self.update_check_status = UpdateCheckStatus::UpdateAvailable(updates.clone());
                        self.available_updates = updates;
                        self.set_error(format!("Доступно обновлений: {}", self.available_updates.len()));
                    }
                }
                Err(e) => {
                    self.update_check_status = UpdateCheckStatus::Error(e.clone());
                    self.set_error(format!("Ошибка проверки обновлений: {}", e));
                }
            }
            // Put it back
            self.binary_updater = Some(updater);
        } else {
            self.update_check_status = UpdateCheckStatus::Error("Binary updater не инициализирован".to_string());
            self.set_error("Binary updater не инициализирован");
        }
        
        self.set_loading(false, "");
    }

    /// Apply a binary update.
    ///
    /// Stops the zapret service first (replacing winws2.exe / WinDivert64.sys
    /// while in use is unsafe), downloads + verifies SHA256 + extracts +
    /// installs the new bundle, then restarts the service if it was running.
    pub fn apply_binary_update(&mut self, index: usize) -> Result<(), String> {
        if index >= self.available_updates.len() {
            return Err("Invalid update index".to_string());
        }

        let update = self.available_updates[index].clone();
        self.set_loading(true, format!("Обновление {}...", update.name));

        // Stop the service before replacing binaries
        let was_running = self.service_running;
        if was_running {
            self.log("Остановка службы перед обновлением...");
            let _ = self.stop_service();
        }

        // Take ownership temporarily to avoid borrow issues
        let updater = self.binary_updater.take();

        if let Some(updater) = updater {
            let result = updater.apply_update(&update);
            self.binary_updater = Some(updater);

            match result {
                Ok(_) => {
                    self.log(format!("Zapret bundle {} установлен", update.name));
                    self.available_updates.remove(index);
                    self.set_error(format!("Zapret обновлён до {}", update.available_version));

                    // Rescan binaries after update
                    if let Some(u) = self.binary_updater.as_mut() {
                        if let Err(e) = u.scan_current_binaries() {
                            self.log(format!("Warning: failed to rescan binaries: {}", e));
                        }
                    }
                }
                Err(e) => {
                    self.set_error(format!("Ошибка обновления: {}", e));
                    // Restart service if we stopped it and the update failed
                    if was_running {
                        let _ = self.start_service();
                        self.check_service_status();
                    }
                    self.set_loading(false, "");
                    return Err(e);
                }
            }
        }

        // Restart the service if it was running before the update
        if was_running {
            self.log("Запуск службы после обновления...");
            let _ = self.start_service();
            self.check_service_status();
        }

        self.set_loading(false, "");
        Ok(())
    }

    /// Check if it's time to auto-update (called periodically)
    /// Returns true if an update check was performed
    pub fn check_auto_update_timer(&mut self) -> bool {
        if !self.auto_update_enabled {
            return false;
        }

        // Simple timer: check every 60 seconds
        // In a real app, you'd use a proper timer with SystemTime
        static LAST_CHECK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        
        let last_check = LAST_CHECK.load(std::sync::atomic::Ordering::Relaxed);
        
        if now.saturating_sub(last_check) >= 60 {
            LAST_CHECK.store(now, std::sync::atomic::Ordering::Relaxed);
            self.log("Auto-update timer: checking for updates...");
            self.check_updates();
            return true;
        }
        
        false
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
        
        if self.game_filter_enabled {
            parts.push("Game Filter: ВКЛ".to_string());
        }
        
        if self.ipset_filter_enabled {
            parts.push("IPSet Filter: ВКЛ".to_string());
        }
        
        parts.join(" | ")
    }

    // ==================== P0: Filters ====================

    /// Toggle game filter (UDP/TCP ports > 1023)
    pub fn toggle_game_filter(&mut self) {
        self.game_filter_enabled = !self.game_filter_enabled;
        self.log(format!(
            "Game filter {}",
            if self.game_filter_enabled { "enabled" } else { "disabled" }
        ));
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

    /// Update IPSet list from GitHub
    pub fn update_ipset_list(&mut self) {
        self.logs.push("Updating IPSet list...".to_string());
        self.update_status = "Updating IPSet list...".to_string();

        // Download from the official repository
        let url = "https://raw.githubusercontent.com/Flowseal/zapret-discord-youtube/main/lists/ipset-all.txt";

        match reqwest::blocking::get(url) {
            Ok(response) => {
                match response.text() {
                    Ok(content) => {
                        if let Err(e) = self.save_list("ipset-all", &content) {
                            self.update_status = format!("Failed to save: {}", e);
                            self.logs.push(self.update_status.clone());
                            return;
                        }
                        self.ipset_all = content;
                        self.update_status = "IPSet list updated successfully".to_string();
                        self.logs.push(self.update_status.clone());
                    }
                    Err(e) => {
                        self.update_status = format!("Failed to read response: {}", e);
                        self.logs.push(self.update_status.clone());
                    }
                }
            }
            Err(e) => {
                self.update_status = format!("Failed to download: {}", e);
                self.logs.push(self.update_status.clone());
            }
        }
    }

    /// Update hosts file for Telegram web and Discord voice
    pub fn update_hosts_file(&mut self) {
        self.logs.push("Updating hosts file...".to_string());
        self.update_status = "Updating hosts file...".to_string();

        // Hosts entries from the official project
        let hosts_content = r#"# Zapret GUI managed entries
# Telegram web version
149.154.167.99	t.me
149.154.167.99	telegram.me
149.154.167.99	web.telegram.org
149.154.166.110	t.me
# Discord voice
32.64.1.155	voice.discord.gg
"#;

        let hosts_path = r"C:\Windows\System32\drivers\etc\hosts";

        match std::fs::write(hosts_path, hosts_content) {
            Ok(_) => {
                self.update_status = "Hosts file updated successfully".to_string();
                self.logs.push(self.update_status.clone());
            }
            Err(e) => {
                self.update_status = format!("Failed to update hosts (requires admin): {}", e);
                self.logs.push(self.update_status.clone());
            }
        }
    }

    /// Check for updates of zapret
    pub fn check_updates(&mut self) {
        self.logs.push("Checking for updates...".to_string());
        self.update_status = "Checking for updates...".to_string();

        let url = "https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest";

        match reqwest::blocking::get(url) {
            Ok(response) => {
                match response.json::<serde_json::Value>() {
                    Ok(json) => {
                        if let Some(tag) = json.get("tag_name").and_then(|v| v.as_str()) {
                            self.update_status = format!("Latest version: {}", tag);
                        } else {
                            self.update_status = "Update check completed".to_string();
                        }
                    }
                    Err(e) => {
                        self.update_status = format!("Failed to parse response: {}", e);
                    }
                }
            }
            Err(e) => {
                self.update_status = format!("Failed to check updates: {}", e);
            }
        }
        self.logs.push(self.update_status.clone());
    }

    // ==================== P2: YouTube WS ====================

    /// Cycle YouTube WS mode
    pub fn cycle_youtube_ws(&mut self) {
        self.youtube_ws_mode = match self.youtube_ws_mode.as_str() {
            "" | "off" => "on".to_string(),
            "on" => "alt".to_string(),
            "alt" => "off".to_string(),
            _ => "off".to_string(),
        };
        self.log(format!("YouTube WS mode: {}", self.youtube_ws_mode));
    }

    /// Replace active fakes with alternatives from bin/
    pub fn replace_active_fakes(&mut self) {
        self.logs.push("Replacing active fakes...".to_string());

        let bin_path = match std::env::current_exe() {
            Ok(exe) => exe.parent().map(|p| p.join("bin")),
            Err(_) => None,
        };

        match bin_path {
            Some(path) if path.exists() => {
                match std::fs::read_dir(&path) {
                    Ok(entries) => {
                        let fake_files: Vec<String> = entries
                            .flatten()
                            .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
                            .filter(|name| name.ends_with(".bin"))
                            .collect();

                        self.logs.push(format!("Found {} fake files", fake_files.len()));
                        self.update_status = format!("Found {} fakes", fake_files.len());
                    }
                    Err(e) => {
                        self.logs.push(format!("Failed to read bin directory: {}", e));
                    }
                }
            }
            _ => {
                self.logs.push("bin directory not found".to_string());
            }
        }
    }

    // ==================== P2: Run Tests ====================

    /// Run configuration tests via PowerShell
    pub fn run_tests(&mut self) {
        self.logs.push("Running configuration tests...".to_string());
        self.update_status = "Running tests...".to_string();

        let test_script = match std::env::current_exe() {
            Ok(exe) => exe.parent().map(|p| p.join("utils").join("test zapret.ps1")),
            Err(_) => None,
        };

        match test_script {
            Some(script) if script.exists() => {
                let mut cmd = std::process::Command::new("powershell");
                
                #[cfg(windows)]
                cmd.creation_flags(CREATE_NO_WINDOW);
                
                match cmd
                    .args(&["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
                    .arg(&script)
                    .output()
                {
                    Ok(output) => {
                        let stdout = String::from_utf8_lossy(&output.stdout).to_string();
                        self.update_status = if output.status.success() {
                            "Tests completed successfully".to_string()
                        } else {
                            "Tests completed with errors".to_string()
                        };
                        self.logs.push(self.update_status.clone());
                        if !stdout.is_empty() {
                            self.logs.extend(stdout.lines().map(|s| s.to_string()));
                        }
                    }
                    Err(e) => {
                        self.update_status = format!("Failed to run tests: {}", e);
                        self.logs.push(self.update_status.clone());
                    }
                }
            }
            _ => {
                self.update_status = "Test script not found".to_string();
                self.logs.push(self.update_status.clone());
            }
        }
    }
}
