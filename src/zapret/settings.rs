//! Zapret runtime settings persistence — a Rust port of service.bat's
//! `:game_switch_status` and `:youtube_ws_status`: the `utils\game_filter.enabled`
//! and `utils\youtube_ws.enabled` files in the zapret root (the GUI exe directory),
//! plus the winws2 placeholder values derived from them (`%GameFilter%`,
//! `%GameFilterTCP%`, `%GameFilterUDP%`, `%YoutubeWSOptions%`, `%YoutubeWSProfile%`).

use std::fs;
use std::path::{Path, PathBuf};

/// Default port ranges for the game filter (service.bat:717-718).
pub const DEFAULT_GAME_TCP_RANGE: &str = "1024-65535";
pub const DEFAULT_GAME_UDP_RANGE: &str = "1024-65535";

/// A port no real traffic matches — the original's "off" placeholder for the
/// inactive filter side (`set "GameFilter=12"`, service.bat:720-722).
const GF_OFF: &str = "12";

/// The zapret root's `utils\` directory — where the original keeps its two
/// settings files next to `test zapret.ps1`.
pub fn utils_dir(zapret_root: &Path) -> PathBuf {
    zapret_root.join("utils")
}

/// `utils\game_filter.enabled` (service.bat:715).
pub fn game_filter_path(zapret_root: &Path) -> PathBuf {
    utils_dir(zapret_root).join("game_filter.enabled")
}

/// `utils\youtube_ws.enabled` (service.bat:881).
pub fn youtube_ws_path(zapret_root: &Path) -> PathBuf {
    utils_dir(zapret_root).join("youtube_ws.enabled")
}

/// Game filter mode (`mode=` in `utils\game_filter.enabled`): the four options
/// of the original's `:game_switch` menu (service.bat:771-774).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GameFilterMode {
    #[default]
    Disabled,
    Tcp,
    Udp,
    All,
}

impl GameFilterMode {
    /// The mode list for choice controls, in a stable order.
    pub const ALL: [GameFilterMode; 4] = [
        GameFilterMode::Disabled,
        GameFilterMode::Tcp,
        GameFilterMode::Udp,
        GameFilterMode::All,
    ];

    /// Segment labels for choice controls, tied to `ALL`'s order.
    pub const LABELS: [&'static str; 4] = ["Выкл", "TCP", "UDP", "TCP+UDP"];

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "all" => GameFilterMode::All,
            "tcp" => GameFilterMode::Tcp,
            "udp" => GameFilterMode::Udp,
            _ => GameFilterMode::Disabled,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            GameFilterMode::Disabled => "disabled",
            GameFilterMode::Tcp => "tcp",
            GameFilterMode::Udp => "udp",
            GameFilterMode::All => "all",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            GameFilterMode::Disabled => "Выкл",
            GameFilterMode::Tcp => "TCP",
            GameFilterMode::Udp => "UDP",
            GameFilterMode::All => "TCP+UDP",
        }
    }

    pub fn index(self) -> usize {
        GameFilterMode::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        GameFilterMode::ALL.get(i).copied().unwrap_or_default()
    }
}

/// Game filter settings: mode + TCP/UDP port ranges (service.bat:716-762).
#[derive(Debug, Clone)]
pub struct GameFilterSettings {
    pub mode: GameFilterMode,
    pub tcp_range: String,
    pub udp_range: String,
}

impl Default for GameFilterSettings {
    fn default() -> Self {
        Self {
            mode: GameFilterMode::Disabled,
            tcp_range: DEFAULT_GAME_TCP_RANGE.to_string(),
            udp_range: DEFAULT_GAME_UDP_RANGE.to_string(),
        }
    }
}

impl GameFilterSettings {
    /// Load `utils\game_filter.enabled` (service.bat:715-762). A missing or
    /// malformed file yields the defaults: disabled with the standard ranges.
    /// Accepts the current format (`mode=`/`tcp=`/`udp=` lines) and the legacy
    /// bare forms the original's parser tolerates (a lone `all`/`tcp`/`udp` line,
    /// `all=`/`tcp=`/`udp=` keys with or without a range value).
    pub fn load(path: &Path) -> Self {
        let mut s = Self::default();
        let Ok(content) = fs::read_to_string(path) else {
            return s;
        };
        for line in content.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            if lower == "all" || lower == "tcp" || lower == "udp" {
                s.mode = GameFilterMode::parse(&lower);
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            match key.trim().to_ascii_lowercase().as_str() {
                "mode" => s.mode = GameFilterMode::parse(value),
                "all" => s.mode = GameFilterMode::All,
                // service.bat:731-736: `tcp=`/`udp=` WITH a value only set the range
                // candidate; the mode flips only on an empty value (the legacy bare
                // `tcp=`/`udp=` form) — a saved file's range lines never override its
                // `mode=` line.
                "tcp" => {
                    let v = value.trim();
                    if v.is_empty() {
                        s.mode = GameFilterMode::Tcp;
                    } else if let Some(range) = validate_port_range(v) {
                        s.tcp_range = range;
                    }
                }
                "udp" => {
                    let v = value.trim();
                    if v.is_empty() {
                        s.mode = GameFilterMode::Udp;
                    } else if let Some(range) = validate_port_range(v) {
                        s.udp_range = range;
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// Save in the original's format (service.bat:870-876): `mode=`, `tcp=`, `udp=`.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let content = format!(
            "mode={}\ntcp={}\nudp={}\n",
            self.mode.as_str(),
            self.tcp_range,
            self.udp_range
        );
        fs::write(path, content)
    }

    /// The `%GameFilter%`, `%GameFilterTCP%`, `%GameFilterUDP%` values (service.bat:744-761).
    /// A disabled filter substitutes the never-matching port 12 on the inactive side;
    /// mode `tcp`/`udp` keeps 12 on the other side.
    pub fn placeholder_values(&self) -> (String, String, String) {
        match self.mode {
            GameFilterMode::Disabled => (GF_OFF.to_string(), GF_OFF.to_string(), GF_OFF.to_string()),
            GameFilterMode::All => (
                self.tcp_range.clone(),
                self.tcp_range.clone(),
                self.udp_range.clone(),
            ),
            GameFilterMode::Tcp => (self.tcp_range.clone(), self.tcp_range.clone(), GF_OFF.to_string()),
            GameFilterMode::Udp => (self.udp_range.clone(), GF_OFF.to_string(), self.udp_range.clone()),
        }
    }
}

/// Validate a comma-separated list of ports/ranges (service.bat:833-867): every item
/// is `N` or `N-M` with `1..=65535`, no leading zeros, at most five digits, start <= end.
/// Returns the input normalized (whitespace removed) when valid.
pub fn validate_port_range(input: &str) -> Option<String> {
    let normalized: String = input.chars().filter(|c| !c.is_whitespace()).collect();
    if normalized.is_empty() {
        return None;
    }
    for item in normalized.split(',') {
        if item.is_empty() {
            return None;
        }
        let (start_s, end_s) = match item.split_once('-') {
            Some((a, b)) => (a, b),
            None => (item, item),
        };
        for part in [start_s, end_s] {
            // The original's regex is [1-9][0-9]* — digits, no leading zero.
            if part.is_empty()
                || part.len() > 5
                || part.starts_with('0')
                || !part.chars().all(|c| c.is_ascii_digit())
            {
                return None;
            }
        }
        let start: u32 = start_s.parse().ok()?;
        let end: u32 = end_s.parse().ok()?;
        if start == 0 || start > 65535 || end > 65535 || start > end {
            return None;
        }
    }
    Some(normalized)
}

/// YouTube WebSocket mode — the four modes of the original's `:youtube_ws_switch`
/// menu (service.bat:892-895). A missing settings file defaults to `ws-disorder`
/// (service.bat:889); a file without a `mode=` line resolves to `disabled`
/// (the original's request-matching loop falls through to it).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum YoutubeWsMode {
    Disabled,
    WsFake,
    #[default]
    WsDisorder,
    WsDisorder2,
}

impl YoutubeWsMode {
    /// The mode list for choice controls, in the original's menu order.
    pub const ALL: [YoutubeWsMode; 4] = [
        YoutubeWsMode::Disabled,
        YoutubeWsMode::WsFake,
        YoutubeWsMode::WsDisorder,
        YoutubeWsMode::WsDisorder2,
    ];

    /// Segment labels for choice controls, tied to `ALL`'s order.
    pub const LABELS: [&'static str; 4] = ["Выкл", "ws-fake", "ws-disorder", "ws-disorder2"];

    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "disabled" => YoutubeWsMode::Disabled,
            "ws-fake" => YoutubeWsMode::WsFake,
            "ws-disorder" => YoutubeWsMode::WsDisorder,
            "ws-disorder2" => YoutubeWsMode::WsDisorder2,
            // An unknown requested mode settles on disabled in the original's
            // matching loop (service.bat:910-913 falls through to `disabled`).
            _ => YoutubeWsMode::Disabled,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            YoutubeWsMode::Disabled => "disabled",
            YoutubeWsMode::WsFake => "ws-fake",
            YoutubeWsMode::WsDisorder => "ws-disorder",
            YoutubeWsMode::WsDisorder2 => "ws-disorder2",
        }
    }

    pub fn index(self) -> usize {
        YoutubeWsMode::ALL.iter().position(|m| *m == self).unwrap_or(0)
    }

    pub fn from_index(i: usize) -> Self {
        YoutubeWsMode::ALL.get(i).copied().unwrap_or_default()
    }

    /// The mode's ClientHello actions spliced into the profile
    /// (`%YoutubeWSActions%`, service.bat:893-895).
    fn actions(self) -> &'static str {
        match self {
            YoutubeWsMode::Disabled => "",
            YoutubeWsMode::WsFake => {
                "--lua-desync=fake:blob=gz:tcp_seq=-10000:tcp_ack=-66000:ip_id=zero:repeats=5 --lua-desync=multidisorder:pos=1,midsld:ip_id=zero"
            }
            YoutubeWsMode::WsDisorder => "--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero",
            YoutubeWsMode::WsDisorder2 => {
                "--lua-desync=multidisorder:pos=1,sld+2,midsld+2,endhost-3:ip_id=zero"
            }
        }
    }

    /// `%YoutubeWSOptions%` (service.bat:898-902): empty when disabled; ws-fake adds
    /// its extra global `--blob=gz:0x00000000`.
    pub fn options_arg(self) -> String {
        if self == YoutubeWsMode::Disabled {
            return String::new();
        }
        let mut s = String::from(
            "--wf-tcp-empty=1 --ipcache-hostname=1 --lua-init=@\"..\\lua\\wssize-compensate.lua\" --lua-init=@\"..\\lua\\wssize-retry.lua\"",
        );
        if self == YoutubeWsMode::WsFake {
            s.push_str(" --blob=gz:0x00000000");
        }
        s
    }

    /// `%YoutubeWSProfile%` (service.bat:903): the GooglevideoWS profile with the
    /// mode's actions spliced in; empty when disabled.
    pub fn profile_arg(self) -> String {
        if self == YoutubeWsMode::Disabled {
            return String::new();
        }
        let actions = self.actions();
        format!(
            "--name=GooglevideoWS --filter-tcp=443 --hostlist-domains=googlevideo.com --payload=all --in-range=-s1 --lua-desync=wssize_first_retry --lua-desync=wssize_compensate --in-range=x --lua-desync=wssize:wsize=1:scale=1 --payload=tls_client_hello{} --new",
            if actions.is_empty() { String::new() } else { format!(" {}", actions) }
        )
    }
}

/// Load `utils\youtube_ws.enabled` (service.bat:881-889, 943-945): a single `mode=` line.
pub fn load_youtube_ws_mode(path: &Path) -> YoutubeWsMode {
    let Ok(content) = fs::read_to_string(path) else {
        // No file: the original requests ws-disorder (service.bat:889).
        return YoutubeWsMode::WsDisorder;
    };
    for line in content.lines() {
        if let Some((key, value)) = line.trim().split_once('=') {
            if key.trim().eq_ignore_ascii_case("mode") {
                return YoutubeWsMode::parse(value);
            }
        }
    }
    // File without a mode= line: the original's matching loop settles on disabled.
    YoutubeWsMode::Disabled
}

/// Save `utils\youtube_ws.enabled` (service.bat:943-945).
pub fn save_youtube_ws_mode(path: &Path, mode: YoutubeWsMode) -> std::io::Result<()> {
    fs::write(path, format!("mode={}\n", mode.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn game_filter_defaults_when_missing() {
        let dir = TempDir::new().unwrap();
        let s = GameFilterSettings::load(&dir.path().join("game_filter.enabled"));
        assert_eq!(s.mode, GameFilterMode::Disabled);
        assert_eq!(s.tcp_range, DEFAULT_GAME_TCP_RANGE);
        assert_eq!(s.udp_range, DEFAULT_GAME_UDP_RANGE);
    }

    #[test]
    fn game_filter_save_load_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("game_filter.enabled");
        let s = GameFilterSettings {
            mode: GameFilterMode::All,
            tcp_range: "1024-2000".to_string(),
            udp_range: "3000-4000".to_string(),
        };
        s.save(&path).unwrap();
        let loaded = GameFilterSettings::load(&path);
        assert_eq!(loaded.mode, GameFilterMode::All);
        assert_eq!(loaded.tcp_range, "1024-2000");
        assert_eq!(loaded.udp_range, "3000-4000");
    }

    #[test]
    fn game_filter_legacy_bare_forms() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("game_filter.enabled");
        // A bare legacy key flips the mode…
        fs::write(&path, "udp\n").unwrap();
        assert_eq!(GameFilterSettings::load(&path).mode, GameFilterMode::Udp);
        fs::write(&path, "tcp\n").unwrap();
        assert_eq!(GameFilterSettings::load(&path).mode, GameFilterMode::Tcp);
        fs::write(&path, "all\n").unwrap();
        assert_eq!(GameFilterSettings::load(&path).mode, GameFilterMode::All);
        // …while `tcp=`/`udp=` WITH a value only set the range (service.bat:731-736):
        // the mode stays whatever `mode=` said (here: the disabled default).
        fs::write(&path, "mode=all\ntcp=1024-2000\nudp=3000-4000\n").unwrap();
        let s = GameFilterSettings::load(&path);
        assert_eq!(s.mode, GameFilterMode::All);
        assert_eq!(s.tcp_range, "1024-2000");
        assert_eq!(s.udp_range, "3000-4000");
        fs::write(&path, "tcp=\n").unwrap();
        assert_eq!(GameFilterSettings::load(&path).mode, GameFilterMode::Tcp);
    }

    #[test]
    fn game_filter_placeholders_per_mode() {
        let mut s = GameFilterSettings::default();
        assert_eq!(s.placeholder_values(), ("12".into(), "12".into(), "12".into()));
        s.mode = GameFilterMode::Tcp;
        s.tcp_range = "1024-2000".into();
        assert_eq!(s.placeholder_values(), ("1024-2000".into(), "1024-2000".into(), "12".into()));
        s.mode = GameFilterMode::Udp;
        s.udp_range = "3000-4000".into();
        assert_eq!(s.placeholder_values(), ("3000-4000".into(), "12".into(), "3000-4000".into()));
        s.mode = GameFilterMode::All;
        assert_eq!(
            s.placeholder_values(),
            ("1024-2000".into(), "1024-2000".into(), "3000-4000".into())
        );
    }

    #[test]
    fn validate_port_range_accepts_and_rejects() {
        assert_eq!(validate_port_range("1024-65535").as_deref(), Some("1024-65535"));
        assert_eq!(validate_port_range("80,443,1000-2000").as_deref(), Some("80,443,1000-2000"));
        assert_eq!(validate_port_range(" 1024 - 2000 ").as_deref(), Some("1024-2000"));
        assert_eq!(validate_port_range(""), None);
        assert_eq!(validate_port_range("0"), None);
        assert_eq!(validate_port_range("65536"), None);
        assert_eq!(validate_port_range("2000-1024"), None);
        assert_eq!(validate_port_range("080"), None);
        assert_eq!(validate_port_range("1-2-3"), None);
        assert_eq!(validate_port_range("80,,"), None);
    }

    #[test]
    fn youtube_ws_defaults() {
        let dir = TempDir::new().unwrap();
        // Missing file -> ws-disorder (service.bat:889)
        assert_eq!(load_youtube_ws_mode(&dir.path().join("youtube_ws.enabled")), YoutubeWsMode::WsDisorder);
        // File without mode= -> disabled
        let path = dir.path().join("youtube_ws.enabled");
        fs::write(&path, "").unwrap();
        assert_eq!(load_youtube_ws_mode(&path), YoutubeWsMode::Disabled);
    }

    #[test]
    fn youtube_ws_save_load_roundtrip() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("youtube_ws.enabled");
        for mode in YoutubeWsMode::ALL {
            save_youtube_ws_mode(&path, mode).unwrap();
            assert_eq!(load_youtube_ws_mode(&path), mode);
            assert_eq!(YoutubeWsMode::parse(mode.as_str()), mode);
        }
    }

    #[test]
    fn youtube_ws_disabled_has_no_args() {
        assert!(YoutubeWsMode::Disabled.options_arg().is_empty());
        assert!(YoutubeWsMode::Disabled.profile_arg().is_empty());
    }

    #[test]
    fn youtube_ws_enabled_args_match_original() {
        let opts = YoutubeWsMode::WsDisorder.options_arg();
        assert!(opts.contains("--wf-tcp-empty=1"));
        assert!(opts.contains("wssize-compensate.lua"));
        assert!(!opts.contains("--blob=gz:0x00000000"));
        let opts_fake = YoutubeWsMode::WsFake.options_arg();
        assert!(opts_fake.contains("--blob=gz:0x00000000"));

        let profile = YoutubeWsMode::WsDisorder.profile_arg();
        assert!(profile.starts_with("--name=GooglevideoWS"));
        assert!(profile.contains("--lua-desync=multidisorder:pos=1,midsld-1:ip_id=zero"));
        assert!(profile.ends_with("--new"));
        let profile2 = YoutubeWsMode::WsDisorder2.profile_arg();
        assert!(profile2.contains("sld+2,midsld+2,endhost-3"));
        let profile_fake = YoutubeWsMode::WsFake.profile_arg();
        assert!(profile_fake.contains("tcp_seq=-10000"));
    }

    #[test]
    fn youtube_ws_unknown_mode_settles_on_disabled() {
        // The original's request-matching loop: an unknown mode= value never
        // matches a real mode and falls through to `disabled`.
        assert_eq!(YoutubeWsMode::parse("garbage"), YoutubeWsMode::Disabled);
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("youtube_ws.enabled");
        fs::write(&path, "mode=garbage\n").unwrap();
        assert_eq!(load_youtube_ws_mode(&path), YoutubeWsMode::Disabled);
    }

    #[test]
    fn mode_indices_roundtrip() {
        for m in GameFilterMode::ALL {
            assert_eq!(GameFilterMode::from_index(m.index()), m);
        }
        for m in YoutubeWsMode::ALL {
            assert_eq!(YoutubeWsMode::from_index(m.index()), m);
        }
    }
}