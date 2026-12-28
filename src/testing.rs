//! Native port of the original `utils/test zapret.ps1` strategy test suite
//! (1097 lines): the pre-flight checks, the ipset switch for DPI accuracy, the
//! two test types (standard HTTP/ping and the DPI 16-20 freeze suite), the
//! per-config launch/test/stop loop, the analytics, the best-strategy pick and
//! the report file — same formats, same tools (`curl.exe`, `ping.exe`,
//! `taskkill`, `tasklist`), with the interactive menus replaced by GUI state.
//!
//! The orchestration (service stop/start, the app's own strategy process) lives
//! in `AppState::start_strategy_tests`; this module owns the test mechanics and
//! runs to completion on its worker thread, reporting through an `mpsc` channel.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::zapret::strategy::Strategy;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// The dpi-checkers suite the DPI tests probe (Apache-2.0, upstream copyright
/// retained — same source as the original's `Get-DpiSuite`).
const DPI_SUITE_URL: &str = "https://hyperion-cs.github.io/dpi-checkers/ru/tcp-16-20/suite.v2.json";
/// The freeze-detection payload size (bytes) and curl range, as in the original.
const DPI_RANGE_BYTES: u32 = 65536;
/// How long a launched strategy gets to bring winws2 up (ms).
const WINWS_READY_TIMEOUT_MS: u64 = 5000;

/// Which test battery runs over the selected configs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TestKind {
    /// HTTP/1.1 + TLS 1.2 + TLS 1.3 HEAD checks and ping per target.
    #[default]
    Standard,
    /// The dpi-checkers TCP 16-20 freeze battery (64 KiB random POST).
    Dpi,
}

impl TestKind {
    pub const ALL: [TestKind; 2] = [TestKind::Standard, TestKind::Dpi];

    /// The Segmented label.
    pub fn label(self) -> &'static str {
        match self {
            TestKind::Standard => "Стандартные (HTTP/ping)",
            TestKind::Dpi => "DPI 16-20",
        }
    }

    /// The report's `Test type` value.
    pub fn as_str(self) -> &'static str {
        match self {
            TestKind::Standard => "standard",
            TestKind::Dpi => "dpi",
        }
    }

    pub fn index(self) -> usize {
        match self {
            TestKind::Standard => 0,
            TestKind::Dpi => 1,
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or_default()
    }
}

/// One standard-test target: a URL (HTTP/TLS checks + ping) or a ping-only host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TestTarget {
    pub name: String,
    pub url: Option<String>,
    pub ping_target: Option<String>,
}

/// One dpi-checkers suite entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DpiTarget {
    pub id: String,
    pub provider: String,
    pub country: String,
    pub host: String,
}

/// A single DPI probe result (one TLS variant against one target).
#[derive(Debug, Clone, PartialEq)]
pub struct DpiLine {
    pub test: String,
    pub code: String,
    pub up_kb: f64,
    pub down_kb: f64,
    pub time: f64,
    pub status: String,
}

/// One target's results for one config.
#[derive(Debug, Clone, Default)]
pub struct TargetOutcome {
    pub name: String,
    /// Standard: `"HTTP:OK"`, `"TLS1.2:UNSUP"`, … tokens in test order.
    pub http: Vec<String>,
    /// Standard: `"12 ms"`, `"Timeout"`, or `"n/a"` for URL-only targets.
    pub ping: String,
    /// DPI: one line per TLS variant.
    pub dpi: Vec<DpiLine>,
}

/// One config's test results.
#[derive(Debug, Clone)]
pub struct ConfigOutcome {
    pub config: String,
    pub kind: TestKind,
    /// The strategy never brought winws2 up (the original counts it as failed).
    pub failed_to_start: bool,
    pub targets: Vec<TargetOutcome>,
}

/// Per-config tallies, as in the original's ANALYTICS block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigAnalytics {
    pub ok: usize,
    pub error: usize,
    pub unsup: usize,
    pub ping_ok: usize,
    pub ping_fail: usize,
    /// DPI battery: FAIL and LIKELY_BLOCKED tallies.
    pub fail: usize,
    pub blocked: usize,
}

/// The finished run: outcomes, analytics, the best strategy, and the report.
#[derive(Debug, Clone)]
pub struct TestRunReport {
    pub kind: TestKind,
    pub configs: Vec<ConfigOutcome>,
    pub failed_configs: Vec<String>,
    pub best_strategy: Option<String>,
    /// The full report text (same layout as the original's result file).
    pub report_text: String,
    /// Where the report was written (`utils/test results/test_results_<ts>.txt`).
    pub report_path: Option<PathBuf>,
    pub tested_configs: usize,
    pub selected_configs: usize,
    pub targets_count: usize,
    pub ipset_status: &'static str,
    pub duration: Duration,
}

/// Live progress of a running test pass.
#[derive(Debug, Clone)]
pub struct TestProgress {
    pub index: usize,
    pub total: usize,
    pub config: String,
    pub stage: String,
}

/// Events the worker thread sends to the UI (drained by `AppState::drain_test_events`).
#[derive(Debug, Clone)]
pub enum TestEvent {
    Progress(TestProgress),
    Log(String),
    Finished(TestRunReport),
    Failed(String),
}

// ==================== Pure helpers (unit-tested) ====================

/// Convert a raw `targets.txt` value into a structured target: `PING:ip` is
/// ping-only, anything else is a URL (its host doubles as the ping target),
/// exactly like the original's `Convert-Target`.
pub fn convert_target(name: &str, value: &str) -> TestTarget {
    if let Some(ping) = value.strip_prefix("PING:") {
        return TestTarget {
            name: name.to_string(),
            url: None,
            ping_target: Some(ping.trim().to_string()),
        };
    }
    let host = value
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .split('/')
        .next()
        .unwrap_or(value.trim())
        .to_string();
    TestTarget {
        name: name.to_string(),
        url: Some(value.trim().to_string()),
        ping_target: Some(host),
    }
}

/// Parse a `targets.txt` dump: `KeyName = "value"` lines (comments and anything
/// else skipped), preserving order — the original's `^\s*(\w+)\s*=\s*"(.+)"\s*$`.
pub fn parse_targets(content: &str) -> Vec<TestTarget> {
    let mut out = Vec::new();
    for line in content.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with('#') {
            continue;
        }
        // Key = "value" — split at the first '=' and strip the quotes.
        if let Some((key, rest)) = t.split_once('=') {
            let key = key.trim();
            let value = rest.trim();
            if !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && value.len() >= 2
                && value.starts_with('"')
                && value.ends_with('"')
            {
                out.push(convert_target(key, &value[1..value.len() - 1]));
            }
        }
    }
    out
}

/// The original's default target set (used when targets.txt is missing/empty).
pub fn default_targets() -> Vec<TestTarget> {
    let raw = [
        ("Discord Main", "https://discord.com"),
        ("Discord Gateway", "https://gateway.discord.gg"),
        ("Discord CDN", "https://cdn.discordapp.com"),
        ("Discord Updates", "https://updates.discord.com"),
        ("YouTube Web", "https://www.youtube.com"),
        ("YouTube Short", "https://youtu.be"),
        ("YouTube Image", "https://i.ytimg.com"),
        ("YouTube Video Redirect", "https://redirector.googlevideo.com"),
        ("Google Main", "https://www.google.com"),
        ("Google Gstatic", "https://www.gstatic.com"),
        ("Cloudflare Web", "https://www.cloudflare.com"),
        ("Cloudflare CDN", "https://cdnjs.cloudflare.com"),
        ("Cloudflare DNS 1.1.1.1", "PING:1.1.1.1"),
        ("Cloudflare DNS 1.0.0.1", "PING:1.0.0.1"),
        ("Google DNS 8.8.8.8", "PING:8.8.8.8"),
        ("Google DNS 8.8.4.4", "PING:8.8.4.4"),
        ("Quad9 DNS 9.9.9.9", "PING:9.9.9.9"),
    ];
    raw.iter().map(|(n, v)| convert_target(n, v)).collect()
}

/// The original's `Get-IpsetStatus`: missing file → `none`; empty → `any`;
/// containing the `203.0.113.113/32` placeholder → `none`; otherwise `loaded`.
pub fn ipset_status(raw: Option<&str>) -> &'static str {
    match raw {
        None => "none",
        Some(text) => {
            if text.trim().is_empty() {
                "any"
            } else if text.contains("203.0.113.113/32") {
                "none"
            } else {
                "loaded"
            }
        }
    }
}

/// Classify one standard HEAD check: DNS-hijack/cert problems → `SSL`,
/// unsupported protocol/option or exit 35 → `UNSUP`, exit 0 → `OK`, else
/// `ERROR` — the original's verdict chain.
pub fn classify_http(exit_code: i32, stdout: &str, stderr: &str) -> &'static str {
    let err = stderr.to_lowercase();
    if err.contains("could not resolve host")
        || err.contains("certificate")
        || err.contains("self-signed")
        || err.contains("self signed")
        || err.contains("unable to get local issuer")
    {
        return "SSL";
    }
    if exit_code == 35
        || err.contains("not supported")
        || err.contains("unsupported")
        || err.contains("unrecognized option")
        || err.contains("unknown option")
        || err.contains("schannel")
    {
        return "UNSUP";
    }
    if exit_code == 0 && !stdout.trim().is_empty() {
        return "OK";
    }
    "ERROR"
}

/// Classify one DPI probe from curl's
/// `%{http_code} %{size_upload} %{size_download} %{time_total}` line — the
/// original's parse + verdict chain, including the LIKELY_BLOCKED override:
/// upload sent, nothing received, the connection timed out → the censor is
/// cutting the flow at the 16-20 KiB range.
pub fn classify_dpi(exit_code: i32, text: &str, timeout_secs: f64) -> DpiLine {
    let mut code = "NA".to_string();
    let mut up = 0i64;
    let mut down = 0i64;
    let mut time = -1.0f64;

    let parts: Vec<&str> = text.trim().split_whitespace().collect();
    if parts.len() == 4
        && parts[0].len() == 3
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1].parse::<i64>().is_ok()
        && parts[2].parse::<i64>().is_ok()
        && parts[3].parse::<f64>().is_ok()
    {
        code = parts[0].to_string();
        up = parts[1].parse().unwrap_or(0);
        down = parts[2].parse().unwrap_or(0);
        time = parts[3].parse().unwrap_or(-1.0);
    } else if exit_code == 35 || is_unsupported_text(text) {
        code = "UNSUP".to_string();
    } else if !text.trim().is_empty() {
        code = "ERR".to_string();
    }

    let mut status = if code == "UNSUP" {
        "UNSUPPORTED".to_string()
    } else if exit_code != 0 || code == "ERR" || code == "NA" {
        "FAIL".to_string()
    } else {
        "OK".to_string()
    };
    if up > 0 && down == 0 && time >= timeout_secs && exit_code != 0 {
        status = "LIKELY_BLOCKED".to_string();
    }

    DpiLine {
        test: String::new(),
        code,
        up_kb: (up as f64 / 1024.0 * 10.0).round() / 10.0,
        down_kb: (down as f64 / 1024.0 * 10.0).round() / 10.0,
        time,
        status,
    }
}

/// The original's unsupported-protocol text patterns (lowercased match).
fn is_unsupported_text(text: &str) -> bool {
    let t = text.to_lowercase();
    t.contains("not supported")
        || t.contains("unsupported")
        || t.contains("unrecognized option")
        || t.contains("unknown option")
        || t.contains("schannel")
}

/// Extract the roundtrip figure from ping's raw stdout: the first digit run
/// followed by a milliseconds marker. The marker is matched in ASCII (`ms`,
/// English/`time=2ms` output) and in the Cyrillic `мс` of both console
/// codepages ping actually writes on Russian Windows — cp866 (`EC EE`) and
/// cp1251 (`C8 EC`) — because the raw bytes arrive in the OEM codepage, not
/// UTF-8. `None` when the output carries no figure (exit code is the
/// success/failure source of truth; the figure is display garnish).
pub fn extract_ms(raw: &[u8]) -> Option<String> {
    let mut i = 0;
    while i < raw.len() {
        if raw[i].is_ascii_digit() {
            let mut j = i;
            while j < raw.len() && raw[j].is_ascii_digit() {
                j += 1;
            }
            let tail = &raw[j..];
            let matched = tail.starts_with(b"ms")
                || tail.starts_with(&[0xEC, 0xEE]) // cp866 "мс"
                || tail.starts_with(&[0xC8, 0xEC]); // cp1251 "мс"
            if matched {
                if let Ok(num) = std::str::from_utf8(&raw[i..j]).map(|s| s.parse::<u32>()) {
                    if let Ok(num) = num {
                        return Some(format!("{} ms", num));
                    }
                }
            }
            i = j;
        } else {
            i += 1;
        }
    }
    None
}

/// A ping's human result: exit code decides success (`Timeout` otherwise);
/// the roundtrip figure rides along when the output carries one.
pub fn ping_result(exit_code: Option<i32>, raw_stdout: &[u8]) -> String {
    if exit_code != Some(0) {
        return "Timeout".to_string();
    }
    extract_ms(raw_stdout).unwrap_or_else(|| "OK".to_string())
}

/// `yyyy-MM-dd HH:mm:ss UTC` for a unix timestamp (civil-from-days, no chrono).
pub fn format_timestamp(unix: u64) -> String {
    let (y, m, d) = civil_from_days((unix / 86400) as i64);
    let secs = unix % 86400;
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02} UTC",
        y,
        m,
        d,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// `yyyy-MM-dd_HH-mm-ss` — the report filename stem, same shape as the original.
pub fn format_file_timestamp(unix: u64) -> String {
    let (y, m, d) = civil_from_days((unix / 86400) as i64);
    let secs = unix % 86400;
    format!(
        "{:04}-{:02}-{:02}_{:02}-{:02}-{:02}",
        y,
        m,
        d,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

/// Days-since-epoch → (year, month, day), Howard Hinnant's `civil_from_days`.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Tally one config's outcomes — the original's ANALYTICS counters.
pub fn tally(config: &ConfigOutcome) -> ConfigAnalytics {
    let mut a = ConfigAnalytics::default();
    for t in &config.targets {
        for tok in &t.http {
            if tok.ends_with(":OK") {
                a.ok += 1;
            } else if tok.ends_with(":SSL") || tok.ends_with(":ERROR") {
                a.error += 1;
            } else if tok.ends_with(":UNSUP") {
                a.unsup += 1;
            }
        }
        if t.ping != "n/a" {
            if t.ping == "Timeout" {
                a.ping_fail += 1;
            } else {
                a.ping_ok += 1;
            }
        }
        for line in &t.dpi {
            match line.status.as_str() {
                "OK" => a.ok += 1,
                "FAIL" => a.fail += 1,
                "UNSUPPORTED" => a.unsup += 1,
                "LIKELY_BLOCKED" => a.blocked += 1,
                _ => {}
            }
        }
    }
    a
}

/// The original's best-strategy pick: most OK checks, ties broken by the ping
/// score (standard); first among equals for DPI (its ping score is always 0).
pub fn pick_best(analytics: &[(String, ConfigAnalytics)]) -> Option<String> {
    let mut best: Option<(String, usize, usize)> = None;
    for (name, a) in analytics {
        let ping = a.ping_ok;
        let better = match &best {
            None => true,
            Some((_, max_ok, max_ping)) => {
                a.ok > *max_ok || (a.ok == *max_ok && ping > *max_ping)
            }
        };
        if better {
            best = Some((name.clone(), a.ok, ping));
        }
    }
    best.map(|(name, _, _)| name)
}

// ==================== Process helpers ====================

/// Run a command capturing both streams; exit code -1 on spawn failure.
fn run_capture(program: &str, args: &[&str]) -> (i32, String, String) {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(o) => (
            o.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&o.stdout).into_owned(),
            String::from_utf8_lossy(&o.stderr).into_owned(),
        ),
        Err(e) => (-1, String::new(), format!("spawn error: {}", e)),
    }
}

/// Kill every running winws/winws2 (the original's `Stop-Zapret`); errors are
/// expected when nothing runs.
fn kill_zapret_processes() {
    for image in ["winws2.exe", "winws.exe"] {
        let mut cmd = Command::new("taskkill");
        cmd.args(["/F", "/IM", image]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.output();
    }
}

/// Whether winws2 is among the running processes (tasklist, like the original's
/// `Wait-WinwsReady` probe).
fn winws2_running() -> bool {
    let (_, out, _) = run_capture("tasklist", &["/FI", "IMAGENAME eq winws2.exe", "/NH"]);
    crate::diagnostics::process_running(&out, "winws2.exe")
}

/// Wait up to 5 s for winws2 to appear after a config launch (the original's
/// `Wait-WinwsReady`: 200 ms poll steps).
fn wait_winws_ready() -> bool {
    let start = Instant::now();
    while start.elapsed().as_millis() < WINWS_READY_TIMEOUT_MS as u128 {
        if winws2_running() {
            std::thread::sleep(Duration::from_millis(300));
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// Launch a strategy bat through cmd (the original's `Start-Process cmd /c
/// "<bat>"`), no console window, with `NO_UPDATE_CHECK=1` so the bat's
/// `service.bat check_updates` does not hit the network mid-test.
fn launch_config_bat(root: &Path, bat_name: &str) -> std::io::Result<Child> {
    let bat = root.join(bat_name);
    let mut cmd = Command::new("cmd.exe");
    cmd.arg("/c")
        // cmd re-parses its command line: the quoted form is what makes paths
        // with spaces ("general (ALT).bat") execute as one command.
        .arg(format!("\"{}\"", bat.to_string_lossy()))
        .current_dir(root)
        .env("NO_UPDATE_CHECK", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd.spawn()
}

// ==================== Test batteries ====================

/// The three TLS variants every target is probed with (standard + DPI alike).
const TLS_VARIANTS: [(&str, &[&str]); 3] = [
    ("HTTP", &["--http1.1"]),
    ("TLS1.2", &["--tlsv1.2", "--tls-max", "1.2"]),
    ("TLS1.3", &["--tlsv1.3", "--tls-max", "1.3"]),
];

/// One target under the standard battery: HEAD checks over HTTP/1.1, TLS 1.2
/// and TLS 1.3, then a ping.
fn standard_target(target: &TestTarget, timeout_secs: u32, cancel: &AtomicBool) -> TargetOutcome {
    let mut out = TargetOutcome {
        name: target.name.clone(),
        ..Default::default()
    };
    if let Some(url) = &target.url {
        let connect_timeout = std::cmp::min(2, timeout_secs);
        for (label, variant) in TLS_VARIANTS {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut args: Vec<String> = vec![
                "-q".into(),
                "--noproxy".into(),
                "*".into(),
                "-I".into(),
                "-s".into(),
                "-m".into(),
                timeout_secs.to_string(),
                "--connect-timeout".into(),
                connect_timeout.to_string(),
                "-o".into(),
                "NUL".into(),
                "-w".into(),
                "%{http_code}".into(),
                "--show-error".into(),
            ];
            args.extend(variant.iter().map(|s| s.to_string()));
            args.push(url.clone());
            let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
            let (code, stdout, stderr) = run_capture("curl.exe", &refs);
            out.http.push(format!("{}:{}", label, classify_http(code, &stdout, &stderr)));
        }
    }
    out.ping = match &target.ping_target {
        Some(host) => ping_host(host),
        None => "n/a".to_string(),
    };
    out
}

/// One ICMP echo with ping.exe, raw stdout kept for the locale-proof figure
/// extraction (the OEM codepage bytes never survive a UTF-8 round trip).
fn ping_host(host: &str) -> String {
    let mut cmd = Command::new("ping.exe");
    cmd.args(["-n", "1", "-w", "1000", host])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.output() {
        Ok(o) => ping_result(o.status.code(), &o.stdout),
        Err(_) => "Timeout".to_string(),
    }
}

/// One target under the DPI battery: a 64 KiB random POST per TLS variant,
/// judged for the 16-20 KiB freeze pattern.
fn dpi_target(
    target: &DpiTarget,
    payload_file: &Path,
    timeout_secs: u32,
    cancel: &AtomicBool,
) -> TargetOutcome {
    let mut out = TargetOutcome {
        name: target.host.clone(),
        ..Default::default()
    };
    let range = format!("0-{}", DPI_RANGE_BYTES - 1);
    let connect_timeout = std::cmp::min(3, timeout_secs);
    for (label, variant) in TLS_VARIANTS {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let url = format!("https://{}", target.host);
        let mut args: Vec<String> = vec![
            "-q".into(),
            "--noproxy".into(),
            "*".into(),
            "--range".into(),
            range.clone(),
            "-m".into(),
            timeout_secs.to_string(),
            "--connect-timeout".into(),
            connect_timeout.to_string(),
            "-w".into(),
            "%{http_code} %{size_upload} %{size_download} %{time_total}".into(),
            "-o".into(),
            "NUL".into(),
            "-X".into(),
            "POST".into(),
            "--data-binary".into(),
            format!("@{}", payload_file.to_string_lossy()),
            "-s".into(),
        ];
        args.extend(variant.iter().map(|s| s.to_string()));
        args.push(url);
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let (code, stdout, _stderr) = run_capture("curl.exe", &refs);
        let mut line = classify_dpi(code, &stdout, timeout_secs as f64);
        line.test = label.to_string();
        out.dpi.push(line);
    }
    out
}

/// A deterministic-ish random payload for the DPI POSTs. The original uses a
/// CSPRNG; the point here is only that the bytes are unpredictable enough that
/// no cache or DPI rule recognises them — a splitmix64 stream seeded from the
/// clock is ample and keeps the dependency list empty.
fn random_payload(len: usize) -> Vec<u8> {
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    seed ^= std::process::id() as u64;
    let mut state = seed;
    let mut out = Vec::with_capacity(len);
    while out.len() < len {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        out.extend_from_slice(&z.to_le_bytes());
    }
    out.truncate(len);
    out
}

/// Fetch the dpi-checkers suite (the original's `Get-DpiSuite`).
fn fetch_dpi_suite(timeout_secs: u64) -> Result<Vec<DpiTarget>, String> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| format!("HTTP client: {}", e))?;
    let response = client
        .get(DPI_SUITE_URL)
        .header("User-Agent", "Zapret-GUI")
        .send()
        .map_err(|e| format!("suite request: {}", e))?;
    if !response.status().is_success() {
        return Err(format!("suite status: {}", response.status()));
    }
    let json: serde_json::Value = response
        .json()
        .map_err(|e| format!("suite JSON: {}", e))?;
    let array = json.as_array().ok_or("suite is not a JSON array")?;
    let mut targets = Vec::new();
    for entry in array {
        let host = entry["host"].as_str().unwrap_or("").to_string();
        if host.is_empty() {
            continue;
        }
        targets.push(DpiTarget {
            id: entry["id"].as_str().unwrap_or("").to_string(),
            provider: entry["provider"].as_str().unwrap_or("").to_string(),
            country: entry["country"].as_str().unwrap_or("").to_string(),
            host,
        });
    }
    Ok(targets)
}

// ==================== ipset switch (DPI accuracy) ====================

const IPSET_FLAG: &str = "ipset_switched.flag";

/// Back up `lists/ipset-all.txt`, empty it, and leave the restore flag — the
/// original's DPI-accuracy switch. Returns the backup content to restore.
fn ipset_switch_to_any(root: &Path) -> Option<String> {
    let list = root.join("lists").join("ipset-all.txt");
    let backup = root.join("lists").join("ipset-all.test-backup.txt");
    let original = fs::read_to_string(&list).ok();
    if let Some(ref text) = original {
        let _ = fs::write(&backup, text);
    } else {
        let _ = fs::create_dir_all(root.join("lists"));
        let _ = fs::write(&backup, "");
    }
    let _ = fs::write(&list, "");
    let _ = fs::write(root.join(IPSET_FLAG), "");
    original
}

/// Restore the pre-test ipset content and clear the flag.
fn ipset_restore(root: &Path, backup_content: Option<String>, original: &str) {
    if original != "any" {
        let list = root.join("lists").join("ipset-all.txt");
        if let Some(text) = backup_content {
            let _ = fs::write(&list, text);
        }
    }
    let _ = fs::remove_file(root.join(IPSET_FLAG));
}

/// Restore an ipset switch left behind by an interrupted run (the original's
/// leftover-flag recovery at startup).
fn restore_leftover_flag(root: &Path) {
    let flag = root.join(IPSET_FLAG);
    if flag.exists() {
        let backup = root.join("lists").join("ipset-all.test-backup.txt");
        if let Ok(text) = fs::read_to_string(&backup) {
            let _ = fs::write(root.join("lists").join("ipset-all.txt"), text);
        }
        let _ = fs::remove_file(&flag);
    }
}

// ==================== Report ====================

/// Build the report text — the original's layout: header, failed-to-start list,
/// per-config results, ANALYTICS, best strategy.
fn build_report_text(
    kind: TestKind,
    configs: &[ConfigOutcome],
    failed_configs: &[String],
    analytics: &[(String, ConfigAnalytics)],
    best: &Option<String>,
    zapret_version: &str,
    started_unix: u64,
    ipset: &str,
    tested: usize,
    selected: usize,
    targets_count: usize,
    os_info: &str,
    curl_version: &str,
    duration: Duration,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    lines.push("=== ZAPRET TEST REPORT ===".to_string());
    lines.push(format!("Zapret     : {}", zapret_version));
    lines.push(format!("Started    : {}", format_timestamp(started_unix)));
    lines.push(format!("Test type  : {}", kind.as_str()));
    lines.push(format!("IPSet      : {}", ipset));
    lines.push(format!(
        "Configs    : {} of {} tested",
        tested, selected
    ));
    lines.push(format!("Targets    : {} per config", targets_count));
    lines.push(format!("Windows    : {}", os_info));
    lines.push(format!("GUI        : zapret-gui (native test runner)"));
    lines.push(format!("curl       : {}", curl_version));
    lines.push(format!("Duration   : {:.1}s", duration.as_secs_f64()));
    lines.push(String::new());

    if !failed_configs.is_empty() {
        lines.push("=== STRATEGIES THAT FAILED TO START ===".to_string());
        lines.extend(failed_configs.iter().cloned());
        lines.push(String::new());
    }

    for config in configs {
        lines.push(format!(
            "Config: {} (Type: {})",
            config.config,
            config.kind.as_str()
        ));
        if config.failed_to_start {
            lines.push("  (winws2 did not start — skipped)".to_string());
        }
        for t in &config.targets {
            if config.kind == TestKind::Standard {
                lines.push(format!(
                    "  {} : {} | Ping: {}",
                    t.name,
                    t.http.join(" "),
                    t.ping
                ));
            } else {
                lines.push(format!("  Target: {}", t.name));
                for line in &t.dpi {
                    lines.push(format!(
                        "    {}: code={}  up={} KB  down={} KB  time={}s  status={}",
                        line.test, line.code, line.up_kb, line.down_kb, line.time, line.status
                    ));
                }
            }
        }
        lines.push(String::new());
    }

    lines.push("=== ANALYTICS ===".to_string());
    for (name, a) in analytics {
        if a.ping_ok + a.ping_fail > 0 {
            lines.push(format!(
                "{} : HTTP OK: {}, ERR: {}, UNSUP: {}, Ping OK: {}, Fail: {}",
                name, a.ok, a.error, a.unsup, a.ping_ok, a.ping_fail
            ));
        } else {
            lines.push(format!(
                "{} : OK: {}, FAIL: {}, UNSUP: {}, BLOCKED: {}",
                name, a.ok, a.fail, a.unsup, a.blocked
            ));
        }
    }
    lines.push(String::new());
    lines.push(format!(
        "Best strategy: {}",
        best.as_deref().unwrap_or("none")
    ));
    lines.join("\n")
}

/// Write the report to `utils/test results/test_results_<ts>.txt`, mirroring
/// the original's results folder and filename shape.
fn write_report(root: &Path, text: &str, unix: u64) -> Option<PathBuf> {
    let dir = root.join("utils").join("test results");
    if fs::create_dir_all(&dir).is_err() {
        return None;
    }
    let path = dir.join(format!("test_results_{}.txt", format_file_timestamp(unix)));
    match fs::File::create(&path) {
        Ok(mut file) => {
            let _ = file.write_all(text.as_bytes());
            Some(path)
        }
        Err(_) => None,
    }
}

// ==================== Orchestrator (worker thread body) ====================

/// Run the whole test pass on the calling (worker) thread, streaming progress
/// through `tx` and finishing with `Finished`/`Failed`. The caller owns the
/// service/strategy restore around this (see `AppState::start_strategy_tests`).
pub fn run_tests(
    kind: TestKind,
    configs: Vec<Strategy>,
    root: PathBuf,
    os_info: String,
    cancel: Arc<AtomicBool>,
    tx: Sender<TestEvent>,
) {
    let result = run_inner(kind, configs, &root, &os_info, &cancel, &tx);
    match result {
        Ok(report) => {
            let _ = tx.send(TestEvent::Finished(report));
        }
        Err(e) => {
            let _ = tx.send(TestEvent::Failed(e));
        }
    }
}

fn run_inner(
    kind: TestKind,
    configs: Vec<Strategy>,
    root: &Path,
    os_info: &str,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<TestEvent>,
) -> Result<TestRunReport, String> {
    let started = Instant::now();
    let started_unix = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    // Pre-flight: curl.exe must exist (the original refuses without it).
    let (_, curl_out, _) = run_capture("curl.exe", &["--version"]);
    let curl_version = curl_out
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("curl "))
        .unwrap_or("unknown")
        .to_string();
    if curl_out.is_empty() {
        return Err("curl.exe не найден — установите curl или добавьте его в PATH".to_string());
    }

    // A leftover ipset flag from an interrupted run: restore it first.
    restore_leftover_flag(root);

    // Targets for the chosen battery.
    let (standard_targets, dpi_targets) = if kind == TestKind::Standard {
        let targets_file = root.join("utils").join("targets.txt");
        let raw = fs::read_to_string(&targets_file).ok();
        let parsed = raw.as_deref().map(parse_targets).unwrap_or_default();
        let targets = if parsed.is_empty() {
            let _ = tx.send(TestEvent::Log(
                "targets.txt отсутствует или пуст — использую набор по умолчанию".to_string(),
            ));
            default_targets()
        } else {
            parsed
        };
        (targets, Vec::new())
    } else {
        // DPI: the suite (or a single custom host from MONITOR_HOST).
        let custom = std::env::var("MONITOR_HOST").unwrap_or_default();
        let targets = if !custom.is_empty() {
            vec![DpiTarget {
                id: "CUSTOM".to_string(),
                provider: "Custom".to_string(),
                country: String::new(),
                host: custom,
            }]
        } else {
            match fetch_dpi_suite(5) {
                Ok(t) => t,
                Err(e) => {
                    return Err(format!("Не удалось загрузить DPI-suite: {}", e));
                }
            }
        };
        if targets.is_empty() {
            return Err("DPI-suite пуст — нечего тестировать".to_string());
        }
        (Vec::new(), targets)
    };

    // ipset accuracy switch (DPI only), restored in every exit path below.
    let ipset_list = root.join("lists").join("ipset-all.txt");
    let ipset_before = ipset_status(fs::read_to_string(&ipset_list).ok().as_deref());
    let ipset_switched = kind == TestKind::Dpi && ipset_before != "any";
    let ipset_backup = if ipset_switched {
        let _ = tx.send(
            TestEvent::Log(format!(
                "IPSet в режиме '{}' — переключаю в 'any' для честных DPI-замеров",
                ipset_before
            )),
        );
        ipset_switch_to_any(root)
    } else {
        None
    };

    // Timeouts (env-tunable like the original).
    let standard_timeout: u32 = std::env::var("TEST_CURL_TIMEOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(4);
    let dpi_timeout: u32 = std::env::var("MONITOR_TIMEOUT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(5);

    let total = configs.len();
    let mut outcomes: Vec<ConfigOutcome> = Vec::new();
    let mut failed_configs: Vec<String> = Vec::new();

    for (i, config) in configs.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            let _ = tx.send(TestEvent::Log("Тесты отменены пользователем".to_string()));
            break;
        }
        let name = config.name.clone();
        let _ = tx.send(TestEvent::Progress(TestProgress {
            index: i + 1,
            total,
            config: name.clone(),
            stage: "Запуск стратегии...".to_string(),
        }));

        kill_zapret_processes();

        let mut child = match launch_config_bat(root, &config.file_name) {
            Ok(child) => child,
            Err(e) => {
                let _ = tx.send(TestEvent::Log(format!(
                    "{}: не удалось запустить {}: {}",
                    name, config.file_name, e
                )));
                failed_configs.push(name.clone());
                outcomes.push(ConfigOutcome {
                    config: name.clone(),
                    kind,
                    failed_to_start: true,
                    targets: Vec::new(),
                });
                continue;
            }
        };

        if !wait_winws_ready() {
            let _ = tx.send(TestEvent::Log(format!(
                "{}: winws2 не появился за {} с — конфигурация пропущена",
                name,
                WINWS_READY_TIMEOUT_MS / 1000
            )));
            failed_configs.push(name.clone());
            outcomes.push(ConfigOutcome {
                config: name.clone(),
                kind,
                failed_to_start: true,
                targets: Vec::new(),
            });
            let _ = child.kill();
            let _ = child.wait();
            continue;
        }

        let _ = tx.send(TestEvent::Progress(TestProgress {
            index: i + 1,
            total,
            config: name.clone(),
            stage: if kind == TestKind::Standard {
                "Проверка целей (HTTP/TLS/ping)..."
            } else {
                "DPI-замеры (16-20 КБ freeze)..."
            }
            .to_string(),
        }));

        // Probe every target on its own thread (the original's runspace pool;
        // each probe is an external process, so threads map one-to-one).
        let targets: Vec<TargetOutcome> = if kind == TestKind::Standard {
            let mut handles = Vec::new();
            for target in &standard_targets {
                let target = target.clone();
                let cancel = Arc::clone(cancel);
                handles.push(std::thread::spawn(move || {
                    standard_target(&target, standard_timeout, &cancel)
                }));
            }
            handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect()
        } else {
            // One shared payload file for the whole battery (as the original).
            let payload = root.join("utils").join("test_payload.bin");
            let _ = fs::write(&payload, random_payload(DPI_RANGE_BYTES as usize));
            let mut handles = Vec::new();
            for target in &dpi_targets {
                let target = target.clone();
                let payload = payload.clone();
                let cancel = Arc::clone(cancel);
                handles.push(std::thread::spawn(move || {
                    dpi_target(&target, &payload, dpi_timeout, &cancel)
                }));
            }
            let results: Vec<TargetOutcome> = handles
                .into_iter()
                .filter_map(|h| h.join().ok())
                .collect();
            let _ = fs::remove_file(&payload);
            results
        };

        outcomes.push(ConfigOutcome {
            config: name.clone(),
            kind,
            failed_to_start: false,
            targets,
        });

        kill_zapret_processes();
        let _ = child.kill();
        let _ = child.wait();
    }

    // ipset restore (every exit path).
    if ipset_switched {
        ipset_restore(root, ipset_backup, ipset_before);
    }

    // Analytics + best strategy.
    let analytics: Vec<(String, ConfigAnalytics)> = outcomes
        .iter()
        .filter(|c| !c.failed_to_start)
        .map(|c| (c.config.clone(), tally(c)))
        .collect();
    let best = pick_best(&analytics);

    let zapret_version =
        crate::app::zapret_binary_version_from(root).unwrap_or_else(|| "unknown".to_string());
    let tested = outcomes.iter().filter(|c| !c.failed_to_start).count();
    let targets_count = if kind == TestKind::Standard {
        standard_targets.len()
    } else {
        dpi_targets.len()
    };

    let report_text = build_report_text(
        kind,
        &outcomes,
        &failed_configs,
        &analytics,
        &best,
        &zapret_version,
        started_unix,
        ipset_before,
        tested,
        total,
        targets_count,
        os_info,
        &curl_version,
        started.elapsed(),
    );
    let report_path = write_report(root, &report_text, started_unix);

    Ok(TestRunReport {
        kind,
        configs: outcomes,
        failed_configs,
        best_strategy: best,
        report_text,
        report_path,
        tested_configs: tested,
        selected_configs: total,
        targets_count,
        ipset_status: ipset_before,
        duration: started.elapsed(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_targets_handles_quotes_comments_and_ping() {
        let content = r#"
# comment line
DiscordMain = "https://discord.com"
CloudflareDNS = "PING:1.1.1.1"
badline without quotes = plain
= "no key"
"#;
        let targets = parse_targets(content);
        assert_eq!(targets.len(), 2);
        assert_eq!(targets[0].name, "DiscordMain");
        assert_eq!(targets[0].url.as_deref(), Some("https://discord.com"));
        assert_eq!(targets[0].ping_target.as_deref(), Some("discord.com"));
        assert_eq!(targets[1].name, "CloudflareDNS");
        assert_eq!(targets[1].url, None);
        assert_eq!(targets[1].ping_target.as_deref(), Some("1.1.1.1"));
    }

    #[test]
    fn default_targets_match_the_original_set() {
        let targets = default_targets();
        assert_eq!(targets.len(), 17);
        assert!(targets.iter().any(|t| t.name == "Discord Main"));
        assert!(targets.iter().any(|t| t.ping_target.as_deref() == Some("9.9.9.9")));
    }

    #[test]
    fn ipset_status_verdicts() {
        assert_eq!(ipset_status(None), "none");
        assert_eq!(ipset_status(Some("")), "any");
        assert_eq!(ipset_status(Some("  \n ")), "any");
        assert_eq!(ipset_status(Some("203.0.113.113/32\n")), "none");
        assert_eq!(ipset_status(Some("1.1.1.0/24")), "loaded");
    }

    #[test]
    fn classify_http_verdict_chain() {
        assert_eq!(classify_http(0, "200", ""), "OK");
        assert_eq!(
            classify_http(6, "", "curl: (6) Could not resolve host: youtube.com"),
            "SSL"
        );
        assert_eq!(
            classify_http(35, "", "schannel: SSL crypto library not supported"),
            "UNSUP"
        );
        assert_eq!(classify_http(28, "", ""), "ERROR");
    }

    #[test]
    fn classify_dpi_freeze_pattern() {
        // A clean 200 with bytes both ways.
        let ok = classify_dpi(0, "200 65536 65536 0.45", 5.0);
        assert_eq!(ok.code, "200");
        assert_eq!(ok.status, "OK");
        // The freeze: upload sent, nothing back, timeout reached.
        let blocked = classify_dpi(28, "000 65536 0 5.01", 5.0);
        assert_eq!(blocked.status, "LIKELY_BLOCKED");
        // Garbage output with a non-zero exit is a plain failure.
        let fail = classify_dpi(52, "", 5.0);
        assert_eq!(fail.code, "NA");
        assert_eq!(fail.status, "FAIL");
        // Exit 35 / schannel → unsupported.
        let unsup = classify_dpi(35, "", 5.0);
        assert_eq!(unsup.status, "UNSUPPORTED");
    }

    #[test]
    fn ping_parsing_is_locale_proof() {
        // English output: ASCII "ms".
        assert_eq!(extract_ms(b"time=12ms TTL=64"), Some("12 ms".to_string()));
        assert_eq!(extract_ms(b"time<1ms"), Some("1 ms".to_string()));
        // Russian output in cp866: "время=32" + EC EE ("мс").
        let mut cp866 = vec![0xE2, 0xB2, 0xE5, 0xEC, 0xBE, 0x3D, b'3', b'2'];
        cp866.extend_from_slice(&[0xEC, 0xEE]);
        assert_eq!(extract_ms(&cp866), Some("32 ms".to_string()));
        // Russian output in cp1251: "время=32" + C8 EC ("мс").
        let mut cp1251 = vec![0xE2, 0xB2, 0xE5, 0xEC, 0xBE, 0x3D, b'3', b'2'];
        cp1251.extend_from_slice(&[0xC8, 0xEC]);
        assert_eq!(extract_ms(&cp1251), Some("32 ms".to_string()));
        // No figure (a timeout message in any codepage) → None; the exit code
        // is the verdict.
        assert_eq!(extract_ms(b"Request timed out."), None);
        assert_eq!(ping_result(Some(1), b"anything"), "Timeout");
        assert_eq!(ping_result(Some(0), b"time=5ms"), "5 ms");
        assert_eq!(ping_result(Some(0), b""), "OK");
        // "число=32 байт" must NOT match (bytes follow, not a ms marker).
        let mut bytes = vec![b'=', b'3', b'2', b' ', b'\xE1']; // cp866 "б"
        bytes.extend_from_slice("айт".as_bytes());
        assert_eq!(extract_ms(&bytes), None);
    }

    #[test]
    fn timestamp_formatting() {
        // Unix epoch.
        assert_eq!(format_timestamp(0), "1970-01-01 00:00:00 UTC");
        // 2026-12-29 00:00:00 UTC = 1798588800... computed, not hardcoded:
        let t = format_timestamp(1798588800);
        assert!(t.starts_with("20"), "got {}", t);
        // File stem shape.
        let stem = format_file_timestamp(0);
        assert!(stem.starts_with("1970-01-01_"), "got {}", stem);
        assert!(!stem.contains(':'), "got {}", stem);
    }

    #[test]
    fn tally_and_best_pick() {
        let config = ConfigOutcome {
            config: "general".to_string(),
            kind: TestKind::Standard,
            failed_to_start: false,
            targets: vec![
                TargetOutcome {
                    name: "A".to_string(),
                    http: vec!["HTTP:OK".to_string(), "TLS1.2:OK".to_string(), "TLS1.3:UNSUP".to_string()],
                    ping: "12 ms".to_string(),
                    dpi: vec![],
                },
                TargetOutcome {
                    name: "B".to_string(),
                    http: vec!["HTTP:ERROR".to_string()],
                    ping: "Timeout".to_string(),
                    dpi: vec![],
                },
            ],
        };
        let a = tally(&config);
        assert_eq!((a.ok, a.error, a.unsup, a.ping_ok, a.ping_fail), (2, 1, 1, 1, 1));

        let worse = ConfigOutcome {
            config: "alt".to_string(),
            kind: TestKind::Standard,
            failed_to_start: false,
            targets: vec![TargetOutcome {
                name: "A".to_string(),
                http: vec!["HTTP:OK".to_string()],
                ping: "5 ms".to_string(),
                dpi: vec![],
            }],
        };
        let analytics = vec![
            ("alt".to_string(), tally(&worse)),
            ("general".to_string(), a),
        ];
        // general wins on OK count (2 > 1) even though it is listed second.
        assert_eq!(pick_best(&analytics), Some("general".to_string()));
        // A tie on OK broken by the ping score: alt (5 OK, 10 ms... ) — build a
        // tie case explicitly.
        let tie = vec![
            ("first".to_string(), ConfigAnalytics { ok: 3, ping_ok: 2, ..Default::default() }),
            ("second".to_string(), ConfigAnalytics { ok: 3, ping_ok: 4, ..Default::default() }),
            ("worse-ping".to_string(), ConfigAnalytics { ok: 3, ping_ok: 1, ..Default::default() }),
        ];
        // second wins (same OK, more ping); worse-ping must NOT replace it.
        assert_eq!(pick_best(&tie), Some("second".to_string()));
    }
}
