#[cfg(test)]
mod tests {
    use zapret_gui::app::AppState;

    #[test]
    fn test_app_state_new() {
        let state = AppState::new();
        assert!(state.active_strategy.is_none());
        // Note: service_installed and service_running are now checked during initialization
        // so they may be true or false depending on system state
        // assert!(!state.service_installed);
        // assert!(!state.service_running);
        // is_admin is now checked via windows-rs, so it may be true or false
        // assert!(!state.is_admin);
        assert!(state.process.is_none());
        assert!(state.logs.is_empty());
        assert!(state.lists.is_none());
        assert!(state.list_general.is_empty());
        assert!(state.list_exclude.is_empty());
        assert!(state.ipset_all.is_empty());
        assert!(state.diagnostics_output.is_empty());
    }

    #[test]
    fn test_app_state_clear_logs() {
        let mut state = AppState::new();
        state.logs.push("test log 1".to_string());
        state.logs.push("test log 2".to_string());
        
        assert_eq!(state.logs.len(), 2);
        
        state.clear_logs();
        assert!(state.logs.is_empty());
    }

    #[test]
    fn test_app_state_stop_strategy_no_process() {
        let mut state = AppState::new();
        
        // Should succeed even without a process
        let result = state.stop_strategy();
        assert!(result.is_ok());
    }

    #[test]
    fn test_app_state_diagnostics_empty_output() {
        let mut state = AppState::new();
        
        // Run diagnostics (will likely fail without admin, but shouldn't panic)
        state.run_diagnostics();
        
        // Should have some output (either results or errors)
        assert!(!state.diagnostics_output.is_empty());
        assert!(state.logs.iter().any(|log| log.contains("Running diagnostics")));
    }
}
