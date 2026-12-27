use std::process::Child;
use crate::zapret::ProcessAdapter;

/// Main application state
#[derive(Debug, Default)]
pub struct AppState {
    pub active_strategy: Option<String>,
    pub service_installed: bool,
    pub service_running: bool,
    pub is_admin: bool,
    pub process: Option<Child>,
    pub logs: Vec<String>,
}

impl AppState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Check if running with admin privileges
    pub fn check_admin(&mut self) {
        // TODO: Use windows-rs to check admin status
        self.is_admin = false;
    }

    /// Check if service is installed and running
    pub fn check_service_status(&mut self) {
        // TODO: Use sc query to check service status
        self.service_installed = false;
        self.service_running = false;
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
