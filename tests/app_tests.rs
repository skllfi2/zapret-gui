#[cfg(test)]
mod tests {
    use zapret_gui::app::AppState;
    use zapret_gui::zapret::{GameFilterMode, YoutubeWsMode};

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
        let _ = state.write_current_strategy();
        // Result depends on whether a strategy was read from registry
        // Just ensure it doesn't panic
    }

    #[test]
    fn test_app_state_filter_mode_and_toggle_with_restart() {
        let mut state = AppState::new();

        // These methods should not panic even if service is not installed. The
        // game filter is mode-based (the original's menu: Disable/TCP/UDP/All);
        // pick a mode guaranteed to differ from the loaded one so the log lands.
        let initial = state.game_filter.mode;
        let target = if initial == GameFilterMode::Tcp {
            GameFilterMode::Udp
        } else {
            GameFilterMode::Tcp
        };
        state.set_game_filter_mode_with_restart(target);
        state.toggle_ipset_filter_with_restart();

        assert_eq!(state.game_filter.mode, target);
        assert!(state.logs.iter().any(|log| log.contains("Game filter")));
        assert!(state.logs.iter().any(|log| log.contains("IPSet filter")));

        // Restore the loaded mode so the test doesn't pollute the app's settings
        state.set_game_filter_mode(initial);
    }

    #[test]
    fn test_app_state_youtube_ws_mode_set() {
        let mut state = AppState::new();

        let initial = state.youtube_ws;
        let target = if initial == YoutubeWsMode::WsFake {
            YoutubeWsMode::WsDisorder
        } else {
            YoutubeWsMode::WsFake
        };
        state.set_youtube_ws_mode(target);

        assert_eq!(state.youtube_ws, target);
        assert!(state.logs.iter().any(|log| log.contains("YouTube WS mode")));

        // Restore the loaded mode so the test doesn't pollute the app's settings
        state.set_youtube_ws_mode(initial);
    }

    #[test]
    fn test_app_state_strategies_selection_bookkeeping() {
        let mut state = AppState::new();

        // The picker lists the *.bat files build.rs copied next to the exe; a
        // selection that no longer exists is cleared on reload.
        state.selected_strategy = Some("no-such-strategy".to_string());
        state.reload_strategies();
        assert!(state.selected_strategy.is_none());
    }

    #[test]
    fn test_relaunch_as_admin_guard() {
        let mut state = AppState::new();

        // Already elevated → Err, and crucially the process must NOT exit.
        state.is_admin = true;
        assert!(state.relaunch_as_admin().is_err());
    }

    #[test]
    fn test_classify_program_release() {
        use zapret_gui::updater::{
            classify_program_release, ProgramUpdateStatus, PROGRAM_RELEASES_LATEST,
        };

        // The repo is wired (no longer the empty "NotConfigured" placeholder).
        assert!(!PROGRAM_RELEASES_LATEST.is_empty());
        assert!(PROGRAM_RELEASES_LATEST.contains("skllfi2/zapret-gui"));

        // 404 → NoReleases (the repo exists but has no releases published yet).
        let not_found = serde_json::json!({"message": "Not Found"});
        assert!(matches!(
            classify_program_release(404, &not_found, "0.1.0"),
            Ok(ProgramUpdateStatus::NoReleases)
        ));

        // Same tag as the running version → UpToDate.
        let same = serde_json::json!({"tag_name": "0.1.0", "assets": []});
        assert!(matches!(
            classify_program_release(200, &same, "0.1.0"),
            Ok(ProgramUpdateStatus::UpToDate)
        ));

        // The `v`-prefixed form of the *same* version is still UpToDate (the tag
        // prefix is normalized away, so `v0.1.0` == `0.1.0`).
        let same_v = serde_json::json!({"tag_name": "v0.1.0", "assets": []});
        assert!(matches!(
            classify_program_release(200, &same_v, "0.1.0"),
            Ok(ProgramUpdateStatus::UpToDate)
        ));

        // An *older* tag is not an update (no accidental downgrade) → UpToDate,
        // even though the strings differ.
        let older = serde_json::json!({"tag_name": "v0.0.9", "assets": [{"name": "zapret-gui.exe"}]});
        assert!(matches!(
            classify_program_release(200, &older, "0.1.0"),
            Ok(ProgramUpdateStatus::UpToDate)
        ));

        // Numeric segment ordering: 0.1.10 is newer than 0.1.2 (not lexicographic).
        let ten = serde_json::json!({"tag_name": "v0.1.10", "assets": [{"name": "zapret-gui.exe", "browser_download_url": "https://example/e", "digest": "sha256:x", "size": 1}]});
        match classify_program_release(200, &ten, "0.1.2") {
            Ok(ProgramUpdateStatus::Available(info)) => {
                assert_eq!(info.version, "0.1.10"); // normalized, no `v`
            }
            other => panic!("expected Available for 0.1.10 > 0.1.2, got {:?}", other),
        }

        // Newer tag with BOTH assets → Available, each extracted (digests
        // stripped of `sha256:`); the setup asset matches by "*setup*.exe".
        let both = serde_json::json!({
            "tag_name": "0.2.0",
            "assets": [
                {"name": "zapret-gui.exe", "browser_download_url": "https://example/exe",
                 "digest": "sha256:abc123", "size": 12345},
                {"name": "zapret-gui-windows-x86_64-setup.exe", "browser_download_url": "https://example/setup",
                 "digest": "sha256:def456", "size": 999}
            ]
        });
        match classify_program_release(200, &both, "0.1.0") {
            Ok(ProgramUpdateStatus::Available(info)) => {
                assert_eq!(info.version, "0.2.0");
                assert_eq!(info.current_version, "0.1.0");
                assert_eq!(info.exe_url.as_deref(), Some("https://example/exe"));
                assert_eq!(info.exe_checksum.as_deref(), Some("abc123"));
                assert_eq!(info.exe_size, 12345);
                assert_eq!(info.setup_url.as_deref(), Some("https://example/setup"));
                assert_eq!(info.setup_checksum.as_deref(), Some("def456"));
                assert_eq!(info.setup_size, 999);
            }
            other => panic!("expected Available, got {:?}", other),
        }

        // Setup-only release → Available for the owned-install path (exe None).
        let setup_only = serde_json::json!({
            "tag_name": "0.2.0",
            "assets": [{"name": "zapret-gui-windows-x86_64-setup.exe",
                        "browser_download_url": "https://example/setup", "digest": "sha256:s1", "size": 5}]
        });
        match classify_program_release(200, &setup_only, "0.1.0") {
            Ok(ProgramUpdateStatus::Available(info)) => {
                assert!(info.exe_url.is_none());
                assert!(info.setup_url.is_some());
            }
            other => panic!("expected Available (setup-only), got {:?}", other),
        }

        // A release with neither asset → Err (nothing to self-update from).
        let no_asset = serde_json::json!({"tag_name": "0.2.0", "assets": [{"name": "readme.txt"}]});
        assert!(classify_program_release(200, &no_asset, "0.1.0").is_err());

        // A non-2xx, non-404 status → Err.
        assert!(classify_program_release(500, &serde_json::json!({}), "0.1.0").is_err());
    }

    #[test]
    fn test_has_install_receipt() {
        use zapret_gui::updater::has_install_receipt;

        let dir = tempfile::tempdir().unwrap();
        // No receipt → a build-tree copy (rename-swap path).
        assert!(!has_install_receipt(dir.path()));
        // The rune-update receipt beside the exe → an owned install.
        std::fs::write(dir.path().join("install.json"), "{}").unwrap();
        assert!(has_install_receipt(dir.path()));
    }

    #[test]
    fn test_applicable_update_size() {
        use zapret_gui::updater::{
            applicable_update_size, classify_program_release, ProgramUpdateStatus,
        };
        let available = |json: serde_json::Value| match classify_program_release(200, &json, "0.1.0") {
            Ok(ProgramUpdateStatus::Available(info)) => info,
            other => panic!("expected Available, got {:?}", other),
        };

        // Both assets: an owned copy downloads the setup, a build-tree copy the exe.
        let both = available(serde_json::json!({
            "tag_name": "0.2.0",
            "assets": [
                {"name": "zapret-gui.exe", "browser_download_url": "https://example/exe", "size": 12345},
                {"name": "zapret-gui-windows-x86_64-setup.exe", "browser_download_url": "https://example/setup", "size": 999}
            ]
        }));
        assert_eq!(applicable_update_size(&both, true), 999);
        assert_eq!(applicable_update_size(&both, false), 12345);

        // Setup-only: even a dev copy falls back to the setup (the only asset).
        let setup_only = available(serde_json::json!({
            "tag_name": "0.2.0",
            "assets": [{"name": "zapret-gui-windows-x86_64-setup.exe", "browser_download_url": "https://example/setup", "size": 777}]
        }));
        assert_eq!(applicable_update_size(&setup_only, false), 777);
        assert_eq!(applicable_update_size(&setup_only, true), 777);

        // Exe-only: an owned copy falls back to the exe.
        let exe_only = available(serde_json::json!({
            "tag_name": "0.2.0",
            "assets": [{"name": "zapret-gui.exe", "browser_download_url": "https://example/exe", "size": 555}]
        }));
        assert_eq!(applicable_update_size(&exe_only, true), 555);
        assert_eq!(applicable_update_size(&exe_only, false), 555);
    }

    #[test]
    fn test_filtered_strategies() {
        use zapret_gui::zapret::Strategy;

        let mut state = AppState::new();
        // The test binary runs from target/debug/deps — the strategy *.bat files
        // sit next to zapret-gui.exe, not there — so the list is injected.
        state.strategies = vec![
            Strategy { name: "general".into(), file_name: "general.bat".into(), args: vec!["--x".into()] },
            Strategy { name: "general (ALT)".into(), file_name: "general (ALT).bat".into(), args: vec![] },
            Strategy { name: "general (SIMPLE FAKE)".into(), file_name: "general (SIMPLE FAKE).bat".into(), args: vec![] },
        ];

        // An empty filter matches everything…
        assert_eq!(state.filtered_strategies().len(), 3);
        // …a case-insensitive substring narrows it…
        state.strategy_filter.text = "alt".to_string();
        let hits = state.filtered_strategies();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "general (ALT)");
        // …a query without matches empties the list…
        state.strategy_filter.text = "no-such-xyz".to_string();
        assert!(state.filtered_strategies().is_empty());
        // …and whitespace is not a query.
        state.strategy_filter.text = "   ".to_string();
        assert_eq!(state.filtered_strategies().len(), 3);
    }

    #[test]
    fn test_parse_os_info() {
        use zapret_gui::app::parse_os_info;

        // The build number decides Win10 vs Win11 (22000+ = 11) even when
        // ProductName is stale — OEM/upgrade images keep "Windows 10 Pro" on
        // a 26xxx build (the real-world case this parser exists for); the
        // DisplayVersion joins when the dump carries one.
        let dump = "
HKEY_LOCAL_MACHINE\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion
    ProductName    REG_SZ    Windows 10 Pro
    CurrentBuild    REG_SZ    26300
    CurrentBuildNumber    REG_SZ    26300
    DisplayVersion    REG_SZ    25H2
";
        assert_eq!(parse_os_info(dump), "Windows 11 Pro · 25H2 · сборка 26300");
        // A genuine Win10 dump (build < 22000) stays Win10.
        let win10 = "
    ProductName    REG_SZ    Windows 10 Pro
    CurrentBuildNumber    REG_SZ    19045
";
        assert_eq!(parse_os_info(win10), "Windows 10 Pro · сборка 19045");
        // An empty dump falls back…
        assert_eq!(parse_os_info(""), "Windows");
        // …and a product-only dump drops the missing parts.
        assert_eq!(
            parse_os_info("    ProductName    REG_SZ    Windows 11 Home"),
            "Windows 11 Home"
        );
    }

    #[test]
    fn test_zapret_binary_version_from() {
        use zapret_gui::app::zapret_binary_version_from;

        let dir = tempfile::tempdir().unwrap();
        // Missing version.txt → None (manually placed binaries carry no
        // version; the About page says so instead of inventing one)…
        assert_eq!(zapret_binary_version_from(dir.path()), None);
        // …the written version trims to the bare string…
        std::fs::write(dir.path().join("version.txt"), "2.1.0\n").unwrap();
        assert_eq!(
            zapret_binary_version_from(dir.path()),
            Some("2.1.0".to_string())
        );
        // …and an empty one is None again.
        std::fs::write(dir.path().join("version.txt"), "  \n").unwrap();
        assert_eq!(zapret_binary_version_from(dir.path()), None);
    }

    #[test]
    fn test_match_active_fakes() {
        use zapret_gui::app::match_active_fakes;

        let candidates = vec![
            ("a.bin".to_string(), b"alpha".to_vec()),
            ("b.bin".to_string(), b"beta".to_vec()),
            ("c.bin".to_string(), b"gamma".to_vec()),
        ];
        // Discord active matches b.bin; game active matches no candidate.
        let (d, g) = match_active_fakes(&candidates, Some(b"beta"), Some(b"unknown"));
        assert_eq!(d, Some("b.bin".to_string()));
        assert_eq!(g, None);
        // Both active files missing → (None, None).
        let (d, g) = match_active_fakes(&candidates, None, None);
        assert_eq!(d, None);
        assert_eq!(g, None);
        // Each active file matches its own candidate.
        let (d, g) = match_active_fakes(&candidates, Some(b"alpha"), Some(b"gamma"));
        assert_eq!(d, Some("a.bin".to_string()));
        assert_eq!(g, Some("c.bin".to_string()));
        // No candidates → no matches even with active content present.
        let (d, g) = match_active_fakes(&[], Some(b"alpha"), Some(b"beta"));
        assert_eq!(d, None);
        assert_eq!(g, None);
    }

    #[test]
    fn test_merge_managed_block() {
        use zapret_gui::app::{merge_managed_block, HOSTS_BEGIN, HOSTS_END};

        let managed = format!("{HOSTS_BEGIN}\nentry-one\nentry-two\n{HOSTS_END}");

        // No markers yet → the block is appended, existing lines preserved.
        let out = merge_managed_block("my-line\nother\n", &managed);
        assert!(out.starts_with("my-line\nother\n"));
        assert!(out.ends_with(&format!("{}\n", managed)));
        assert!(out.contains("my-line"));

        // An existing managed block is replaced in place; neighbours survive.
        let existing = format!("head\n{HOSTS_BEGIN}\nstale-1\nstale-2\n{HOSTS_END}\ntail\n");
        let out = merge_managed_block(&existing, &managed);
        assert_eq!(out, format!("head\n{HOSTS_BEGIN}\nentry-one\nentry-two\n{HOSTS_END}\ntail\n"));

        // Re-merging the same block is idempotent (no duplication).
        let once = merge_managed_block(&existing, &managed);
        let twice = merge_managed_block(&once, &managed);
        assert_eq!(once, twice);

        // Empty existing → just the block (plus its trailing newline).
        assert_eq!(merge_managed_block("", &managed), format!("{}\n", managed));

        // Existing content without a trailing newline still merges cleanly.
        let out = merge_managed_block("no-newline", &managed);
        assert!(out.starts_with("no-newline\n"));
        assert!(out.ends_with(&format!("{}\n", managed)));
    }
}
