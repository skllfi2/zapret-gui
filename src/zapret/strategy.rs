//! Zapret bypass strategies — enumeration and winws2 argument parsing, ported from
//! service.bat's `:main` picker (lines 251-343). The original lists every `*.bat`
//! in the zapret folder except `service*`, lets the user pick one, parses the
//! `winws2.exe` command line out of it, substitutes the `%BIN%` / `%LISTS%` /
//! `%LUA%` / `%GameFilter*%` / `%YoutubeWS*%` placeholders, and starts the service
//! with those real arguments. This module does the same parsing so the GUI offers
//! the real command lines instead of invented ones.

use std::fs;
use std::path::Path;

use super::settings::{GameFilterSettings, YoutubeWsMode};

/// One selectable strategy: a `general*.bat` file with its parsed winws2 command line.
#[derive(Debug, Clone)]
pub struct Strategy {
    /// Display and registry name — the file stem (the original writes `%%~nF` into
    /// HKLM\...\Services\zapret when a strategy is applied).
    pub name: String,
    /// File name, e.g. `"general (ALT).bat"`.
    pub file_name: String,
    /// Parsed `winws2.exe` arguments, leading `--chdir` included (as the original's
    /// service binPath has). Empty when the file's command line could not be read —
    /// the picker still lists it; launching it fails with an error.
    pub args: Vec<String>,
}

/// The placeholder values substituted into a strategy's command line (the token set
/// and order follow service.bat:307-314).
#[derive(Debug, Clone)]
pub struct Substitutions {
    pub game_filter: String,
    pub game_filter_tcp: String,
    pub game_filter_udp: String,
    pub youtube_ws_options: String,
    pub youtube_ws_profile: String,
}

impl Substitutions {
    /// Build the substitutions from the current game filter and YouTube WS settings.
    pub fn new(game: &GameFilterSettings, yt: YoutubeWsMode) -> Self {
        let (game_filter, game_filter_tcp, game_filter_udp) = game.placeholder_values();
        Self {
            game_filter,
            game_filter_tcp,
            game_filter_udp,
            youtube_ws_options: yt.options_arg(),
            youtube_ws_profile: yt.profile_arg(),
        }
    }
}

/// List the strategies in `zapret_root`: every `*.bat` except `service*.bat`, in the
/// original's numeric-aware order, each with its parsed arguments (empty when the
/// command line could not be read).
pub fn list_strategies(zapret_root: &Path, subs: &Substitutions) -> Vec<Strategy> {
    let mut files: Vec<String> = Vec::new();
    if let Ok(entries) = fs::read_dir(zapret_root) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else {
                continue;
            };
            let lower = name.to_lowercase();
            if lower.ends_with(".bat") && !lower.starts_with("service") {
                files.push(name);
            }
        }
    }
    files.sort_by(|a, b| {
        let ka = padded_key(a);
        let kb = padded_key(b);
        ka.to_lowercase().cmp(&kb.to_lowercase()).then_with(|| a.cmp(b))
    });
    files
        .into_iter()
        .map(|name| {
            let args = fs::read_to_string(zapret_root.join(&name))
                .ok()
                .and_then(|content| parse_winws2_args(&content, subs))
                .unwrap_or_default();
            Strategy {
                name: Path::new(&name)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_else(|| name.clone()),
                file_name: name,
                args,
            }
        })
        .collect()
}

/// The original's sort key: every digit group left-padded to 8 characters, then a
/// case-insensitive string comparison — service.bat:254 pads with
/// `[Regex]::Replace($_.Name, '(\d+)', { $args[0].Value.PadLeft(8, '0') })`, so
/// `general (ALT2).bat` sorts before `general (ALT10).bat`.
fn padded_key(name: &str) -> String {
    let mut out = String::new();
    let mut digits = String::new();
    for c in name.chars() {
        if c.is_ascii_digit() {
            digits.push(c);
        } else {
            flush_digits(&mut out, &mut digits);
            out.push(c);
        }
    }
    flush_digits(&mut out, &mut digits);
    out
}

fn flush_digits(out: &mut String, digits: &mut String) {
    if !digits.is_empty() {
        for _ in digits.len()..8 {
            out.push('0');
        }
        out.push_str(digits);
        digits.clear();
    }
}

/// Parse the `winws2.exe` command line out of a strategy `.bat` (service.bat:288-323):
/// capture everything after the first `winws2.exe"` on the `start ` line, follow `^`
/// continuations, skip blank and `;`-eol lines (as `for /f` does), apply the
/// placeholder substitutions, and split into arguments. `None` when the file has no
/// readable command ("Could not read the winws2 command from ...").
pub fn parse_winws2_args(content: &str, subs: &Substitutions) -> Option<Vec<String>> {
    const WINWS2_QUOTED: &str = "winws2.exe\"";
    // The original seeds the argument string with `--chdir` (service.bat:284) before
    // appending the parsed command line, so winws2 changes to its own directory and
    // the `.\` / `..\lists\` / `..\lua\` relative paths resolve from bin\.
    let mut joined = String::from("--chdir");
    let mut capture: u8 = 0;
    for raw in content.lines() {
        // `for /f` skips blank lines and lines starting with the eol character ';'.
        if raw.trim().is_empty() || raw.starts_with(';') {
            continue;
        }
        let mut line = raw.trim_end();
        if capture == 0 {
            if !line.to_ascii_lowercase().starts_with("start ") {
                continue;
            }
            let lower = line.to_ascii_lowercase();
            let Some(pos) = lower.find(WINWS2_QUOTED) else { continue };
            line = &line[pos + WINWS2_QUOTED.len()..];
            capture = 1;
        }
        // capture == 1: strip the continuation marker, trim, substitute, accumulate.
        let rest = if line.ends_with('^') {
            &line[..line.len() - 1]
        } else {
            capture = 2;
            line
        };
        let t = apply_subs(rest.trim(), subs);
        if !t.is_empty() {
            joined.push(' ');
            joined.push_str(&t);
        }
        if capture == 2 {
            break;
        }
    }
    if capture != 2 {
        return None;
    }
    Some(split_winws2_args(&joined))
}

/// The eight placeholder tokens of service.bat:307-314, substituted in the original's
/// order. `%GameFilter%` cannot collide with `%GameFilterTCP%`/`%GameFilterUDP%`: the
/// token requires the closing `%` right after the name.
fn apply_subs(s: &str, subs: &Substitutions) -> String {
    s.replace("%BIN%", ".\\")
        .replace("%LISTS%", "..\\lists\\")
        .replace("%LUA%", "..\\lua\\")
        .replace("%GameFilter%", &subs.game_filter)
        .replace("%GameFilterTCP%", &subs.game_filter_tcp)
        .replace("%GameFilterUDP%", &subs.game_filter_udp)
        .replace("%YoutubeWSOptions%", &subs.youtube_ws_options)
        .replace("%YoutubeWSProfile%", &subs.youtube_ws_profile)
}

/// Split a whitespace-joined argument line into arguments, keeping double-quoted
/// sections intact (`--hostlist="..\lists\my list.txt"` stays one token, quotes
/// included — the Win32 argument parser strips them the same way the service's
/// binPath command line gets parsed).
fn split_winws2_args(s: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has_content = false;
    for c in s.chars() {
        if c == '"' {
            in_quotes = !in_quotes;
            cur.push(c);
            has_content = true;
        } else if c.is_whitespace() && !in_quotes {
            if has_content {
                args.push(std::mem::take(&mut cur));
                has_content = false;
            }
        } else {
            cur.push(c);
            has_content = true;
        }
    }
    if has_content {
        args.push(cur);
    }
    args
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zapret::settings::GameFilterMode;
    use tempfile::TempDir;

    /// A synthetic strategy file shaped like the real general.bat: a `start` line
    /// carrying the first argument chunk, `^` continuations, blank lines between
    /// groups, and every placeholder family.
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
        Substitutions::new(&game, YoutubeWsMode::WsFake)
    }

    #[test]
    fn parses_start_line_with_continuations_and_subs() {
        let args = parse_winws2_args(BAT, &subs()).unwrap();
        assert_eq!(args[0], "--chdir");
        // %GameFilterTCP% substituted (tcp mode -> 1024-2000); %YoutubeWSOptions% expanded.
        assert!(args.contains(&"--wf-tcp-out=443,1024-2000".to_string()));
        assert!(args.contains(&"--wf-tcp-empty=1".to_string()));
        assert!(args.contains(&"--blob=gz:0x00000000".to_string()));
        // %LUA% / %LISTS% relative paths, quotes kept inside tokens.
        assert!(args.contains(&"--lua-init=@\"..\\lua\\blobs.lua\"".to_string()));
        assert!(args.contains(&"--ipset-exclude=\"..\\lists\\ipset-exclude.txt\"".to_string()));
        assert!(args.contains(&"--hostlist=\"..\\lists\\list-general.txt\"".to_string()));
        // The profile block and the final line (no ^) are both captured.
        assert!(args.iter().any(|a| a.starts_with("--name=GooglevideoWS")));
        assert!(args.contains(&"--new".to_string()));
        // %BIN% itself never appears in the captured tail (it precedes winws2.exe").
        assert!(!args.iter().any(|a| a.contains("%BIN%")));
    }

    #[test]
    fn parse_fails_without_command() {
        assert!(parse_winws2_args("@echo off\necho hello\n", &subs()).is_none());
        // A `start` line without winws2.exe" is not a command either.
        assert!(parse_winws2_args("start something else\n", &subs()).is_none());
        // Unterminated capture (file ends while still expecting continuations is fine,
        // but a start line whose tail never terminates... actually every path ends at
        // capture==2 unless the start line was never found):
        assert!(parse_winws2_args("start \"x\" /min \"other.exe\" --a\n", &subs()).is_none());
    }

    #[test]
    fn semicolon_eol_and_blank_lines_skipped() {
        let content = ";comment\n\nstart \"z\" /min \"w\\winws2.exe\" --a ^\n--b";
        let args = parse_winws2_args(content, &subs()).unwrap();
        assert_eq!(args, vec!["--chdir", "--a", "--b"]);
    }

    #[test]
    fn split_keeps_quoted_sections() {
        let args = split_winws2_args("--a=1 --hostlist=\"..\\lists\\my list.txt\" --b=2");
        assert_eq!(
            args,
            vec![
                "--a=1".to_string(),
                "--hostlist=\"..\\lists\\my list.txt\"".to_string(),
                "--b=2".to_string(),
            ]
        );
    }

    #[test]
    fn natural_sort_matches_original_padding() {
        let mut names = vec![
            "general (ALT10).bat",
            "general.bat",
            "general (ALT2).bat",
            "general (ALT).bat",
            "general (EXP).bat",
        ];
        names.sort_by(|a, b| {
            let ka = padded_key(a);
            let kb = padded_key(b);
            ka.to_lowercase().cmp(&kb.to_lowercase()).then_with(|| a.cmp(b))
        });
        assert_eq!(
            names,
            vec![
                "general (ALT).bat",
                "general (ALT2).bat",
                "general (ALT10).bat",
                "general (EXP).bat",
                "general.bat",
            ]
        );
    }

    #[test]
    fn lists_bats_excluding_service_and_other_files() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("general.bat"), BAT).unwrap();
        fs::write(dir.path().join("general (ALT2).bat"), BAT).unwrap();
        fs::write(dir.path().join("service.bat"), "echo service menu").unwrap();
        fs::write(dir.path().join("README.md"), "docs").unwrap();
        fs::write(dir.path().join("broken.bat"), "echo no command here").unwrap();

        let list = list_strategies(dir.path(), &subs());
        let names: Vec<&str> = list.iter().map(|s| s.name.as_str()).collect();
        // broken.bat sorts first ('b' < 'g'); service.bat and README.md excluded;
        // the unparseable file stays listed with empty args.
        assert_eq!(names, vec!["broken", "general (ALT2)", "general"]);
        let general = list.iter().find(|s| s.name == "general").unwrap();
        assert_eq!(general.file_name, "general.bat");
        assert_eq!(general.args[0], "--chdir");
        assert!(general.args.len() > 5);
        let broken = list.iter().find(|s| s.name == "broken").unwrap();
        assert!(broken.args.is_empty());
    }

    #[test]
    fn subs_follow_game_filter_and_ws_mode() {
        let game = GameFilterSettings::default(); // disabled -> 12 everywhere
        let s = Substitutions::new(&game, YoutubeWsMode::Disabled);
        assert_eq!((s.game_filter.as_str(), s.game_filter_tcp.as_str(), s.game_filter_udp.as_str()), ("12", "12", "12"));
        assert!(s.youtube_ws_options.is_empty());
        assert!(s.youtube_ws_profile.is_empty());

        let game2 = GameFilterSettings {
            mode: GameFilterMode::All,
            tcp_range: "80".to_string(),
            udp_range: "443".to_string(),
        };
        let s2 = Substitutions::new(&game2, YoutubeWsMode::WsDisorder2);
        assert_eq!((s2.game_filter.as_str(), s2.game_filter_tcp.as_str(), s2.game_filter_udp.as_str()), ("80", "80", "443"));
        assert!(s2.youtube_ws_profile.contains("sld+2,midsld+2,endhost-3"));
    }
}