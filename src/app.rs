use std::process::Child;
use std::path::PathBuf;
use crate::zapret::{ProcessAdapter, ServiceAdapter};
use crate::config::UserLists;
use crate::diagnostics::Diagnostics;

/// Application sections for navigation
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Service,
    Strategies,
    Settings,
    Diagnostics,
    Logs,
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
}

impl AppState {
    pub fn new() -> Self {
        let mut state = Self::default();
        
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
    
    /// Reload lists from disk
    pub fn reload_lists(&mut self) {
        if let Some(lists) = &self.lists {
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
        if let Some(lists) = &self.lists {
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
        self.logs.push("Running diagnostics...".to_string());
        
        let mut output = String::new();
        
        // Reset winsock
        match Diagnostics::reset_winsock() {
            Ok(result) => {
                output.push_str("=== netsh winsock reset ===\n");
                output.push_str(&result);
                output.push_str("\n\n");
            }
            Err(e) => {
                output.push_str(&format!("Error running netsh winsock reset: {}\n\n", e));
            }
        }
        
        // Reset IP
        match Diagnostics::reset_ip() {
            Ok(result) => {
                output.push_str("=== netsh int ip reset ===\n");
                output.push_str(&result);
                output.push_str("\n\n");
            }
            Err(e) => {
                output.push_str(&format!("Error running netsh int ip reset: {}\n\n", e));
            }
        }
        
        // Flush DNS
        match Diagnostics::flush_dns() {
            Ok(result) => {
                output.push_str("=== ipconfig /flushdns ===\n");
                output.push_str(&result);
                output.push_str("\n\n");
            }
            Err(e) => {
                output.push_str(&format!("Error running ipconfig /flushdns: {}\n\n", e));
            }
        }
        
        self.diagnostics_output = output;
        self.logs.push("Diagnostics completed".to_string());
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
    }

    /// Install zapret as a Windows service
    pub fn install_service(&mut self) -> Result<(), String> {
        let bin_path = std::env::current_exe()
            .map_err(|e| format!("Failed to get exe path: {}", e))?
            .parent()
            .map(|p| p.join("bin").join("winws2.exe"))
            .ok_or("Failed to construct bin path")?;

        if !bin_path.exists() {
            return Err(format!("winws2.exe not found at {:?}", bin_path));
        }

        let bin_path_str = bin_path.to_string_lossy().to_string();
        
        // Build args string for the service (default to general strategy)
        let args = "--strategy=general";
        
        match ServiceAdapter::install_service("zapret", &bin_path_str, args) {
            Ok(_) => {
                self.logs.push("Service 'zapret' installed successfully".to_string());
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.logs.push(format!("Failed to install service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Remove zapret service
    pub fn remove_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::remove_service("zapret") {
            Ok(_) => {
                self.logs.push("Service 'zapret' removed successfully".to_string());
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.logs.push(format!("Failed to remove service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Start the zapret service
    pub fn start_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::start_service("zapret") {
            Ok(_) => {
                self.logs.push("Service 'zapret' started".to_string());
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.logs.push(format!("Failed to start service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Stop the zapret service
    pub fn stop_service(&mut self) -> Result<(), String> {
        match ServiceAdapter::stop_service("zapret") {
            Ok(_) => {
                self.logs.push("Service 'zapret' stopped".to_string());
                self.check_service_status();
                Ok(())
            }
            Err(e) => {
                self.logs.push(format!("Failed to stop service: {}", e));
                Err(e.to_string())
            }
        }
    }

    /// Start a strategy using winws2.exe
    pub fn start_strategy(&mut self, strategy_name: &str) -> Result<(), String> {
        // Stop existing process if any
        self.stop_strategy()?;

        let bin_path = std::env::current_exe()
            .map_err(|e| format!("Failed to get exe path: {}", e))?
            .parent()
            .map(|p| p.join("bin").join("winws2.exe"))
            .ok_or("Failed to construct bin path")?;

        if !bin_path.exists() {
            return Err(format!("winws2.exe not found at {:?}", bin_path));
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
                self.logs.push(format!("Strategy {} started", strategy_name));
                self.logs.extend(output.stdout.lines().map(|s| s.to_string()));
                if !output.stderr.is_empty() {
                    self.logs.extend(output.stderr.lines().map(|s| s.to_string()));
                }
                self.active_strategy = Some(strategy_name.to_string());
                Ok(())
            }
            Err(e) => {
                self.logs.push(format!("Failed to start strategy {}: {}", strategy_name, e));
                Err(e.to_string())
            }
        }
    }

    /// Stop the running strategy
    pub fn stop_strategy(&mut self) -> Result<(), String> {
        if let Some(mut child) = self.process.take() {
            match child.kill() {
                Ok(_) => {
                    self.logs.push("Strategy stopped".to_string());
                    self.active_strategy = None;
                    Ok(())
                }
                Err(e) => {
                    self.logs.push(format!("Failed to stop strategy: {}", e));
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
}
