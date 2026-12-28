#[cfg(test)]
mod tests {
    use zapret_gui::diagnostics::{
        Diagnostics, has_doh_enabled, hosts_has_youtube_entries, path_has_cyrillic,
        process_running,
    };

    #[test]
    fn test_path_has_cyrillic() {
        assert!(path_has_cyrillic("C:\\Привет\\zapret"));
        assert!(!path_has_cyrillic("C:\\zapret\\bin"));
    }

    #[test]
    fn test_hosts_parse() {
        assert!(hosts_has_youtube_entries("0.0.0.0 youtube.com\n"));
        assert!(!hosts_has_youtube_entries("# youtube.com is blocked\n1.1.1.1 example.com\n"));
    }

    #[test]
    fn test_doh_parse() {
        assert!(has_doh_enabled("    DohFlags    REG_DWORD    0x1\n"));
        assert!(!has_doh_enabled("    DohFlags    REG_DWORD    0x0\n"));
    }

    #[test]
    fn test_tasklist_parse() {
        assert!(process_running("AdguardSvc.exe 1234 Console", "AdguardSvc.exe"));
        assert!(!process_running("INFO: No tasks are running", "AdguardSvc.exe"));
    }

    #[test]
    fn test_run_full_diagnostics() {
        // The real 18-check run: read-only system commands only; it must never
        // panic and must produce a full report (checks may fail on this machine —
        // that is data, not an error). The old suite ran `netsh winsock reset`
        // and `netsh int ip reset` from cargo test — destructive repair commands
        // that no longer exist in the diagnostics module.
        let report = Diagnostics::run_full_diagnostics();
        assert_eq!(report.total_checks, 18);
        assert_eq!(report.checks.len(), 18);
        assert!(!report.detailed_report().is_empty());
        assert!(report.summary().contains("checks passed"));
    }
}