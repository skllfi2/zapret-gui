#[cfg(test)]
mod tests {
    use zapret_gui::zapret::Strategy;

    #[test]
    fn test_strategy_available() {
        let strategies = Strategy::available();
        
        assert!(!strategies.is_empty());
        assert!(strategies.iter().any(|s| s.name == "general"));
        assert!(strategies.iter().any(|s| s.name == "ALT"));
        assert!(strategies.iter().any(|s| s.name == "FAKE"));
    }

    #[test]
    fn test_strategy_by_name() {
        let general = Strategy::by_name("general");
        assert!(general.is_some());
        assert_eq!(general.unwrap().name, "general");

        let alt = Strategy::by_name("ALT");
        assert!(alt.is_some());
        assert_eq!(alt.unwrap().name, "ALT");

        let nonexistent = Strategy::by_name("nonexistent");
        assert!(nonexistent.is_none());
    }

    #[test]
    fn test_strategy_has_args() {
        let general = Strategy::by_name("general").unwrap();
        assert!(!general.args.is_empty());
        assert!(general.args.iter().any(|arg| arg.contains("general")));
    }
}
