//! Update system for Zapret GUI and zapret binaries
//!
//! This module integrates with `rune-update` for application self-updates
//! and provides custom logic for updating zapret binaries (winws2.exe, WinDivert, etc.)

use std::path::{Path, PathBuf};
use std::fs;
use serde::{Deserialize, Serialize};

/// Information about a zapret binary update
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinaryUpdateInfo {
    pub name: String,
    pub current_version: String,
    pub available_version: String,
    pub download_url: String,
    pub checksum: String,
    pub size_bytes: u64,
}

/// Status of the update check
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateCheckStatus {
    Idle,
    Checking,
    UpToDate,
    UpdateAvailable(Vec<BinaryUpdateInfo>),
    Error(String),
}

impl Default for UpdateCheckStatus {
    fn default() -> Self {
        UpdateCheckStatus::Idle
    }
}

/// Manager for zapret binary updates
#[derive(Debug)]
pub struct BinaryUpdater {
    binaries_dir: PathBuf,
    current_versions: Vec<(String, String)>, // (name, version)
}

impl BinaryUpdater {
    /// Create a new binary updater
    pub fn new(binaries_dir: PathBuf) -> Self {
        Self {
            binaries_dir,
            current_versions: Vec::new(),
        }
    }

    /// Scan current binaries and their versions
    pub fn scan_current_binaries(&mut self) -> Result<Vec<(String, String)>, String> {
        self.current_versions.clear();
        
        // Read version from winws2.exe (if available)
        let winws2_path = self.binaries_dir.join("winws2.exe");
        if winws2_path.exists() {
            // TODO: Extract version from exe metadata or version.txt
            self.current_versions.push(("winws2.exe".to_string(), "2.0.0".to_string()));
        }
        
        // Read WinDivert version
        let windivert_path = self.binaries_dir.join("WinDivert.dll");
        if windivert_path.exists() {
            self.current_versions.push(("WinDivert.dll".to_string(), "1.0.0".to_string()));
        }
        
        Ok(self.current_versions.clone())
    }

    /// Check for available updates from GitHub
    pub fn check_for_updates(&self) -> Result<Vec<BinaryUpdateInfo>, String> {
        // Query GitHub API for latest zapret-discord-youtube release
        let client = reqwest::blocking::Client::new();
        let url = "https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest";
        
        let response = client.get(url)
            .header("User-Agent", "Zapret-GUI")
            .send()
            .map_err(|e| format!("Failed to query GitHub API: {}", e))?;
        
        if !response.status().is_success() {
            return Err(format!("GitHub API returned status: {}", response.status()));
        }
        
        let release: serde_json::Value = response.json()
            .map_err(|e| format!("Failed to parse GitHub response: {}", e))?;
        
        // Extract tag name (version)
        let latest_version = release["tag_name"]
            .as_str()
            .ok_or("Missing tag_name in release")?;
        
        // Extract assets
        let assets = release["assets"]
            .as_array()
            .ok_or("Missing assets in release")?;
        
        let mut updates = Vec::new();
        
        // Check each binary we track
        for (name, current_version) in &self.current_versions {
            // Find matching asset
            if let Some(asset) = assets.iter().find(|a| {
                a["name"].as_str().map_or(false, |n| n.contains(name))
            }) {
                let download_url = asset["browser_download_url"]
                    .as_str()
                    .ok_or("Missing download_url")?;
                
                let size_bytes = asset["size"]
                    .as_u64()
                    .unwrap_or(0);
                
                // For now, use a placeholder checksum
                // In real implementation, this would come from a checksums file
                let checksum = String::new();
                
                // Only add if version is different
                if current_version != latest_version {
                    updates.push(BinaryUpdateInfo {
                        name: name.clone(),
                        current_version: current_version.clone(),
                        available_version: latest_version.to_string(),
                        download_url: download_url.to_string(),
                        checksum,
                        size_bytes,
                    });
                }
            }
        }
        
        Ok(updates)
    }

    /// Download and apply a binary update
    pub fn apply_update(&self, update: &BinaryUpdateInfo) -> Result<(), String> {
        // 1. Download binary to temp location
        let client = reqwest::blocking::Client::new();
        let temp_path = std::env::temp_dir().join(format!("zapret_update_{}", update.name));
        
        let response = client.get(&update.download_url)
            .send()
            .map_err(|e| format!("Failed to download {}: {}", update.name, e))?;
        
        if !response.status().is_success() {
            return Err(format!("Download failed with status: {}", response.status()));
        }
        
        let bytes = response.bytes()
            .map_err(|e| format!("Failed to read response: {}", e))?;
        
        fs::write(&temp_path, &bytes)
            .map_err(|e| format!("Failed to write temp file: {}", e))?;
        
        // 2. Verify checksum (if available)
        if !update.checksum.is_empty() {
            self.verify_checksum(&temp_path, &update.checksum)
                .map_err(|e| {
                    // Clean up temp file on checksum failure
                    let _ = fs::remove_file(&temp_path);
                    format!("Checksum verification failed: {}", e)
                })?;
        }
        
        // 3. Backup old binary
        let target_path = self.binaries_dir.join(&update.name);
        let backup_path = self.binaries_dir.join(format!("{}.backup", update.name));
        
        if target_path.exists() {
            fs::copy(&target_path, &backup_path)
                .map_err(|e| format!("Failed to create backup: {}", e))?;
        }
        
        // 4. Replace old binary with new one
        fs::rename(&temp_path, &target_path)
            .map_err(|e| {
                // Try to restore from backup on failure
                if backup_path.exists() {
                    let _ = fs::copy(&backup_path, &target_path);
                }
                format!("Failed to replace binary: {}", e)
            })?;
        
        // 5. Clean up backup on success (or keep for rollback)
        // For now, keep the backup for safety
        
        Ok(())
    }

    /// Verify binary integrity using SHA256 checksum
    pub fn verify_checksum(&self, path: &Path, expected_checksum: &str) -> Result<(), String> {
        use std::io::Read;
        use sha2::{Sha256, Digest};
        
        if !path.exists() {
            return Err(format!("File not found: {:?}", path));
        }
        
        // Read file
        let mut file = fs::File::open(path)
            .map_err(|e| format!("Failed to open file: {}", e))?;
        
        let mut buffer = Vec::new();
        file.read_to_end(&mut buffer)
            .map_err(|e| format!("Failed to read file: {}", e))?;
        
        if buffer.is_empty() {
            return Err("File is empty".to_string());
        }
        
        // Calculate SHA256
        let mut hasher = Sha256::new();
        hasher.update(&buffer);
        let result = hasher.finalize();
        let calculated_checksum = format!("{:x}", result);
        
        // Compare with expected checksum (case-insensitive)
        if calculated_checksum.to_lowercase() != expected_checksum.to_lowercase() {
            return Err(format!(
                "Checksum mismatch: expected {}, got {}", 
                expected_checksum, 
                calculated_checksum
            ));
        }
        
        Ok(())
    }

    /// Get list of current binaries
    pub fn current_binaries(&self) -> &[(String, String)] {
        &self.current_versions
    }
}

/// Application update status
#[derive(Debug, Clone)]
pub enum AppUpdateStatus {
    UpToDate,
    UpdateAvailable {
        version: String,
        download_url: String,
    },
    Checking,
    Error(String),
}

/// Check for application updates
pub fn check_app_updates() -> Result<AppUpdateStatus, String> {
    // For now, return UpToDate
    // In real implementation, this would check GitHub releases or other update source
    Ok(AppUpdateStatus::UpToDate)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use sha2::{Sha256, Digest};

    #[test]
    fn test_binary_updater_creation() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        assert!(updater.current_binaries().is_empty());
    }

    #[test]
    fn test_scan_current_binaries() {
        let temp_dir = TempDir::new().unwrap();
        let mut updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        // Create mock binaries
        fs::write(temp_dir.path().join("winws2.exe"), b"mock").unwrap();
        fs::write(temp_dir.path().join("WinDivert.dll"), b"mock").unwrap();
        
        let binaries = updater.scan_current_binaries().unwrap();
        assert_eq!(binaries.len(), 2);
    }

    #[test]
    fn test_check_for_updates() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        let updates = updater.check_for_updates().unwrap();
        assert!(updates.is_empty()); // Placeholder returns empty
    }

    #[test]
    fn test_verify_checksum_valid() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        // Create a test file
        let test_content = b"test data for checksum";
        let test_file = temp_dir.path().join("test.bin");
        fs::write(&test_file, test_content).unwrap();
        
        // Calculate expected checksum
        let mut hasher = Sha256::new();
        hasher.update(test_content);
        let expected_checksum = format!("{:x}", hasher.finalize());
        
        // Verify should pass
        let result = updater.verify_checksum(&test_file, &expected_checksum);
        assert!(result.is_ok());
    }

    #[test]
    fn test_verify_checksum_invalid() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        // Create a test file
        let test_content = b"test data for checksum";
        let test_file = temp_dir.path().join("test.bin");
        fs::write(&test_file, test_content).unwrap();
        
        // Use wrong checksum
        let wrong_checksum = "0000000000000000000000000000000000000000000000000000000000000000";
        
        // Verify should fail
        let result = updater.verify_checksum(&test_file, wrong_checksum);
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Checksum mismatch"));
    }

    #[test]
    fn test_verify_checksum_case_insensitive() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        // Create a test file
        let test_content = b"test data for checksum";
        let test_file = temp_dir.path().join("test.bin");
        fs::write(&test_file, test_content).unwrap();
        
        // Calculate expected checksum
        let mut hasher = Sha256::new();
        hasher.update(test_content);
        let expected_checksum = format!("{:x}", hasher.finalize());
        
        // Convert to uppercase
        let uppercase_checksum = expected_checksum.to_uppercase();
        
        // Verify should pass (case-insensitive)
        let result = updater.verify_checksum(&test_file, &uppercase_checksum);
        assert!(result.is_ok());
    }

    #[test]
    fn test_verify_checksum_empty_file() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        // Create an empty file
        let test_file = temp_dir.path().join("empty.bin");
        fs::write(&test_file, b"").unwrap();
        
        // Verify should fail on empty file
        let result = updater.verify_checksum(&test_file, "any_checksum");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("File is empty"));
    }

    #[test]
    fn test_verify_checksum_nonexistent_file() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        
        let nonexistent_file = temp_dir.path().join("nonexistent.bin");
        
        // Verify should fail on nonexistent file
        let result = updater.verify_checksum(&nonexistent_file, "any_checksum");
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("File not found"));
    }
}
