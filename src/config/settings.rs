use std::fs;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

/// Appearance mode: follow the OS theme, or pinned to light/dark.
///
/// Serializes as a lowercase string ("system"/"light"/"dark"). Settings files
/// written before this field existed carry only the legacy `dark_mode` bool —
/// [`UserSettings::theme_mode_or_legacy`] bridges the two, mapping an old
/// explicit choice to Light/Dark.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ThemeMode {
    /// Follow the Windows theme — auto-detected, and updated live when the
    /// OS theme changes (the runtime re-reads it on WM_SETTINGCHANGE and
    /// requests a redraw).
    #[default]
    System,
    Light,
    Dark,
}

impl ThemeMode {
    /// Labels for the Settings segmented control, in [`ThemeMode::index`] order.
    pub const LABELS: [&'static str; 3] = ["Системная", "Светлая", "Темная"];

    /// The segment index of this mode.
    pub fn index(self) -> usize {
        match self {
            ThemeMode::System => 0,
            ThemeMode::Light => 1,
            ThemeMode::Dark => 2,
        }
    }

    /// The mode for a segment index (out of range falls back to System).
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => ThemeMode::Light,
            2 => ThemeMode::Dark,
            _ => ThemeMode::System,
        }
    }
}

/// Which section opens at app start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StartupPage {
    /// Always the start page («Служба») — the default behaviour.
    #[default]
    Default,
    /// The section that was open when the app last closed (`last_section`).
    Last,
}

impl StartupPage {
    /// Labels for the Settings segmented control, in [`StartupPage::index`] order.
    pub const LABELS: [&'static str; 2] = ["Стартовая", "Последняя открытая"];

    /// The segment index of this mode.
    pub fn index(self) -> usize {
        match self {
            StartupPage::Default => 0,
            StartupPage::Last => 1,
        }
    }

    /// The mode for a segment index (out of range falls back to Default).
    pub fn from_index(index: usize) -> Self {
        match index {
            1 => StartupPage::Last,
            _ => StartupPage::Default,
        }
    }
}

/// User settings persisted to disk
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserSettings {
    /// Last active section (0=Service, 1=Strategies, 2=Settings, 3=Diagnostics, 4=Logs)
    pub last_section: u8,
    /// Which section opens at start; None in files written before the field
    /// existed — they get the default (the start page), like a fresh install.
    #[serde(default)]
    pub startup_page: Option<StartupPage>,
    /// Dark mode preference (currently always true, but saved for future)
    pub dark_mode: bool,
    /// Appearance mode; None in files written before the field existed (they
    /// carry the legacy `dark_mode` bool instead — see
    /// [`UserSettings::theme_mode_or_legacy`]).
    #[serde(default)]
    pub theme_mode: Option<ThemeMode>,
    /// Windows 11 style (Fluent / Mica): the translucent «layer on Mica» appearance
    /// with the system backdrop. `#[serde(default)]` keeps files written before the
    /// field existed loading as `false` (the standard opaque theme). Windows-only in
    /// effect — the backdrop never activates below Windows 11 22H2 — and the toggle
    /// is hidden on other platforms.
    #[serde(default)]
    pub win11_style: bool,
    /// Window width
    pub window_width: f32,
    /// Window height
    pub window_height: f32,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            last_section: 0,
            startup_page: Some(StartupPage::Default),
            dark_mode: true,
            // A fresh install follows the OS; the legacy bool stays for the
            // old readers of the file.
            theme_mode: Some(ThemeMode::System),
            // The standard opaque theme; «Windows 11 Style» is opt-in.
            win11_style: false,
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

    /// The appearance mode to run with: the persisted `theme_mode` when the
    /// file has one; otherwise the legacy `dark_mode` bool maps to an explicit
    /// Light/Dark — an old file always recorded a deliberate choice, so it
    /// must not silently become "follow the system".
    pub fn theme_mode_or_legacy(&self) -> ThemeMode {
        self.theme_mode.unwrap_or(if self.dark_mode {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        })
    }

    /// Save settings to file (creating the parent directory when missing)
    pub fn save(&self, path: &Path) -> Result<(), SettingsError> {
        let content = serde_json::to_string_pretty(self)
            .map_err(|e| SettingsError::Serialize(e.to_string()))?;

        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }

        fs::write(path, content)
            .map_err(|e| SettingsError::Io(e))?;

        Ok(())
    }

    /// The default settings file path: `%APPDATA%\Zapret GUI\zapret-gui-settings.json`.
    ///
    /// Preferences live in the user data dir, not next to the exe: the installer
    /// owns the install root and staged swaps replace it wholesale, so settings
    /// beside the exe would die on every reinstall or update. Falls back to the
    /// exe's directory when APPDATA is unavailable.
    pub fn default_path() -> PathBuf {
        crate::install::data_dir()
            .map(|dir| dir.join("zapret-gui-settings.json"))
            .unwrap_or_else(|| {
                std::env::current_exe()
                    .ok()
                    .and_then(|p| p.parent().map(|p| p.join("zapret-gui-settings.json")))
                    .unwrap_or_else(|| PathBuf::from("zapret-gui-settings.json"))
            })
    }

    /// One-time migration of the pre-installer settings location (next to the
    /// exe) into the data dir. The legacy file is left in place — harmless, and
    /// a rollback path for older builds.
    pub fn migrate_from_legacy() {
        let new_path = UserSettings::default_path();
        if new_path.exists() {
            return;
        }
        let legacy = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.join("zapret-gui-settings.json")));
        if let Some(legacy) = legacy {
            if legacy.exists() {
                if let Some(parent) = new_path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let _ = fs::copy(&legacy, &new_path);
            }
        }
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
        // A fresh install follows the OS theme.
        assert_eq!(settings.theme_mode, Some(ThemeMode::System));
        // The standard opaque theme; «Windows 11 Style» is opt-in.
        assert!(!settings.win11_style);
        assert_eq!(settings.window_width, 900.0);
        assert_eq!(settings.window_height, 650.0);
    }

    #[test]
    fn test_settings_save_load() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("settings.json");
        
        let settings = UserSettings {
            last_section: 2,
            startup_page: Some(StartupPage::Last),
            dark_mode: false,
            theme_mode: Some(ThemeMode::Light),
            win11_style: true,
            window_width: 1024.0,
            window_height: 768.0,
        };
        
        // Save
        settings.save(&path).unwrap();
        
        // Load
        let loaded = UserSettings::load(&path);
        assert_eq!(loaded.last_section, 2);
        assert!(!loaded.dark_mode);
        assert_eq!(loaded.theme_mode, Some(ThemeMode::Light));
        assert!(loaded.win11_style);
        assert_eq!(loaded.window_width, 1024.0);
        assert_eq!(loaded.window_height, 768.0);
    }

    /// A settings file written before `win11_style` existed must load as the standard
    /// opaque theme — the field defaults to `false` instead of failing to parse.
    #[test]
    fn test_win11_style_defaults_for_old_files() {
        let legacy = r#"{
  "last_section": 0,
  "dark_mode": true,
  "theme_mode": "system",
  "window_width": 900.0,
  "window_height": 650.0
}"#;
        let settings: UserSettings = serde_json::from_str(legacy).unwrap();
        assert!(!settings.win11_style);
        // And the default construct carries it too.
        assert!(!UserSettings::default().win11_style);
    }

    #[test]
    fn test_settings_load_nonexistent() {
        let temp_dir = TempDir::new().unwrap();
        let path = temp_dir.path().join("nonexistent.json");
        
        // Should return default settings
        let settings = UserSettings::load(&path);
        assert_eq!(settings.last_section, 0);
        assert!(settings.dark_mode);
        assert_eq!(settings.theme_mode_or_legacy(), ThemeMode::System);
    }

    /// A settings file written before `theme_mode` existed (the shape every
    /// installed copy has today) must keep its deliberate Light/Dark choice —
    /// not silently become "follow the system".
    #[test]
    fn test_legacy_file_maps_dark_mode_to_explicit_choice() {
        let legacy = r#"{
  "last_section": 2,
  "dark_mode": true,
  "window_width": 1100.0,
  "window_height": 700.0
}"#;
        let settings: UserSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.theme_mode, None);
        assert_eq!(settings.theme_mode_or_legacy(), ThemeMode::Dark);

        let legacy_light = legacy.replace("\"dark_mode\": true", "\"dark_mode\": false");
        let settings: UserSettings = serde_json::from_str(&legacy_light).unwrap();
        assert_eq!(settings.theme_mode_or_legacy(), ThemeMode::Light);
    }

    #[test]
    fn test_theme_mode_serializes_as_lowercase_strings() {
        let json = serde_json::to_string(&ThemeMode::System).unwrap();
        assert_eq!(json, "\"system\"");
        let json = serde_json::to_string(&ThemeMode::Dark).unwrap();
        assert_eq!(json, "\"dark\"");
        let mode: ThemeMode = serde_json::from_str("\"light\"").unwrap();
        assert_eq!(mode, ThemeMode::Light);
    }

    #[test]
    fn test_theme_mode_index_roundtrip() {
        for mode in [ThemeMode::System, ThemeMode::Light, ThemeMode::Dark] {
            assert_eq!(ThemeMode::from_index(mode.index()), mode);
        }
        // Out-of-range indices fall back to System.
        assert_eq!(ThemeMode::from_index(7), ThemeMode::System);
        assert_eq!(ThemeMode::LABELS.len(), 3);
    }

    #[test]
    fn test_startup_page_serialization_and_migration() {
        // serde: lowercase strings, like ThemeMode.
        assert_eq!(serde_json::to_string(&StartupPage::Default).unwrap(), "\"default\"");
        assert_eq!(serde_json::to_string(&StartupPage::Last).unwrap(), "\"last\"");
        // A file written before the field existed (None) gets the default —
        // the start page — like a fresh install.
        let legacy = r#"{"last_section": 2, "dark_mode": true, "window_width": 900.0, "window_height": 650.0}"#;
        let settings: UserSettings = serde_json::from_str(legacy).unwrap();
        assert_eq!(settings.startup_page, None);
        assert_eq!(settings.startup_page.unwrap_or_default(), StartupPage::Default);
        // Roundtrip keeps an explicit choice.
        let mut s = UserSettings::default();
        s.startup_page = Some(StartupPage::Last);
        let json = serde_json::to_string(&s).unwrap();
        let back: UserSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.startup_page, Some(StartupPage::Last));
    }

    #[test]
    fn test_startup_page_index_roundtrip() {
        for mode in [StartupPage::Default, StartupPage::Last] {
            assert_eq!(StartupPage::from_index(mode.index()), mode);
        }
        // Out-of-range indices fall back to Default.
        assert_eq!(StartupPage::from_index(9), StartupPage::Default);
        assert_eq!(StartupPage::LABELS.len(), 2);
    }
}
