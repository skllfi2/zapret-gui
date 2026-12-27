use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

/// Validation result for a list entry
#[derive(Debug, Clone, PartialEq)]
pub enum ValidationResult {
    Valid,
    InvalidDomain(String),
    InvalidIp(String),
    Empty,
    Comment,
}

/// Adapter for reading/writing zapret config lists with validation and caching
#[derive(Debug)]
pub struct UserLists {
    base_path: PathBuf,
    /// Cache of list contents: name -> (content, timestamp)
    cache: HashMap<String, (String, u64)>,
    /// Cache TTL in seconds
    cache_ttl: u64,
}

impl UserLists {
    pub fn new(base_path: PathBuf) -> Self {
        Self {
            base_path,
            cache: HashMap::new(),
            cache_ttl: 5, // 5 seconds TTL
        }
    }

    /// Create with custom cache TTL
    pub fn with_cache_ttl(base_path: PathBuf, ttl_seconds: u64) -> Self {
        Self {
            base_path,
            cache: HashMap::new(),
            cache_ttl: ttl_seconds,
        }
    }

    /// Get current timestamp
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Read a list file with caching
    pub fn read_list(&mut self, name: &str) -> Result<String, ConfigError> {
        let now = self.now();

        // Check cache
        if let Some((content, timestamp)) = self.cache.get(name) {
            if now.saturating_sub(*timestamp) < self.cache_ttl {
                return Ok(content.clone());
            }
        }

        // Read from disk
        let path = self.base_path.join(format!("{}.txt", name));
        let content = fs::read_to_string(&path).map_err(|e| ConfigError::Read(path, e))?;

        // Update cache
        self.cache.insert(name.to_string(), (content.clone(), now));

        Ok(content)
    }

    /// Read a list file without cache (force refresh)
    pub fn read_list_fresh(&mut self, name: &str) -> Result<String, ConfigError> {
        // Invalidate cache entry
        self.cache.remove(name);
        self.read_list(name)
    }

    /// Write a list file and invalidate cache
    pub fn write_list(&mut self, name: &str, content: &str) -> Result<(), ConfigError> {
        // Validate content before writing
        let validation = self.validate_list(content);
        if let Some(errors) = validation.as_ref() {
            if !errors.is_empty() {
                return Err(ConfigError::Validation(name.to_string(), errors.clone()));
            }
        }

        let path = self.base_path.join(format!("{}.txt", name));
        fs::write(&path, content).map_err(|e| ConfigError::Write(path, e))?;

        // Invalidate cache
        self.cache.remove(name);

        Ok(())
    }

    /// Append to a list file
    pub fn append_to_list(&mut self, name: &str, line: &str) -> Result<(), ConfigError> {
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

        // Invalidate cache
        self.cache.remove(name);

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

    /// Validate a list content, returns errors if any
    pub fn validate_list(&self, content: &str) -> Option<Vec<ValidationResult>> {
        let mut errors = Vec::new();

        for line in content.lines() {
            let result = self.validate_entry(line);
            if !matches!(result, ValidationResult::Valid | ValidationResult::Empty | ValidationResult::Comment) {
                errors.push(result);
            }
        }

        if errors.is_empty() {
            None
        } else {
            Some(errors)
        }
    }

    /// Validate a single list entry
    fn validate_entry(&self, line: &str) -> ValidationResult {
        let trimmed = line.trim();

        if trimmed.is_empty() {
            return ValidationResult::Empty;
        }

        if trimmed.starts_with('#') || trimmed.starts_with("//") {
            return ValidationResult::Comment;
        }

        // Check if it's an IP address or CIDR
        if trimmed.contains('/') || trimmed.chars().next().map_or(false, |c| c.is_ascii_digit()) {
            if self.is_valid_ip_or_cidr(trimmed) {
                return ValidationResult::Valid;
            } else {
                return ValidationResult::InvalidIp(trimmed.to_string());
            }
        }

        // Check if it's a domain
        if self.is_valid_domain(trimmed) {
            ValidationResult::Valid
        } else {
            ValidationResult::InvalidDomain(trimmed.to_string())
        }
    }

    /// Check if string is a valid IP or CIDR
    fn is_valid_ip_or_cidr(&self, s: &str) -> bool {
        let ip_part = s.split('/').next().unwrap_or(s);
        let octets: Vec<&str> = ip_part.split('.').collect();

        if octets.len() != 4 {
            return false;
        }

        for octet in octets {
            match octet.parse::<u8>() {
                Ok(_) => {}
                Err(_) => return false,
            }
        }

        // Check CIDR notation if present
        if let Some(cidr) = s.split('/').nth(1) {
            match cidr.parse::<u8>() {
                Ok(n) if n <= 32 => {}
                _ => return false,
            }
        }

        true
    }

    /// Check if string is a valid domain
    fn is_valid_domain(&self, s: &str) -> bool {
        // Basic domain validation
        if s.is_empty() || s.len() > 253 {
            return false;
        }

        // Check each label
        for label in s.split('.') {
            if label.is_empty() || label.len() > 63 {
                return false;
            }

            // Labels must start and end with alphanumeric
            if !label.chars().next().map_or(false, |c| c.is_alphanumeric())
                || !label.chars().last().map_or(false, |c| c.is_alphanumeric())
            {
                return false;
            }

            // Labels can only contain alphanumeric characters and hyphens
            if !label.chars().all(|c| c.is_alphanumeric() || c == '-') {
                return false;
            }

            // Labels can contain hyphens but not at start/end (already checked above)
            // but also not consecutive
            if label.contains("--") {
                return false;
            }
        }

        true
    }

    /// Clear the cache
    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    /// Get cache statistics
    pub fn cache_stats(&self) -> (usize, u64) {
        (self.cache.len(), self.cache_ttl)
    }
}

/// Config file errors
#[derive(Debug)]
pub enum ConfigError {
    Read(PathBuf, std::io::Error),
    Write(PathBuf, std::io::Error),
    Validation(String, Vec<ValidationResult>),
}

impl std::fmt::Display for ConfigError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ConfigError::Read(path, e) => write!(f, "Failed to read {:?}: {}", path, e),
            ConfigError::Write(path, e) => write!(f, "Failed to write {:?}: {}", path, e),
            ConfigError::Validation(name, errors) => {
                write!(f, "Validation failed for '{}': {} invalid entries", name, errors.len())
            }
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<std::io::Error> for ConfigError {
    fn from(e: std::io::Error) -> Self {
        ConfigError::Write(PathBuf::new(), e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_validate_domain() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        assert!(lists.is_valid_domain("example.com"));
        assert!(lists.is_valid_domain("sub.example.com"));
        assert!(lists.is_valid_domain("test-site.org"));
        assert!(!lists.is_valid_domain(""));
        assert!(!lists.is_valid_domain("-example.com"));
        assert!(!lists.is_valid_domain("example-.com"));
        assert!(!lists.is_valid_domain("exa--mple.com"));
    }

    #[test]
    fn test_validate_ip() {
        let temp_dir = TempDir::new().unwrap();
        let lists = UserLists::new(temp_dir.path().to_path_buf());

        assert!(lists.is_valid_ip_or_cidr("192.168.1.1"));
        assert!(lists.is_valid_ip_or_cidr("10.0.0.0/8"));
        assert!(lists.is_valid_ip_or_cidr("172.16.0.0/12"));
        assert!(!lists.is_valid_ip_or_cidr("256.1.1.1"));
        assert!(!lists.is_valid_ip_or_cidr("192.168.1"));
        assert!(!lists.is_valid_ip_or_cidr("192.168.1.1/33"));
    }

    #[test]
    fn test_validate_list() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        let valid_content = "example.com\n# comment\n192.168.1.0/24\n";
        assert!(lists.validate_list(valid_content).is_none());

        let invalid_content = "example.com\ninvalid domain here\n192.168.1.0/24\n";
        assert!(lists.validate_list(invalid_content).is_some());
    }

    #[test]
    fn test_cache() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        // Write a list
        lists.write_list("test", "example.com\n").unwrap();

        // Read it (should cache)
        let content1 = lists.read_list("test").unwrap();
        assert_eq!(content1, "example.com\n");

        // Check cache stats
        let (count, ttl) = lists.cache_stats();
        assert_eq!(count, 1);
        assert_eq!(ttl, 5);

        // Clear cache
        lists.clear_cache();
        let (count, _) = lists.cache_stats();
        assert_eq!(count, 0);
    }

    #[test]
    fn test_write_validation() {
        let temp_dir = TempDir::new().unwrap();
        let mut lists = UserLists::new(temp_dir.path().to_path_buf());

        // Valid content should write
        assert!(lists.write_list("valid", "example.com\n").is_ok());

        // Invalid content should fail
        let result = lists.write_list("invalid", "not a valid domain!\n");
        assert!(result.is_err());
    }
}
