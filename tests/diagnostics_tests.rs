#[cfg(test)]
mod tests {
    use zapret_gui::diagnostics::Diagnostics;

    #[test]
    fn test_diagnostics_flush_dns() {
        // This should work without admin privileges
        let result = Diagnostics::flush_dns();
        assert!(result.is_ok());
        
        let output = result.unwrap();
        // Should contain some output (success or error message)
        assert!(!output.is_empty());
    }

    #[test]
    fn test_diagnostics_reset_winsock() {
        // This might require admin privileges, but shouldn't panic
        let result = Diagnostics::reset_winsock();
        
        // Should either succeed or fail gracefully
        match result {
            Ok(output) => {
                assert!(!output.is_empty());
            }
            Err(_) => {
                // Expected without admin privileges
            }
        }
    }

    #[test]
    fn test_diagnostics_reset_ip() {
        // This might require admin privileges, but shouldn't panic
        let result = Diagnostics::reset_ip();
        
        // Should either succeed or fail gracefully
        match result {
            Ok(output) => {
                assert!(!output.is_empty());
            }
            Err(_) => {
                // Expected without admin privileges
            }
        }
    }
}
