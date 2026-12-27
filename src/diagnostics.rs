use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Result of a single diagnostic check
#[derive(Debug, Clone)]
pub struct CheckResult {
    pub name: String,
    pub command: String,
    pub output: String,
    pub success: bool,
    pub timestamp: u64,
    pub duration_ms: u128,
}

/// Aggregated diagnostics report
#[derive(Debug, Clone, Default)]
pub struct DiagnosticsReport {
    pub checks: Vec<CheckResult>,
    pub total_checks: usize,
    pub passed_checks: usize,
    pub failed_checks: usize,
    pub started_at: u64,
    pub completed_at: u64,
}

impl DiagnosticsReport {
    /// Create a new empty report
    pub fn new() -> Self {
        Self {
            started_at: Self::now(),
            ..Default::default()
        }
    }

    /// Add a check result to the report
    pub fn add_check(&mut self, result: CheckResult) {
        self.total_checks += 1;
        if result.success {
            self.passed_checks += 1;
        } else {
            self.failed_checks += 1;
        }
        self.checks.push(result);
    }

    /// Finalize the report
    pub fn finalize(&mut self) {
        self.completed_at = Self::now();
    }

    /// Get a summary string
    pub fn summary(&self) -> String {
        format!(
            "Diagnostics completed: {}/{} checks passed, {} failed. Duration: {}ms",
            self.passed_checks,
            self.total_checks,
            self.failed_checks,
            self.completed_at.saturating_sub(self.started_at)
        )
    }

    /// Get a detailed report as string
    pub fn detailed_report(&self) -> String {
        let mut output = String::new();
        output.push_str(&self.summary());
        output.push_str("\n\n");

        for check in &self.checks {
            output.push_str(&format!("=== {} ===\n", check.name));
            output.push_str(&format!("Command: {}\n", check.command));
            output.push_str(&format!("Status: {}\n", if check.success { "SUCCESS" } else { "FAILED" }));
            output.push_str(&format!("Duration: {}ms\n", check.duration_ms));
            output.push_str(&format!("Output:\n{}\n\n", check.output));
        }

        output
    }

    /// Check if all checks passed
    pub fn all_passed(&self) -> bool {
        self.failed_checks == 0
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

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
        let mut cmd = Command::new("cmd.exe");
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&["/C", bin_path, "Run Diagnostics"])
            .output()
            .map_err(|e| DiagnosticsError::Spawn(e))?;

        Ok(String::from_utf8_lossy(&output.stdout).to_string())
    }

    /// Run full diagnostics with aggregated report
    pub fn run_full_diagnostics() -> DiagnosticsReport {
        let mut report = DiagnosticsReport::new();

        // Check 1: Winsock reset
        let start = SystemTime::now();
        let result = Self::reset_winsock();
        let duration = start.elapsed().unwrap_or_default().as_millis();
        let (output, success) = match result {
            Ok(out) => (out, true),
            Err(e) => (format!("Error: {}", e), false),
        };
        report.add_check(CheckResult {
            name: "Winsock Reset".to_string(),
            command: "netsh winsock reset".to_string(),
            output,
            success,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            duration_ms: duration,
        });

        // Check 2: IP reset
        let start = SystemTime::now();
        let result = Self::reset_ip();
        let duration = start.elapsed().unwrap_or_default().as_millis();
        let (output, success) = match result {
            Ok(out) => (out, true),
            Err(e) => (format!("Error: {}", e), false),
        };
        report.add_check(CheckResult {
            name: "IP Reset".to_string(),
            command: "netsh int ip reset all".to_string(),
            output,
            success,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            duration_ms: duration,
        });

        // Check 3: DNS flush
        let start = SystemTime::now();
        let result = Self::flush_dns();
        let duration = start.elapsed().unwrap_or_default().as_millis();
        let (output, success) = match result {
            Ok(out) => (out, true),
            Err(e) => (format!("Error: {}", e), false),
        };
        report.add_check(CheckResult {
            name: "DNS Flush".to_string(),
            command: "ipconfig /flushdns".to_string(),
            output,
            success,
            timestamp: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
            duration_ms: duration,
        });

        report.finalize();
        report
    }

    fn run_command(args: &[&str]) -> Result<String, DiagnosticsError> {
        let mut cmd = Command::new(args[0]);
        
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        
        let output = cmd
            .args(&args[1..])
            .output()
            .map_err(|e| DiagnosticsError::Spawn(e))?;

        if output.status.success() {
            Ok(String::from_utf8_lossy(&output.stdout).to_string())
        } else {
            Err(DiagnosticsError::CommandFailed(
                String::from_utf8_lossy(&output.stderr).to_string()
            ))
        }
    }
}

/// Diagnostics errors
#[derive(Debug)]
pub enum DiagnosticsError {
    Spawn(std::io::Error),
    CommandFailed(String),
}

impl std::fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiagnosticsError::Spawn(e) => write!(f, "Failed to spawn diagnostics: {}", e),
            DiagnosticsError::CommandFailed(e) => write!(f, "Command failed: {}", e),
        }
    }
}

impl std::error::Error for DiagnosticsError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_diagnostics_report() {
        let mut report = DiagnosticsReport::new();

        // Add a successful check
        report.add_check(CheckResult {
            name: "Test Check".to_string(),
            command: "test".to_string(),
            output: "success".to_string(),
            success: true,
            timestamp: 12345,
            duration_ms: 100,
        });

        // Add a failed check
        report.add_check(CheckResult {
            name: "Failed Check".to_string(),
            command: "test2".to_string(),
            output: "error".to_string(),
            success: false,
            timestamp: 12346,
            duration_ms: 200,
        });

        report.finalize();

        assert_eq!(report.total_checks, 2);
        assert_eq!(report.passed_checks, 1);
        assert_eq!(report.failed_checks, 1);
        assert!(!report.all_passed());

        let summary = report.summary();
        assert!(summary.contains("1/2 checks passed"));
        assert!(summary.contains("1 failed"));
    }

    #[test]
    fn test_diagnostics_report_all_passed() {
        let mut report = DiagnosticsReport::new();

        report.add_check(CheckResult {
            name: "Check 1".to_string(),
            command: "cmd1".to_string(),
            output: "ok".to_string(),
            success: true,
            timestamp: 12345,
            duration_ms: 100,
        });

        report.add_check(CheckResult {
            name: "Check 2".to_string(),
            command: "cmd2".to_string(),
            output: "ok".to_string(),
            success: true,
            timestamp: 12346,
            duration_ms: 150,
        });

        report.finalize();

        assert!(report.all_passed());
        assert_eq!(report.passed_checks, 2);
    }

    #[test]
    fn test_detailed_report() {
        let mut report = DiagnosticsReport::new();

        report.add_check(CheckResult {
            name: "Test".to_string(),
            command: "echo test".to_string(),
            output: "hello".to_string(),
            success: true,
            timestamp: 12345,
            duration_ms: 50,
        });

        report.finalize();

        let detailed = report.detailed_report();
        assert!(detailed.contains("=== Test ==="));
        assert!(detailed.contains("Command: echo test"));
        assert!(detailed.contains("Status: SUCCESS"));
        assert!(detailed.contains("hello"));
    }
}
