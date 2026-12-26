/// Logs view: displays stdout/stderr from child processes
pub struct LogsView {
    logs: Vec<String>,
}

impl LogsView {
    pub fn new() -> Self {
        Self { logs: Vec::new() }
    }

    /// Append a log line
    pub fn append(&mut self, line: String) {
        self.logs.push(line);
    }

    /// Clear all logs
    pub fn clear(&mut self) {
        self.logs.clear();
    }

    /// Render the logs view (placeholder)
    pub fn render(&self) -> String {
        let mut output = String::new();

        output.push_str("=== Logs ===\n\n");

        if self.logs.is_empty() {
            output.push_str("No logs yet.\n");
        } else {
            for line in &self.logs {
                output.push_str(line);
                output.push('\n');
            }
        }

        output
    }

    /// Get number of log lines
    pub fn len(&self) -> usize {
        self.logs.len()
    }

    /// Check if logs are empty
    pub fn is_empty(&self) -> bool {
        self.logs.is_empty()
    }
}

impl Default for LogsView {
    fn default() -> Self {
        Self::new()
    }
}
