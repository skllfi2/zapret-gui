/// Reusable UI components
pub struct StrategyButton {
    pub name: String,
    pub description: String,
}

impl StrategyButton {
    pub fn new(name: String, description: String) -> Self {
        Self { name, description }
    }

    /// Render as Rune element (placeholder)
    pub fn render(&self) -> String {
        format!("[Strategy: {} - {}]", self.name, self.description)
    }
}

/// Status indicator pill
pub struct StatusPill {
    pub label: String,
    pub is_success: bool,
}

impl StatusPill {
    pub fn new(label: String, is_success: bool) -> Self {
        Self { label, is_success }
    }

    pub fn render(&self) -> String {
        format!("[{}: {}]", if self.is_success { "✓" } else { "✗" }, self.label)
    }
}
