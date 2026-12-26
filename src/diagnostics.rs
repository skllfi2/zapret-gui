use std::process::Command;

/// Run system diagnostics (netsh, ipconfig, etc.)
pub struct Diagnostics;

impl Diagnostics {
    /// Run netsh winsock reset
    pub fn reset_winsock() -> Result<String, DiagnosticsError> {
        Self::run_command(&["netsh", "winsock", "reset"])
    }

    /// Run netsh int ip reset
    pub fn reset_ip() -> Result<String, DiagnosticsError> {
        Self::run_command(&["netsh", "int", "ip", "reset", "all"])
    }

    /// Run ipconfig /flushdns
    pub fn flush_dns() -> Result<String, DiagnosticsError> {
        Self::run_command(&["ipconfig", "/flushdns"])
    }

    /// Run service.bat diagnostics
    pub fn run_service_diagnostics(bin_path: &str) -> Result<String, DiagnosticsError> {
        let output = Command::new("cmd.exe")
            .args(&["/C", bin_path, "Run Diagnostics"])
            .output()
            .map_err(|e| DiagnosticsError::Spawn(e))?;

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    fn run_command(args: &[&str]) -> Result<String, DiagnosticsError> {
        let output = Command::new(args[0])
            .args(&args[1..])
            .output()
            .map_err(|e| DiagnosticsError::Spawn(e))?;

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }
}

/// Diagnostics errors
#[derive(Debug)]
pub enum DiagnosticsError {
    Spawn(std::io::Error),
}

impl std::fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiagnosticsError::Spawn(e) => write!(f, "Failed to spawn diagnostics: {}", e),
        }
    }
}

impl std::error::Error for DiagnosticsError {}
