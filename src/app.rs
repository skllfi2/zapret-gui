/// Main application state
#[derive(Debug)]
pub struct AppState {
    pub active_strategy: Option<String>,
    pub service_installed: bool,
    pub service_running: bool,
    pub is_admin: bool,
}

impl AppState {
    pub fn new() -> Self {
        Self {
            active_strategy: None,
            service_installed: false,
            service_running: false,
            is_admin: false,
        }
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
}

impl Default for AppState {
    fn default() -> Self {
        Self::new()
    }
}
