use std::process::Command;

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Result of a command execution with captured output
#[derive(Debug, Clone)]
pub struct CommandOutput {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
}

/// Adapter for managing Windows services (sc create/delete/query)
pub struct ServiceAdapter;

impl ServiceAdapter {
    /// Install zapret as a Windows service
    pub fn install_service(service_name: &str, bin_path: &str, args: &str) -> Result<CommandOutput, ServiceError> {
        // Build binPath with arguments: "path\to\winws2.exe" args
        let bin_path_with_args = format!("\"{}\" {}", bin_path, args);
        
        let mut cmd = Command::new("sc.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&[
                "create",
                service_name,
                "binPath=",
                &bin_path_with_args,
                "start=",
                "auto",
            ])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        let result = CommandOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        };

        if result.success {
            Ok(result)
        } else {
            Err(ServiceError::Sc(std::io::Error::new(
                std::io::ErrorKind::Other,
                result.stderr.clone(),
            )))
        }
    }

    /// Remove zapret service
    pub fn remove_service(service_name: &str) -> Result<CommandOutput, ServiceError> {
        let mut cmd = Command::new("sc.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["delete", service_name])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        let result = CommandOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        };

        if result.success {
            Ok(result)
        } else {
            Err(ServiceError::Sc(std::io::Error::new(
                std::io::ErrorKind::Other,
                result.stderr.clone(),
            )))
        }
    }

    /// Check if service exists and its status
    pub fn query_service(service_name: &str) -> Result<ServiceStatus, ServiceError> {
        let mut cmd = Command::new("sc.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["query", service_name])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            Ok(ServiceStatus::from_sc_query(&stdout))
        } else {
            // Service doesn't exist
            Ok(ServiceStatus::NotFound)
        }
    }

    /// Start service
    pub fn start_service(service_name: &str) -> Result<CommandOutput, ServiceError> {
        let mut cmd = Command::new("sc.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["start", service_name])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        let result = CommandOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        };

        if result.success {
            Ok(result)
        } else {
            Err(sc_failure_error(&output))
        }
    }

    /// Stop service
    pub fn stop_service(service_name: &str) -> Result<CommandOutput, ServiceError> {
        let mut cmd = Command::new("sc.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["stop", service_name])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        let result = CommandOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        };

        if result.success {
            Ok(result)
        } else {
            Err(sc_failure_error(&output))
        }
    }

    /// Read current strategy from Windows registry
    /// Queries HKLM\System\CurrentControlSet\Services\zapret for strategy value
    pub fn read_strategy_from_registry(service_name: &str) -> Result<Option<String>, ServiceError> {
        let registry_path = format!(r"HKLM\System\CurrentControlSet\Services\{}", service_name);
        
        let mut cmd = Command::new("reg");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["query", &registry_path, "/v", "zapret-discord-youtube"])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        if output.status.success() {
            let stdout = String::from_utf8_lossy(&output.stdout).to_string();
            
            // Parse the output to extract the strategy value
            // Format: "    zapret-discord-youtube    REG_SZ    <strategy>"
            for line in stdout.lines() {
                if line.contains("zapret-discord-youtube") {
                    if let Some(value) = line.split_whitespace().last() {
                        return Ok(Some(value.to_string()));
                    }
                }
            }
            
            Ok(None)
        } else {
            // Registry key doesn't exist or no value
            Ok(None)
        }
    }

    /// Write strategy to Windows registry
    /// Sets HKLM\System\CurrentControlSet\Services\zapret\zapret-discord-youtube
    pub fn write_strategy_to_registry(service_name: &str, strategy: &str) -> Result<(), ServiceError> {
        let registry_path = format!(r"HKLM\System\CurrentControlSet\Services\{}", service_name);
        
        let mut cmd = Command::new("reg");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["add", &registry_path, "/v", "zapret-discord-youtube", "/t", "REG_SZ", "/d", strategy, "/f"])
            .output()
            .map_err(|e| ServiceError::Sc(e))?;

        if output.status.success() {
            Ok(())
        } else {
            Err(ServiceError::Sc(std::io::Error::new(
                std::io::ErrorKind::Other,
                String::from_utf8_lossy(&output.stderr).to_string(),
            )))
        }
    }

    /// Restart service (stop + start)
    pub fn restart_service(service_name: &str) -> Result<CommandOutput, ServiceError> {
        // Stop the service (ignore errors if already stopped)
        let _ = Self::stop_service(service_name);
        
        // Wait a bit for the service to stop
        std::thread::sleep(std::time::Duration::from_millis(500));
        
        // Start the service
        Self::start_service(service_name)
    }
}

/// Service status from sc query
#[derive(Debug, Clone, PartialEq)]
pub enum ServiceStatus {
    NotFound,
    Running,
    Stopped,
    StartPending,
    StopPending,
    Unknown(String),
}

impl ServiceStatus {
    fn from_sc_query(output: &str) -> Self {
        if output.contains("RUNNING") {
            ServiceStatus::Running
        } else if output.contains("STOPPED") {
            ServiceStatus::Stopped
        } else if output.contains("START_PENDING") {
            ServiceStatus::StartPending
        } else if output.contains("STOP_PENDING") {
            ServiceStatus::StopPending
        } else {
            ServiceStatus::Unknown(output.to_string())
        }
    }
}

/// Service management errors
#[derive(Debug)]
pub enum ServiceError {
    Sc(std::io::Error),
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ServiceError::Sc(e) => write!(f, "Service control error: {}", e),
        }
    }
}

impl std::error::Error for ServiceError {}

/// The error text for a failed `sc.exe` call. sc.exe prints its "[SC] …
/// FAILED …" verdicts to stdout, not stderr — reading only stderr produced
/// bare "Service control error: " with no cause (e.g. access denied without
/// admin rights). Take whichever stream carries text, falling back to the
/// exit code.
fn sc_failure_error(output: &std::process::Output) -> ServiceError {
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    let detail = if !stderr.is_empty() {
        stderr
    } else if !stdout.is_empty() {
        stdout
    } else {
        format!("sc.exe завершился с кодом {}", output.status.code().unwrap_or(-1))
    };
    ServiceError::Sc(std::io::Error::new(std::io::ErrorKind::Other, detail))
}
