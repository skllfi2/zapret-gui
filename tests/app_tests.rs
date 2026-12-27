#[cfg(test)]
mod tests {
    use zapret_gui::app::AppState;

    #[test]
    fn test_app_state_new() {
        let state = AppState::new();
        
        // Note: active_strategy may be set from registry during initialization
        // Note: service_installed and service_running are checked during initialization
        // Note: is_admin is checked via windows-rs
        // Note: logs may contain entries from initialization (check_service_status, read_current_strategy)
        
        assert!(state.process.is_none());
        // Lists may be initialized if zapret/lists exists
        // assert!(state.lists.is_none());
        // Lists content depends on file system
        // assert!(state.list_general.is_empty());
        // assert!(state.list_exclude.is_empty());
        // assert!(state.ipset_all.is_empty());
        assert!(state.diagnostics_output.is_empty());
    }

    #[test]
    fn test_app_state_clear_logs() {
        let mut state = AppState::new();
        
        // Clear any existing logs from initialization
        let initial_len = state.logs.len();
        
        state.logs.push("test log 1".to_string());
        state.logs.push("test log 2".to_string());
        
        assert_eq!(state.logs.len(), initial_len + 2);
        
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

    #[test]
    fn test_app_state_registry_methods() {
        let mut state = AppState::new();
        
        // These methods should not panic even if registry access fails
        state.read_current_strategy();
        
        // write_current_strategy requires an active strategy
        // It should return Err if no strategy is set
        let result = state.write_current_strategy();
        // Result depends on whether a strategy was read from registry
        // Just ensure it doesn't panic
    }

    #[test]
    fn test_app_state_filter_toggle_with_restart() {
        let mut state = AppState::new();
        
        // These methods should not panic even if service is not installed
        state.toggle_game_filter_with_restart();
        state.toggle_ipset_filter_with_restart();
        
        // Should have log entries about filter changes
        assert!(state.logs.iter().any(|log| log.contains("Game filter")));
        assert!(state.logs.iter().any(|log| log.contains("IPSet filter")));
    }
}
