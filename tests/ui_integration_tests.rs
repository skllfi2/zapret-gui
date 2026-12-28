#[cfg(test)]
mod tests {
    use zapret_gui::app::{AppState, Section};
    use std::fs;

    #[test]
    fn test_lists_are_loaded_from_zapret_directory() {
        let state = AppState::new();
        
        // Check if lists were loaded
        // Note: This test will pass if zapret/lists exists, fail if it doesn't
        let exe_path = std::env::current_exe().unwrap();
        let lists_path = exe_path.parent().unwrap().join("lists");
        
        if lists_path.exists() {
            // Lists directory exists, so lists should be loaded
            assert!(state.lists.is_some(), "UserLists should be initialized");
            
            // Check that at least one list has content (if files exist)
            let list_general_path = lists_path.join("list-general.txt");
            if list_general_path.exists() {
                let expected_content = fs::read_to_string(list_general_path).unwrap();
                assert_eq!(state.list_general, expected_content);
            }
        }
    }

    #[test]
    fn test_section_navigation() {
        let mut state = AppState::new();
        
        // Default section should be Service
        assert_eq!(state.active_section, Section::Service);
        
        // Change to Strategies
        state.active_section = Section::Strategies;
        assert_eq!(state.active_section, Section::Strategies);
        
        // Change to Settings
        state.active_section = Section::Settings;
        assert_eq!(state.active_section, Section::Settings);
        
        // Change to Diagnostics
        state.active_section = Section::Diagnostics;
        assert_eq!(state.active_section, Section::Diagnostics);
        
        // The old standalone Logs section is gone — the journal lives inside
        // Settings now, so there is no Section::Logs to navigate to.
    }

    #[test]
    fn test_service_status_methods_exist() {
        let mut state = AppState::new();
        
        // Test that service methods don't panic
        // Note: These will likely fail without admin privileges, but shouldn't crash
        let _ = state.install_service();
        let _ = state.remove_service();
        let _ = state.start_service();
        let _ = state.stop_service();
    }

    #[test]
    fn test_strategy_methods_exist() {
        let mut state = AppState::new();
        
        // Test that strategy methods don't panic. A name that does not exist keeps
        // the test side-effect free — a real start would spawn winws2.exe.
        let _ = state.start_strategy("no-such-strategy");
        let _ = state.stop_strategy();
    }

    #[test]
    fn test_diagnostics_method_exists() {
        let mut state = AppState::new();
        
        // Test that diagnostics method doesn't panic
        state.run_diagnostics();
        
        // Check that output was generated (even if empty)
        assert!(!state.diagnostics_output.is_empty() || state.logs.len() > 0);
    }

    #[test]
    fn test_logs_methods_exist() {
        let mut state = AppState::new();
        
        // Note: initial state may have log entries from initialization
        let initial_len = state.logs.len();
        
        // Add some logs
        state.logs.push("Test log 1".to_string());
        state.logs.push("Test log 2".to_string());
        
        assert_eq!(state.logs.len(), initial_len + 2);
        
        // Clear logs
        state.clear_logs();
        assert_eq!(state.logs.len(), 0);
    }

    #[test]
    fn test_reload_lists_method_exists() {
        let mut state = AppState::new();
        
        // Test that reload_lists doesn't panic
        state.reload_lists();
        
        // Lists should still be in a valid state
        // (content may be empty if files don't exist, but shouldn't panic)
    }
}
