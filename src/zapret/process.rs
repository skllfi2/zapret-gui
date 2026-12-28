use std::process::{Child, Command, Stdio};

/// Adapter for running zapret processes (winws2.exe, service.bat, etc.)
pub struct ProcessAdapter {
    bin_path: String,
}

impl ProcessAdapter {
    pub fn new(bin_path: String) -> Self {
        Self { bin_path }
    }

    /// Run a strategy with winws2.exe (blocking)
    pub fn run_strategy(&self, args: &[String]) -> Result<ProcessOutput, ProcessError> {
        let output = Command::new(&self.bin_path)
            .args(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| ProcessError::Spawn(e))?;

        Ok(ProcessOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        })
    }

    /// Spawn a strategy with winws2.exe (non-blocking, returns child process).
    /// Stdio is null, not piped: the strategy runs indefinitely and nobody reads
    /// the pipes, so a chatty winws2 would fill the OS pipe buffer and stall.
    pub fn spawn_strategy(&self, args: &[String]) -> Result<Child, ProcessError> {
        let child = Command::new(&self.bin_path)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| ProcessError::Spawn(e))?;

        Ok(child)
    }

    /// Run service.bat with a command
    pub fn run_service_bat(&self, command: &str) -> Result<ProcessOutput, ProcessError> {
        let output = Command::new("cmd.exe")
            .args(&["/C", "service.bat", command])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .map_err(|e| ProcessError::Spawn(e))?;

        Ok(ProcessOutput {
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            success: output.status.success(),
        })
    }
}

/// Output from a process
#[derive(Debug, Clone)]
pub struct ProcessOutput {
    pub stdout: String,
    pub stderr: String,
    pub success: bool,
}

/// Process execution errors
#[derive(Debug)]
pub enum ProcessError {
    Spawn(std::io::Error),
}

impl std::fmt::Display for ProcessError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProcessError::Spawn(e) => write!(f, "Failed to spawn process: {}", e),
        }
    }
}

impl std::error::Error for ProcessError {}
