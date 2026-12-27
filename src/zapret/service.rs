use std::process::Command;

/// Adapter for managing Windows services (sc create/delete/query)
pub struct ServiceAdapter;

impl ServiceAdapter {
    /// Install zapret as a Windows service
    pub fn install_service(service_name: &str, bin_path: &str, args: &str) -> Result<(), ServiceError> {
        // Build binPath with arguments: "path\to\winws2.exe" args
        let bin_path_with_args = format!("\"{}\" {}", bin_path, args);
        
        let output = Command::new("sc.exe")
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

        if output.status.success() {
            Ok(())
        } else {
            Err(ServiceError::Sc(std::io::Error::new(
                std::io::ErrorKind::Other,
                String::from_utf8_lossy(&output.stderr).to_string(),
            )))
        }
    }

    /// Remove zapret service
    pub fn remove_service(service_name: &str) -> Result<(), ServiceError> {
        let output = Command::new("sc.exe")
            .args(&["delete", service_name])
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

    /// Check if service exists and its status
    pub fn query_service(service_name: &str) -> Result<ServiceStatus, ServiceError> {
        let output = Command::new("sc.exe")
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
    pub fn start_service(service_name: &str) -> Result<(), ServiceError> {
        let output = Command::new("sc.exe")
            .args(&["start", service_name])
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

    /// Stop service
    pub fn stop_service(service_name: &str) -> Result<(), ServiceError> {
        let output = Command::new("sc.exe")
            .args(&["stop", service_name])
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
