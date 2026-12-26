use crate::config::UserLists;

/// Settings view: edit user lists and hosts
pub struct SettingsView;

impl SettingsView {
    pub fn new() -> Self {
        Self
    }

    /// Render the settings view (placeholder)
    pub fn render(&self, lists: &UserLists) -> String {
        let mut output = String::new();

        output.push_str("=== Settings ===\n\n");

        // List of config files
        match lists.list_files() {
            Ok(files) => {
                output.push_str("Config files:\n");
                for file in files {
                    output.push_str(&format!("  - {}\n", file));
                }
            }
            Err(e) => {
                output.push_str(&format!("Error reading config files: {}\n", e));
            }
        }

        output
    }
}

impl Default for SettingsView {
    fn default() -> Self {
        Self::new()
    }
}
