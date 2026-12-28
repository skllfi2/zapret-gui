#[cfg(test)]
mod tests {
    use std::fs;

    use tempfile::TempDir;
    use zapret_gui::zapret::settings::{GameFilterMode, GameFilterSettings, YoutubeWsMode};
    use zapret_gui::zapret::strategy::{list_strategies, parse_winws2_args, Substitutions};

    /// A strategy file shaped like the real general.bat: a `start` line carrying the
    /// first argument chunk, `^` continuations, blank lines between groups, and every
    /// placeholder family the original substitutes.
    const BAT: &str = "@echo off\r\n\
chcp 65001 > nul\r\n\
\r\n\
cd /d \"%~dp0\"\r\n\
set \"BIN=%~dp0bin\\\"\r\n\
\r\n\
start \"zapret: test\" /min \"%BIN%winws2.exe\" --wf-tcp-out=443,%GameFilterTCP% %YoutubeWSOptions% ^\r\n\
\r\n\
--lua-init=@\"%LUA%blobs.lua\" ^\r\n\
--ipset-exclude=\"%LISTS%ipset-exclude.txt\" ^\r\n\
\r\n\
%YoutubeWSProfile% ^\r\n\
--name=\"Discord Media\" ^\r\n\
--filter-tcp=2053 --hostlist=\"%LISTS%list-general.txt\" --new";

    fn subs() -> Substitutions {
        let game = GameFilterSettings {
            mode: GameFilterMode::Tcp,
            tcp_range: "1024-2000".to_string(),
            udp_range: "3000-4000".to_string(),
        };
        Substitutions::new(&game, YoutubeWsMode::WsDisorder)
    }

    #[test]
    fn test_list_strategies_from_zapret_layout() {
        let dir = TempDir::new().unwrap();
        // Mimic a runtime directory: strategy bats + the service menu + non-bat noise.
        fs::write(dir.path().join("general.bat"), BAT).unwrap();
        fs::write(dir.path().join("general (ALT).bat"), BAT).unwrap();
        fs::write(dir.path().join("general (FAKE TLS AUTO).bat"), BAT).unwrap();
        fs::write(dir.path().join("service.bat"), "@echo off\nrem menu\n").unwrap();

        let list = list_strategies(dir.path(), &subs());
        let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
        // service.bat excluded; the original's padded order puts parenthesized names
        // before plain `general.bat` ('(' < '.'), ALT before FAKE.
        assert_eq!(names, vec!["general (ALT)", "general (FAKE TLS AUTO)", "general"]);
        for s in &list {
            assert!(!s.args.is_empty(), "{} should parse", s.name);
            assert_eq!(s.args[0], "--chdir");
            assert!(s.args.iter().any(|a| a == "--wf-tcp-out=443,1024-2000"));
            assert!(s.args.iter().any(|a| a == "--lua-init=@\"..\\lua\\blobs.lua\""));
        }
    }

    #[test]
    fn test_registry_name_is_file_stem() {
        // The original writes %%~nF (stem without extension) into
        // HKLM\System\CurrentControlSet\Services\zapret — match that exactly.
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("general (SIMPLE FAKE ALT2).bat"), BAT).unwrap();
        let list = list_strategies(dir.path(), &subs());
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "general (SIMPLE FAKE ALT2)");
        assert_eq!(list[0].file_name, "general (SIMPLE FAKE ALT2).bat");
    }

    #[test]
    fn test_substitutions_change_parsed_args() {
        // The same file with different settings yields different command lines —
        // this is what the original does when applying a strategy.
        let args_off = parse_winws2_args(
            BAT,
            &Substitutions::new(&GameFilterSettings::default(), YoutubeWsMode::Disabled),
        )
        .unwrap();
        let game_all = GameFilterSettings {
            mode: GameFilterMode::All,
            tcp_range: "80,443".to_string(),
            udp_range: "500".to_string(),
        };
        let args_on =
            parse_winws2_args(BAT, &Substitutions::new(&game_all, YoutubeWsMode::WsFake)).unwrap();

        // Game filter: disabled -> never-matching port 12; all -> the configured ranges.
        assert!(args_off.iter().any(|a| a == "--wf-tcp-out=443,12"));
        assert!(args_on.iter().any(|a| a == "--wf-tcp-out=443,80,443"));
        // YouTube WS: disabled -> no profile/options; ws-fake -> profile + extra blob.
        assert!(!args_off.iter().any(|a| a.starts_with("--name=GooglevideoWS")));
        assert!(!args_off.iter().any(|a| a == "--wf-tcp-empty=1"));
        assert!(args_on.iter().any(|a| a.starts_with("--name=GooglevideoWS")));
        assert!(args_on.iter().any(|a| a == "--wf-tcp-empty=1"));
        assert!(args_on.iter().any(|a| a == "--blob=gz:0x00000000"));
    }
}