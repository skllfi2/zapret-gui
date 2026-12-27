use std::fs;
use std::io::Write;
use std::path::PathBuf;

/// Adapter for reading/writing zapret config lists
#[derive(Debug)]
pub struct UserLists {
    base_path: PathBuf,
}

impl UserLists {
    pub fn new(base_path: PathBuf) -> Self {
        Self { base_path }
    }

    /// Read a list file (e.g., list-general-user.txt)
    pub fn read_list(&self, name: &str) -> Result<String, ConfigError> {
        let path = self.base_path.join(format!("{}.txt", name));
        fs::read_to_string(&path).map_err(|e| ConfigError::Read(path, e))
    }

    /// Write a list file
    pub fn write_list(&self, name: &str, content: &str) -> Result<(), ConfigError> {
        let path = self.base_path.join(format!("{}.txt", name));
        fs::write(&path, content).map_err(|e| ConfigError::Write(path, e))
    }

    /// Append to a list file
    pub fn append_to_list(&self, name: &str, line: &str) -> Result<(), ConfigError> {
        let path = self.base_path.join(format!("{}.txt", name));
        
        // Create file if it doesn't exist
        if !path.exists() {
            fs::write(&path, "")?;
        }

        // Append line
        let mut file = fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .map_err(|e| ConfigError::Write(path.clone(), e))?;
        
        writeln!(file, "{}", line)
            .map_err(|e| ConfigError::Write(path, e))?;

        Ok(())
    }

    /// Get list of all list files
    pub fn list_files(&self) -> Result<Vec<String>, ConfigError> {
        let mut files = Vec::new();
        
        if let Ok(entries) = fs::read_dir(&self.base_path) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    if name.ends_with(".txt") {
                        files.push(name.to_string());
                    }
                }
            }
        }

        Ok(files)
    }
}

/// Config file errors
#[derive(Debug)]
pub enum ConfigError {
    Read(PathBuf, std::io::Error),
    Write(PathBuf, std::io::Error),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Read(path, e) => write!(f, "Failed to read {:?}: {}", path, e),
            ConfigError::Write(path, e) => write!(f, "Failed to write {:?}: {}", path, e),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<std::io::Error> for ConfigError {
    fn from(e: std::io::Error) -> Self {
        ConfigError::Write(PathBuf::new(), e)
    }
}
