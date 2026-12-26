/// Zapret bypass strategy
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Strategy {
    pub name: String,
    pub description: String,
    pub args: Vec<String>,
}

impl Strategy {
    /// Get all available strategies
    pub fn available() -> Vec<Strategy> {
        vec![
            Strategy {
                name: "general".to_string(),
                description: "Базовая стратегия обхода".to_string(),
                args: vec!["--strategy".to_string(), "general".to_string()],
            },
            Strategy {
                name: "ALT".to_string(),
                description: "Альтернативная стратегия".to_string(),
                args: vec!["--strategy".to_string(), "ALT".to_string()],
            },
            Strategy {
                name: "FAKE".to_string(),
                description: "FAKE стратегия для обхода DPI".to_string(),
                args: vec!["--strategy".to_string(), "FAKE".to_string()],
            },
        ]
    }

    /// Get strategy by name
    pub fn by_name(name: &str) -> Option<Strategy> {
        Strategy::available().into_iter().find(|s| s.name == name)
    }
}
