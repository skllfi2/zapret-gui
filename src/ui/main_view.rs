use crate::app::AppState;
use crate::zapret::Strategy;

/// Main view: strategy list, install/remove/start/stop buttons, service status
pub struct MainView;

impl MainView {
    pub fn new() -> Self {
        Self
    }

    /// Render the main view (placeholder)
    pub fn render(&self, state: &AppState) -> String {
        let mut output = String::new();

        output.push_str("=== Zapret GUI ===\n\n");

        // Service status
        output.push_str(&format!(
            "Service: {}\n",
            if state.service_installed { "Installed" } else { "Not installed" }
        ));
        output.push_str(&format!(
            "Running: {}\n",
            if state.service_running { "Yes" } else { "No" }
        ));
        output.push_str(&format!(
            "Admin: {}\n\n",
            if state.is_admin { "Yes" } else { "No" }
        ));

        // Available strategies
        output.push_str("Available strategies:\n");
        for strategy in Strategy::available() {
            output.push_str(&format!(
                "  - {}: {}\n",
                strategy.name, strategy.description
            ));
        }

        output
    }
}

impl Default for MainView {
    fn default() -> Self {
        Self::new()
    }
}
