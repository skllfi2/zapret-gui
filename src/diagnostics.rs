//! System diagnostics — a port of service.bat's `:service_diagnostics`
//! (service.bat:389-711): the original's 18 checks, read-only. The original's
//! destructive/interactive cleanups (removing WinDivert, removing conflicting
//! bypass services, clearing Discord caches) are reported as findings with the
//! commands spelled out — the GUI never deletes anything on its own.

use std::fs;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// Result of a single diagnostic check
#[derive(Debug, Clone)]
pub struct CheckResult {
    pub name: String,
    pub command: String,
    pub output: String,
    /// False when the check found a real problem (the original's red `[X]`).
    pub success: bool,
    /// True when the check found something worth telling the user about that is
    /// not a failure (the original's yellow `[?]`).
    pub warn: bool,
    pub timestamp: u64,
    pub duration_ms: u128,
}

impl CheckResult {
    fn new(
        name: &str,
        command: &str,
        output: String,
        success: bool,
        warn: bool,
        duration_ms: u128,
    ) -> Self {
        Self {
            name: name.to_string(),
            command: command.to_string(),
            output,
            success,
            warn,
            timestamp: Self::now(),
            duration_ms,
        }
    }

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// Aggregated diagnostics report
#[derive(Debug, Clone, Default)]
pub struct DiagnosticsReport {
    pub checks: Vec<CheckResult>,
    pub total_checks: usize,
    pub passed_checks: usize,
    pub warned_checks: usize,
    pub failed_checks: usize,
    pub started_at: u64,
    pub completed_at: u64,
}

impl DiagnosticsReport {
    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }

    /// Create a new empty report
    pub fn new() -> Self {
        Self {
            started_at: Self::now(),
            ..Default::default()
        }
    }

    /// Add a check result to the report
    pub fn add_check(&mut self, result: CheckResult) {
        self.total_checks += 1;
        if !result.success {
            self.failed_checks += 1;
        } else if result.warn {
            self.warned_checks += 1;
        } else {
            self.passed_checks += 1;
        }
        self.checks.push(result);
    }

    /// Finalize the report
    pub fn finalize(&mut self) {
        self.completed_at = Self::now();
    }

    /// Get a summary string
    pub fn summary(&self) -> String {
        let warnings = if self.warned_checks > 0 {
            format!(", {} warnings", self.warned_checks)
        } else {
            String::new()
        };
        // The checks' own durations — the wall-clock started/completed stamps
        // are whole seconds, and labelling their difference "ms" read "1ms"
        // for a run that took a second.
        let duration_ms: u128 = self.checks.iter().map(|c| c.duration_ms).sum();
        format!(
            "Diagnostics completed: {}/{} checks passed, {} failed{}. Duration: {}ms",
            self.passed_checks,
            self.total_checks,
            self.failed_checks,
            warnings,
            duration_ms
        )
    }

    /// Get the detailed report as string
    pub fn detailed_report(&self) -> String {
        let mut output = String::new();
        output.push_str(&self.summary());
        output.push_str("\n\n");

        for check in &self.checks {
            let status = if !check.success {
                "FAILED"
            } else if check.warn {
                "WARNING"
            } else {
                "SUCCESS"
            };
            output.push_str(&format!("=== {} ===\n", check.name));
            output.push_str(&format!("Command: {}\n", check.command));
            output.push_str(&format!("Status: {}\n", status));
            output.push_str(&format!("Duration: {}ms\n", check.duration_ms));
            output.push_str(&format!("Output:\n{}\n\n", check.output));
        }

        output
    }

    /// Check if all checks passed
    pub fn all_passed(&self) -> bool {
        self.failed_checks == 0
    }
}

/// Russian «причина + как исправить» hint for a problem check (warn/fail) — the
/// results list shows it per problem row, because the raw English findings in
/// the output are easy to miss and the commands there are the actionable part.
/// `None` for checks that never carry advice (the caller only asks for problems,
/// so `None` falls back to a pointer at the raw report).
pub fn problem_advice(name: &str) -> Option<&'static str> {
    Some(match name {
        "Zapret Path" => "winws2.exe не найден в bin/ — обход не заработает. Обновите бинарники: Настройки → Обновления бинарников → «Проверить обновления».",
        "Base Filtering Engine" => "Служба BFE (Base Filtering Engine) не запущена — она нужна для работы WinDivert/zapret. Откройте services.msc: тип запуска «Автоматически», затем запустите службу.",
        "Proxy" => "Включён системный прокси — убедитесь, что он валиден. Если прокси не используется, отключите его: Параметры Windows → Сеть → Прокси.",
        "TCP Timestamps" => "TCP timestamps отключены — замедляет работу за некоторыми сетями и NAT. Включите (от администратора): netsh interface tcp set global timestamps=enabled, затем перезагрузите ПК.",
        "Adguard" => "Процесс AdguardSvc.exe запущен — Adguard может ломать Discord. Закройте Adguard или добавьте zapret в его исключения.",
        "Killer Services" => "Найдены службы Killer (Killer Suite) — они конфликтуют с zapret. Удалите Killer или отключите его службы через services.msc.",
        "Intel Connectivity" => "Найдена служба Intel Connectivity Network Service — конфликтует с zapret. Отключите её через services.msc.",
        "Check Point" => "Найдены службы Check Point — конфликтуют с zapret. Попробуйте удалить Check Point.",
        "SmartByte" => "Найдена служба SmartByte — конфликтует с zapret. Удалите её или отключите через services.msc.",
        "Cyrillic Path" => "В пути установки есть кириллические символы — если обход не работает, перенесите приложение в путь без кириллицы (например, C:\\zapret).",
        "OneDrive" => "zapret установлен в папку OneDrive — синхронизация может мешать winws2. Перенесите приложение вне OneDrive (например, C:\\zapret).",
        "WinDivert64.sys" => "Файл драйвера WinDivert не найден в bin/ — обход не заработает. Обновите бинарники: Настройки → Обновления бинарников.",
        "VPN Services" => "Запущены VPN-сервисы — некоторые VPN конфликтуют с zapret. Отключите все VPN на время работы обхода; какие именно службы найдены — в «Подробном выводе».",
        "Secure DNS (DoH)" => "Системный Secure DNS (DoH) не настроен — нажмите «Настроить DoH» (провайдер на выбор: Cloudflare, Quad9, Google, AdGuard; шифрование включится для всех активных интерфейсов) или в разделе «Настройки» → «Безопасный DNS (DoH)».",
        "Hosts File" => "В hosts есть записи youtube.com/youtu.be — они могут ломать доступ к YouTube. Удалите эти записи из C:\\Windows\\System32\\drivers\\etc\\hosts (от администратора).",
        "WinDivert Conflict" => "winws2 не запущен, но служба WinDivert активна — её может занимать другой обход. Освободите её (от администратора): net stop WinDivert && sc delete WinDivert.",
        "Conflicting Bypasses" => "Найдены конфликтующие службы обходов (GoodbyeDPI, discordfix_zapret, winws1/winws2) — удалите их (от администратора): net stop <служба> && sc delete <служба>; точный список — в «Подробном выводе».",
        _ => return None,
    })
}

/// The original's Cyrillic-path check (service.bat:502-509): the install path
/// contains characters from the Cyrillic ranges the original's PowerShell test
/// covers (`[а-яА-ЯёЁ]`).
pub fn path_has_cyrillic(path: &str) -> bool {
    path.chars().any(|c| {
        matches!(c,
            '\u{0430}'..='\u{044F}'   // а-я
            | '\u{0410}'..='\u{042F}' // А-Я
            | '\u{0451}' | '\u{0401}' // ё Ё
        )
    })
}

/// The original's hosts check (service.bat:566-575): non-comment entries for
/// youtube.com or youtu.be in the hosts file.
pub fn hosts_has_youtube_entries(content: &str) -> bool {
    content.lines().any(hosts_line_is_youtube)
}

const YOUTUBE_DOMAINS: [&str; 2] = ["youtube.com", "youtu.be"];

/// Is one hosts line an ACTIVE (uncommented) youtube.com/youtu.be entry?
///
/// Domain-TOKEN matching — exact or subdomain — not substring: the first token
/// is the address, the rest are hostnames, and iteration stops at an inline
/// `#`. So "www.youtube.com" and "YOUTU.BE" match, while "notyoutube.com",
/// "youtube.com.evil.tld" and commented lines do not. The hosts fix
/// (`fixes::fix_hosts`) uses the same predicate, so what the check warns about
/// is exactly what the fix comments out.
pub fn hosts_line_is_youtube(line: &str) -> bool {
    let t = line.trim();
    if t.is_empty() || t.starts_with('#') {
        return false;
    }
    t.split_whitespace()
        .skip(1)
        .take_while(|tok| !tok.starts_with('#'))
        .any(|dom| {
            let d = dom.to_lowercase();
            YOUTUBE_DOMAINS
                .iter()
                .any(|y| d == *y || d.ends_with(&format!(".{y}")))
        })
}

/// A registry value from a `reg query` line (the last whitespace-separated token,
/// hex `0x..` or decimal).
fn reg_value(line: &str) -> Option<u64> {
    line.split_whitespace().last().and_then(|v| {
        if let Some(hex) = v.strip_prefix("0x").or_else(|| v.strip_prefix("0X")) {
            u64::from_str_radix(hex, 16).ok()
        } else {
            v.parse::<u64>().ok()
        }
    })
}

/// The original's secure-DNS check (service.bat:551-563): any Dnscache
/// InterfaceSpecificParameters entry with DohFlags > 0.
pub fn has_doh_enabled(reg_output: &str) -> bool {
    reg_output.lines().any(|line| {
        line.to_lowercase().contains("dohflags") && reg_value(line).map(|n| n > 0).unwrap_or(false)
    })
}

/// The original's TCP-timestamps check (service.bat:427-439): a
/// `netsh interface tcp show global` line mentioning both "timestamps" and
/// "enabled" (the original's two-step findstr).
pub fn tcp_timestamps_enabled(output: &str) -> bool {
    output.lines().any(|line| {
        let lower = line.to_lowercase();
        lower.contains("timestamps") && lower.contains("enabled")
    })
}

/// Whether `tasklist` output lists the image (the "INFO: No tasks" line does not
/// contain the image name).
pub fn process_running(tasklist_output: &str, image: &str) -> bool {
    let image = image.to_lowercase();
    tasklist_output
        .lines()
        .any(|l| l.to_lowercase().contains(&image))
}

/// The original's proxy check (service.bat:407-424): ProxyEnable = 1.
pub fn proxy_enabled(reg_output: &str) -> bool {
    reg_output
        .lines()
        .any(|line| line.to_lowercase().contains("proxyenable") && reg_value(line) == Some(1))
}

/// The ProxyServer value from a `reg query` dump (empty when absent).
pub fn proxy_server(reg_output: &str) -> String {
    reg_output
        .lines()
        .find(|l| l.to_lowercase().contains("proxyserver"))
        .and_then(|l| l.split_whitespace().last())
        .unwrap_or("")
        .to_string()
}

/// Service names on `sc query` lines matching any needle — the original's
/// `for /f "tokens=2 delims=:"` extraction (service.bat:536-543).
pub fn matching_service_names(sc_query_output: &str, needles: &[&str]) -> Vec<String> {
    let mut names = Vec::new();
    for line in sc_query_output.lines() {
        let lower = line.to_lowercase();
        if needles.iter().any(|n| lower.contains(&n.to_lowercase())) {
            if let Some((_, rest)) = line.split_once(':') {
                let name = rest.trim();
                if !name.is_empty() {
                    names.push(name.to_string());
                }
            }
        }
    }
    names
}

/// The `sc query` lines matching a needle — the evidence trail for a finding.
fn matching_lines(output: &str, needle: &str) -> String {
    let needle = needle.to_lowercase();
    output
        .lines()
        .filter(|l| l.to_lowercase().contains(&needle))
        .collect::<Vec<_>>()
        .join("\n")
}

/// The `sc query` lines matching ALL needles — the original's chained findstr
/// (service.bat:463).
fn lines_matching_all(output: &str, needles: &[&str]) -> String {
    output
        .lines()
        .filter(|l| {
            let lower = l.to_lowercase();
            needles.iter().all(|n| lower.contains(&n.to_lowercase()))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Run system diagnostics (the original's 18 read-only checks)
pub struct Diagnostics;

impl Diagnostics {
    /// The original's `:service_diagnostics` (service.bat:389-711): all 18 checks,
    /// read-only. Each returns `(output, success, warn)` mirroring the original's
    /// green/red/yellow verdicts; the destructive cleanups become findings with
    /// the commands spelled out.
    pub fn run_full_diagnostics() -> DiagnosticsReport {
        let mut report = DiagnosticsReport::new();
        let root = crate::app::zapret_root();

        macro_rules! timed {
            ($name:expr, $command:expr, $body:expr) => {{
                let __start = SystemTime::now();
                let (__output, __success, __warn) = $body;
                let __duration = __start.elapsed().unwrap_or_default().as_millis();
                report.add_check(CheckResult::new($name, $command, __output, __success, __warn, __duration));
            }};
        }

        // 1. Zapret path (service.bat:394-396) — where everything is installed.
        timed!("Zapret Path", "check installed files", {
            let bin = root.join("bin").join("winws2.exe");
            let ok = bin.exists();
            let output = format!(
                "Root: {}\nwinws2.exe: {}\nlists: {}\nutils: {}",
                root.display(),
                if ok {
                    "found"
                } else {
                    "NOT FOUND — refresh the binaries"
                },
                root.join("lists").exists(),
                root.join("utils").exists(),
            );
            (output, ok, false)
        });

        // 2. Base Filtering Engine (service.bat:398-404) — required for zapret.
        timed!("Base Filtering Engine", "sc query BFE", {
            match Self::run_command(&["sc", "query", "BFE"]) {
                Ok(o) => {
                    let running = o.to_uppercase().contains("RUNNING");
                    let output = if running {
                        o
                    } else {
                        format!(
                            "[X] Base Filtering Engine is not running. This service is required for zapret to work.\n{}",
                            o
                        )
                    };
                    (output, running, false)
                }
                Err(e) => (format!("Error: {}", e), true, false),
            }
        });

        // 3. Proxy check (service.bat:407-425) — an enabled system proxy: warning.
        timed!("Proxy", "reg query HKCU Internet Settings /v ProxyEnable", {
            let ie_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            match Self::run_command(&["reg", "query", ie_key, "/v", "ProxyEnable"]) {
                Ok(o) if proxy_enabled(&o) => {
                    let server = Self::run_command(&["reg", "query", ie_key, "/v", "ProxyServer"])
                        .map(|s| proxy_server(&s))
                        .unwrap_or_default();
                    (
                        format!(
                            "[?] System proxy is enabled: {}\nMake sure it's valid or disable it if you don't use a proxy",
                            server
                        ),
                        true,
                        true,
                    )
                }
                Ok(o) => (o, true, false),
                Err(e) => (format!("Error: {}", e), true, false),
            }
        });

        // 4. TCP timestamps (service.bat:427-439) — disabled: warning with the
        //    enable hint. The original auto-enables; the GUI reports instead of
        //    changing system settings on its own.
        timed!("TCP Timestamps", "netsh interface tcp show global", {
            match Self::run_command(&["netsh", "interface", "tcp", "show", "global"]) {
                Ok(o) => {
                    let enabled = tcp_timestamps_enabled(&o);
                    let output = if enabled {
                        o
                    } else {
                        format!(
                            "[?] TCP timestamps are disabled. Enable: netsh interface tcp set global timestamps=enabled\n{}",
                            o
                        )
                    };
                    (output, true, !enabled)
                }
                Err(e) => (format!("Error: {}", e), true, false),
            }
        });

        // 5. AdguardSvc.exe (service.bat:442-449) — Adguard may break Discord.
        timed!("Adguard", "tasklist /FI \"IMAGENAME eq AdguardSvc.exe\"", {
            match Self::run_command(&["tasklist", "/FI", "IMAGENAME eq AdguardSvc.exe"]) {
                Ok(o) => {
                    let found = process_running(&o, "AdguardSvc.exe");
                    let output = if found {
                        format!("[X] Adguard process found. Adguard may cause problems with Discord.\n{}", o)
                    } else {
                        o
                    };
                    (output, !found, false)
                }
                Err(e) => (format!("Error: {}", e), true, false),
            }
        });

        // One `sc query` dump shared by the service-presence checks 6-9 and 13
        // (the original re-queries the full list for each check).
        let all_services = Self::run_command(&["sc", "query"]).unwrap_or_default();

        // 6. Killer (service.bat:452-459)
        timed!("Killer Services", "sc query | findstr Killer", {
            let found = matching_lines(&all_services, "killer");
            let hit = !found.is_empty();
            let output = if hit {
                format!("[X] Killer services found. Killer conflicts with zapret.\n{}", found)
            } else {
                "Killer check passed".to_string()
            };
            (output, !hit, false)
        });

        // 7. Intel Connectivity Network Service (service.bat:462-469)
        timed!("Intel Connectivity", "sc query | findstr Intel+Connectivity+Network", {
            let found = lines_matching_all(&all_services, &["intel", "connectivity", "network"]);
            let hit = !found.is_empty();
            let output = if hit {
                format!("[X] Intel Connectivity Network Service found. It conflicts with zapret.\n{}", found)
            } else {
                "Intel Connectivity check passed".to_string()
            };
            (output, !hit, false)
        });

        // 8. Check Point (service.bat:472-489)
        timed!("Check Point", "sc query | findstr TracSrvWrapper/EPWD", {
            let mut parts = Vec::new();
            let a = matching_lines(&all_services, "TracSrvWrapper");
            if !a.is_empty() {
                parts.push(a);
            }
            let b = matching_lines(&all_services, "EPWD");
            if !b.is_empty() {
                parts.push(b);
            }
            let hit = !parts.is_empty();
            let output = if hit {
                format!(
                    "[X] Check Point services found. Check Point conflicts with zapret.\nTry to uninstall Check Point.\n{}",
                    parts.join("\n")
                )
            } else {
                "Check Point check passed".to_string()
            };
            (output, !hit, false)
        });

        // 9. SmartByte (service.bat:492-499)
        timed!("SmartByte", "sc query | findstr SmartByte", {
            let found = matching_lines(&all_services, "smartbyte");
            let hit = !found.is_empty();
            let output = if hit {
                format!(
                    "[X] SmartByte services found. SmartByte conflicts with zapret.\nTry to uninstall or disable SmartByte through services.msc.\n{}",
                    found
                )
            } else {
                "SmartByte check passed".to_string()
            };
            (output, !hit, false)
        });

        // 10. Cyrillic path (service.bat:502-509)
        timed!("Cyrillic Path", "check install path", {
            let path = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            if path_has_cyrillic(&path) {
                (
                    format!(
                        "[?] The path where Zapret is installed contains Cyrillic characters: {}\nIf bypass doesn't work, try to move Zapret to another directory, for example in C:\\zapret",
                        path
                    ),
                    true,
                    true,
                )
            } else {
                (path, true, false)
            }
        });

        // 11. OneDrive (service.bat:512-523)
        timed!("OneDrive", "check install path against %OneDrive%", {
            let path = std::env::current_exe()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            match std::env::var("OneDrive") {
                Ok(od) if !od.trim().is_empty() => {
                    let inside = path.to_lowercase().contains(&od.trim().to_lowercase());
                    if inside {
                        (
                            "[X] Zapret is installed in a OneDrive folder.\nIf bypass doesn't work, try to move Zapret to another directory, for example in C:\\zapret"
                                .to_string(),
                            false,
                            false,
                        )
                    } else {
                        ("OneDrive check passed".to_string(), true, false)
                    }
                }
                _ => ("OneDrive check passed".to_string(), true, false),
            }
        });

        // 12. WinDivert64.sys file (service.bat:526-531)
        timed!("WinDivert64.sys", "check bin\\*.sys", {
            let bin = root.join("bin");
            let found = fs::read_dir(&bin)
                .map(|rd| {
                    rd.flatten().any(|e| {
                        e.path()
                            .extension()
                            .map(|x| x.eq_ignore_ascii_case("sys"))
                            .unwrap_or(false)
                    })
                })
                .unwrap_or(false);
            let output = if found {
                "WinDivert driver files present in bin\\".to_string()
            } else {
                "[X] WinDivert64.sys file NOT found in bin\\".to_string()
            };
            (output, found, false)
        });

        // 13. VPN (service.bat:533-548)
        timed!("VPN Services", "sc query | findstr VPN/HappService", {
            let names = matching_service_names(&all_services, &["vpn", "happservice"]);
            if names.is_empty() {
                ("VPN check passed".to_string(), true, false)
            } else {
                (
                    format!(
                        "[?] VPN services found: {}. Some VPNs can conflict with zapret.\nMake sure that all VPNs are disabled",
                        names.join(", ")
                    ),
                    true,
                    true,
                )
            }
        });

        // 14. Secure DNS / DoH (service.bat:551-563)
        timed!("Secure DNS (DoH)", "reg query Dnscache InterfaceSpecificParameters /s", {
            match Self::run_command(&[
                "reg",
                "query",
                r"HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters",
                "/s",
            ]) {
                Ok(o) => {
                    if has_doh_enabled(&o) {
                        ("Secure DNS check passed".to_string(), true, false)
                    } else {
                        (
                            "[?] Make sure you have configured secure DNS in a browser with some non-default DNS service provider,\nIf you use Windows 11 you can configure encrypted DNS in the Settings to hide this warning"
                                .to_string(),
                            true,
                            true,
                        )
                    }
                }
                Err(e) => (format!("Error: {}", e), true, false),
            }
        });

        // 15. Hosts file (service.bat:566-575)
        timed!("Hosts File", "check hosts for youtube entries", {
            let hosts_path = std::env::var("SystemRoot")
                .map(|sr| std::path::Path::new(&sr).join(r"System32\drivers\etc\hosts"))
                .unwrap_or_else(|_| {
                    std::path::PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts")
                });
            // Byte read + lossy decode: a hosts file with ANSI (CP1251) comments
            // is not valid UTF-8, and read_to_string would refuse it — the check
            // must see the domains regardless of the comment encoding.
            match fs::read(&hosts_path) {
                Ok(bytes) => {
                    let content = String::from_utf8_lossy(&bytes);
                    if hosts_has_youtube_entries(&content) {
                        (
                            "[?] Your hosts file contains entries for youtube.com or youtu.be. This may cause problems with YouTube access"
                                .to_string(),
                            true,
                            true,
                        )
                    } else {
                        ("Hosts file check passed".to_string(), true, false)
                    }
                }
                Err(_) => ("Hosts file not readable".to_string(), true, false),
            }
        });

        // 16. WinDivert conflict (service.bat:577-630) — the original stops and
        //     deletes WinDivert here; the GUI reports the finding and spells out
        //     the commands instead of deleting anything on its own.
        timed!("WinDivert Conflict", "tasklist winws2 + sc query WinDivert", {
            let winws_running = Self::run_command(&["tasklist", "/FI", "IMAGENAME eq winws2.exe"])
                .map(|o| process_running(&o, "winws2.exe"))
                .unwrap_or(false);
            let windivert_active = Self::run_command(&["sc", "query", "WinDivert"])
                .map(|o| {
                    let u = o.to_uppercase();
                    u.contains("RUNNING") || u.contains("STOP_PENDING")
                })
                .unwrap_or(false);
            if winws_running {
                (
                    "zapret is running (winws2 active) — WinDivert is in use by zapret".to_string(),
                    true,
                    false,
                )
            } else if windivert_active {
                (
                    "[?] winws2.exe is not running but the WinDivert service is active — another bypass may hold it.\nTo clear it yourself (as administrator): net stop WinDivert && sc delete WinDivert"
                        .to_string(),
                    true,
                    true,
                )
            } else {
                ("WinDivert conflict check passed".to_string(), true, false)
            }
        });

        // 17. Conflicting bypasses (service.bat:632-676) — the original offers to
        //     remove them after a Y/N prompt; the GUI lists them instead.
        timed!("Conflicting Bypasses", "sc query GoodbyeDPI/discordfix_zapret/winws1/winws2", {
            let mut found: Vec<String> = Vec::new();
            for svc in ["GoodbyeDPI", "discordfix_zapret", "winws1", "winws2"] {
                if Self::run_command(&["sc", "query", svc]).is_ok() {
                    found.push(svc.to_string());
                }
            }
            if found.is_empty() {
                ("Conflicting bypasses check passed".to_string(), true, false)
            } else {
                (
                    format!(
                        "[X] Conflicting bypass services found: {}.\nTo remove them yourself (as administrator): net stop <svc> && sc delete <svc>",
                        found.join(", ")
                    ),
                    false,
                    false,
                )
            }
        });

        // 18. Discord installations (service.bat:678-704) — the original clears the
        //     caches after a Y/N prompt; the GUI reports what is installed.
        timed!("Discord Installations", "check %APPDATA%\\discord*", {
            let appdata = std::env::var("APPDATA").unwrap_or_default();
            let mut found: Vec<String> = Vec::new();
            if !appdata.is_empty() {
                for d in ["discord", "discordptb", "discordcanary", "discorddevelopment"] {
                    if std::path::Path::new(&appdata).join(d).exists() {
                        found.push(d.to_string());
                    }
                }
            }
            let output = if found.is_empty() {
                "Discord installations were not found".to_string()
            } else {
                format!(
                    "Found: {}. The original offers to clear their caches; clearing is left to your judgment.",
                    found.join(", ")
                )
            };
            (output, true, false)
        });

        report.finalize();
        report
    }

    fn run_command(args: &[&str]) -> Result<String, DiagnosticsError> {
        let mut cmd = Command::new(args[0]);

        #[cfg(windows)]
        cmd.creation_flags(CREATE_NO_WINDOW);

        let output = cmd
            .args(&args[1..])
            .output()
            .map_err(|e| DiagnosticsError::Spawn(e))?;

        if output.status.success() {
            // The console tools write in the OEM code page (CP866 on Russian
            // Windows) — decode through console::decode_output, not lossy
            // UTF-8, or every Cyrillic character came out as .
            Ok(crate::console::decode_output(&output.stdout))
        } else {
            Err(DiagnosticsError::CommandFailed(
                crate::console::decode_output(&output.stderr),
            ))
        }
    }
}

/// Diagnostics errors
#[derive(Debug)]
pub enum DiagnosticsError {
    Spawn(std::io::Error),
    CommandFailed(String),
}

impl std::fmt::Display for DiagnosticsError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiagnosticsError::Spawn(e) => write!(f, "Failed to spawn diagnostics: {}", e),
            DiagnosticsError::CommandFailed(e) => write!(f, "Command failed: {}", e),
        }
    }
}

impl std::error::Error for DiagnosticsError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(name: &str, success: bool, warn: bool) -> CheckResult {
        CheckResult::new(name, "test", "success".to_string(), success, warn, 100)
    }

    #[test]
    fn test_diagnostics_report() {
        let mut report = DiagnosticsReport::new();

        // Add a successful check
        report.add_check(check("Test Check", true, false));

        // Add a failed check
        report.add_check(check("Failed Check", false, false));

        report.finalize();

        assert_eq!(report.total_checks, 2);
        assert_eq!(report.passed_checks, 1);
        assert_eq!(report.failed_checks, 1);
        assert!(!report.all_passed());

        let summary = report.summary();
        assert!(summary.contains("1/2 checks passed"));
        assert!(summary.contains("1 failed"));
    }

    #[test]
    fn test_diagnostics_report_all_passed() {
        let mut report = DiagnosticsReport::new();

        report.add_check(check("Check 1", true, false));
        report.add_check(check("Check 2", true, false));
        report.finalize();

        assert!(report.all_passed());
        assert_eq!(report.passed_checks, 2);
    }

    #[test]
    fn test_detailed_report() {
        let mut report = DiagnosticsReport::new();

        report.add_check(CheckResult::new(
            "Test",
            "echo test",
            "hello".to_string(),
            true,
            false,
            50,
        ));
        report.finalize();

        let detailed = report.detailed_report();
        assert!(detailed.contains("=== Test ==="));
        assert!(detailed.contains("Command: echo test"));
        assert!(detailed.contains("Status: SUCCESS"));
        assert!(detailed.contains("hello"));
    }

    #[test]
    fn test_report_warn_counting() {
        let mut report = DiagnosticsReport::new();

        report.add_check(check("Pass", true, false));
        report.add_check(check("Warn", true, true));
        report.add_check(check("Fail", false, false));
        report.finalize();

        assert_eq!(report.total_checks, 3);
        assert_eq!(report.passed_checks, 1);
        assert_eq!(report.warned_checks, 1);
        assert_eq!(report.failed_checks, 1);
        assert!(!report.all_passed());
        let summary = report.summary();
        assert!(summary.contains("1 warnings"));
        assert!(report.detailed_report().contains("Status: WARNING"));
    }

    #[test]
    fn test_path_has_cyrillic() {
        assert!(path_has_cyrillic("C:\\Привет\\zapret"));
        assert!(path_has_cyrillic("C:\\ Zapret \\ Ёлка"));
        assert!(!path_has_cyrillic("C:\\zapret\\bin"));
        assert!(!path_has_cyrillic("C:\\Users\\dexox\\app"));
    }

    #[test]
    fn test_hosts_has_youtube_entries() {
        assert!(hosts_has_youtube_entries("0.0.0.0 youtube.com\n"));
        assert!(hosts_has_youtube_entries("# comment\n127.0.0.1 YOUTU.BE\n"));
        assert!(!hosts_has_youtube_entries("# youtube.com is blocked here\n1.1.1.1 example.com\n"));
        assert!(!hosts_has_youtube_entries("127.0.0.1 localhost\n"));
    }

    #[test]
    fn test_hosts_line_matching_is_token_based() {
        // Exact and subdomain matches, case-insensitive, inline comments after
        // the domains still count (the domain token comes first)…
        assert!(hosts_line_is_youtube("0.0.0.0 youtube.com"));
        assert!(hosts_line_is_youtube("127.0.0.1 www.youtube.com m.youtube.com"));
        assert!(hosts_line_is_youtube("127.0.0.1 YOUTU.BE"));
        assert!(hosts_line_is_youtube("127.0.0.1 youtube.com # blocked"));
        // …but substrings of unrelated domains and commented entries never do.
        assert!(!hosts_line_is_youtube("127.0.0.1 notyoutube.com"));
        assert!(!hosts_line_is_youtube("127.0.0.1 youtube.com.evil.tld"));
        assert!(!hosts_line_is_youtube("# 127.0.0.1 youtube.com"));
        assert!(!hosts_line_is_youtube("127.0.0.1 # youtube.com"));
        assert!(!hosts_line_is_youtube(""));
        assert!(!hosts_line_is_youtube("127.0.0.1"));
    }

    #[test]
    fn test_has_doh_enabled() {
        assert!(has_doh_enabled("    DohFlags    REG_DWORD    0x2\n"));
        assert!(!has_doh_enabled("    DohFlags    REG_DWORD    0x0\n"));
        assert!(!has_doh_enabled("    OtherValue    REG_DWORD    0x5\n"));
        assert!(!has_doh_enabled(""));
    }

    #[test]
    fn test_tcp_timestamps_enabled() {
        assert!(tcp_timestamps_enabled("Timestamps              : enabled\n"));
        assert!(!tcp_timestamps_enabled("Timestamps              : disabled\n"));
        assert!(!tcp_timestamps_enabled("no timestamps here\n"));
    }

    #[test]
    fn test_process_running() {
        assert!(process_running(
            "Image Name                     PID\nAdguardSvc.exe               1234 Console",
            "AdguardSvc.exe"
        ));
        assert!(!process_running(
            "INFO: No tasks are running which match the specified criteria.",
            "AdguardSvc.exe"
        ));
    }

    #[test]
    fn test_proxy_enabled_and_server() {
        assert!(proxy_enabled("    ProxyEnable    REG_DWORD    0x1\n"));
        assert!(!proxy_enabled("    ProxyEnable    REG_DWORD    0x0\n"));
        assert_eq!(
            proxy_server("    ProxyServer    REG_SZ    127.0.0.1:8080\n"),
            "127.0.0.1:8080"
        );
        assert_eq!(proxy_server("nothing here\n"), "");
    }

    #[test]
    fn test_matching_service_names() {
        let dump = "SERVICE_NAME: VPNService\n        STATE : 4 RUNNING\nSERVICE_NAME: BFE\n        STATE : 4 RUNNING\n";
        assert_eq!(matching_service_names(dump, &["vpn"]), vec!["VPNService"]);
        assert!(matching_service_names(dump, &["happservice"]).is_empty());
    }
}
