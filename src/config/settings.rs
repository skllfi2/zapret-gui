use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

/// User settings persisted to disk
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSettings {
    /// Last active section (0=Service, 1=Strategies, 2=Settings, 3=Diagnostics, 4=Logs)
    pub last_section: u8,
    /// Dark mode preference (currently always true, but saved for future)
    pub dark_mode: bool,
    /// Window width
    pub window_width: f32,
    /// Window height
    pub window_height: f32,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            last_section: 0,
            dark_mode: true,
            window_width: 900.0,
            window_height: 650.0,
        }
    }
}

impl UserSettings {
    /// Load settings from file
    pub fn load(path: &Path) -> Self {
        fs::read_to_string(path)
            .ok()
            .and_then(|content| serde_json::from_str(&content).ok())
            .unwrap_or_default()
    }

    /// Save settings to file
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| SettingsError::Serialize(e.to_string()))?;
        
        fs::write(path, content)
            .map_err(|e| SettingsError::Io(e))?;
        
        Ok(())
    }

    /// Get the default settings file path (next to executable)
    pub fn default_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("zapret-gui-settings.json")))
            .unwrap_or_else(|| PathBuf::from("zapret-gui-settings.json"))
    }

    /// Export settings to a specific file
    pub fn export_to(&self, path: &Path) -> Result<(), SettingsError> {
        self.save(path)
    }

    /// Import settings from a specific file
    pub fn import_from(path: &Path) -> Result<Self, SettingsError> {
        let content = fs::read_to_string(path)
            .map_err(|e| SettingsError::Io(e))?;
        
        serde_json::from_str(&content)
            .map_err(|e| SettingsError::Serialize(e.to_string()))
    }
}

/// Settings errors
#[derive(Debug)]
pub enum SettingsError {
    Io(std::io::Error),
    Serialize(String),
}

impl std::fmt::Display for SettingsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettingsError::Io(e) => write!(f, "IO error: {}", e),
            SettingsError::Serialize(e) => write!(f, "Serialization error: {}", e),
        }
    }
}

impl std::error::Error for SettingsError {}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_settings_default() {
        let settings = UserSettings::default();
        assert_eq!(settings.last_section, 0);
        assert!(settings.dark_mode);
        assert_eq!(settings.window_width, 900.0);
        assert_eq!(settings.window_height, 650.0);
    }

    #[test]
    fn test_settings_save_load() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("settings.json");
        
        let settings = UserSettings {
            last_section: 2,
            dark_mode: false,
            window_width: 1024.0,
            window_height: 768.0,
        };
        
        // Save
        settings.save(&path).unwrap();
        
        // Load
        let loaded = UserSettings::load(&path);
        assert_eq!(loaded.last_section, 2);
        assert!(!loaded.dark_mode);
        assert_eq!(loaded.window_width, 1024.0);
        assert_eq!(loaded.window_height, 768.0);
    }

    #[test]
    fn test_settings_load_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("nonexistent.json");
        
        // Should return default settings
        let settings = UserSettings::load(&path);
        assert_eq!(settings.last_section, 0);
        assert!(settings.dark_mode);
    }
}
