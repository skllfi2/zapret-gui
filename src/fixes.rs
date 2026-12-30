//! One-click quick fixes for diagnostics findings.
//!
//! Every fix belongs to a diagnostics check; the results list shows a «Быстрое
//! исправление» button on problem rows, and a confirmation modal spells out
//! exactly what will run (commands, side effects, admin requirement) before
//! anything executes. Fixes are strictly user-initiated — the diagnostics stay
//! read-only on their own.
//!
//! Checks whose fix is not a command (move the app off a Cyrillic/OneDrive path,
//! configure DoH, refresh the binaries) have no fix here — their advice text
//! already says what to do by hand.

use std::process::Command;

/// CREATE_NO_WINDOW flag for suppressing console windows on Windows
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Import CommandExt trait for creation_flags method on Windows
#[cfg(windows)]
use std::os::windows::process::CommandExt;

/// A one-click fix for a diagnostics check.
#[derive(Debug, Clone)]
pub struct QuickFix {
    /// The check this fix belongs to (passed to [`apply`]).
    pub check: String,
    /// Short modal title — what the fix does ("Включить TCP timestamps").
    pub title: &'static str,
    /// Exactly what will happen — shown in the confirmation modal.
    pub explanation: &'static str,
    /// Whether the commands need elevation (the modal warns when the app is
    /// not elevated).
    pub needs_admin: bool,
}

/// The quick fix available for a check, if one exists.
pub fn available(check: &str) -> Option<QuickFix> {
    let (title, explanation, needs_admin) = match check {
        "TCP Timestamps" => (
            "Включить TCP timestamps",
            "Будет выполнена команда:\n  netsh interface tcp set global timestamps=enabled\n\nВключает TCP timestamps глобально — улучшает работу за некоторыми сетями и NAT. Требуются права администратора.",
            true,
        ),
        "Base Filtering Engine" => (
            "Запустить службу BFE",
            "Будет выполнена команда:\n  sc start BFE\n\nЗапускает службу Base Filtering Engine — она нужна для работы WinDivert/zapret. Требуются права администратора.",
            true,
        ),
        "Proxy" => (
            "Отключить системный прокси",
            "В реестре (HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings) будет выставлено:\n  ProxyEnable = 0\n\nСистемный прокси отключится. Если он нужен — включите его обратно в параметрах Windows (Сеть → Прокси). Права администратора не нужны.",
            false,
        ),
        "Adguard" => (
            "Завершить процесс Adguard",
            "Будет выполнена команда:\n  taskkill /F /IM AdguardSvc.exe\n\nЗавершает процесс службы Adguard. Adguard может поднять его сам — тогда добавьте zapret в исключения Adguard. Требуются права администратора.",
            true,
        ),
        "Killer Services" => (
            "Отключить службы Killer",
            "В системе будут найдены службы Killer и для каждой выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужбы будут отключены (не удалены) — включить обратно можно через services.msc. Требуются права администратора.",
            true,
        ),
        "Intel Connectivity" => (
            "Отключить службу Intel Connectivity",
            "В системе будет найдена служба Intel Connectivity Network Service и для неё выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужба будет отключена (не удалена) — включить обратно можно через services.msc. Требуются права администратора.",
            true,
        ),
        "Check Point" => (
            "Отключить службы Check Point",
            "В системе будут найдены службы Check Point (TracSrvWrapper, EPWD) и для каждой выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужбы будут отключены (не удалены). Для полного удаления переустановите/удалите Check Point. Требуются права администратора.",
            true,
        ),
        "SmartByte" => (
            "Отключить службу SmartByte",
            "В системе будет найдена служба SmartByte и для неё выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужба будет отключена (не удалена) — включить обратно можно через services.msc. Требуются права администратора.",
            true,
        ),
        "VPN Services" => (
            "Остановить VPN-службы",
            "В системе будут найдены VPN-службы и для каждой выполнено:\n  sc stop <служба>\n\nАктивные VPN-подключения будут разорваны. Службы не отключаются — запустить их снова можно вручную при необходимости. Требуются права администратора.",
            true,
        ),
        "WinDivert Conflict" => (
            "Освободить WinDivert",
            "Будут выполнены команды:\n  net stop WinDivert\n  sc delete WinDivert\n\nОстанавливает и удаляет службу WinDivert, которую занимает другой обход — zapret поставит свой драйвер при следующем запуске. Требуются права администратора.",
            true,
        ),
        "Conflicting Bypasses" => (
            "Удалить конфликтующие службы обходов",
            "Будут найдены службы GoodbyeDPI, discordfix_zapret, winws1, winws2 и для каждой выполнено:\n  net stop <служба>\n  sc delete <служба>\n\nСлужбы будут удалены из системы (вернуть их можно только переустановкой соответствующих программ). Требуются права администратора.",
            true,
        ),
        "Hosts File" => (
            "Закомментировать записи YouTube в hosts",
            "В файле hosts (C:\\Windows\\System32\\drivers\\etc\\hosts) строки с youtube.com или youtu.be будут закомментированы (символом # в начале).\n\nОстальные записи сохраняются; комментированные строки можно вернуть, убрав #. Требуются права администратора.",
            true,
        ),
        _ => return None,
    };
    Some(QuickFix {
        check: check.to_string(),
        title,
        explanation,
        needs_admin,
    })
}

/// Apply the fix for a check. Returns a human-readable result description for
/// the success toast; errors carry the command's own output (access denied,
/// service-not-found, …) for the failure toast.
pub fn apply(check: &str) -> Result<String, String> {
    match check {
        "TCP Timestamps" => {
            run("netsh", &["interface", "tcp", "set", "global", "timestamps=enabled"])?;
            Ok("TCP timestamps включены".to_string())
        }
        "Base Filtering Engine" => {
            run("sc", &["start", "BFE"])?;
            Ok("Служба BFE запущена".to_string())
        }
        "Proxy" => {
            run(
                "reg",
                &[
                    "add",
                    r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
                    "/v",
                    "ProxyEnable",
                    "/t",
                    "REG_DWORD",
                    "/d",
                    "0",
                    "/f",
                ],
            )?;
            Ok("Системный прокси отключён (ProxyEnable=0)".to_string())
        }
        "Adguard" => match run("taskkill", &["/F", "/IM", "AdguardSvc.exe"]) {
            Ok(_) => Ok("Процесс Adguard завершён".to_string()),
            // The process is already gone: taskkill's "not found" verdict is a
            // success for our purposes.
            Err(e) if e.to_lowercase().contains("not found") => {
                Ok("Процесс Adguard не запущен".to_string())
            }
            Err(e) => Err(e),
        },
        "Killer Services" => disable_matching(&["killer"], "Killer", false),
        // The check matches blocks containing ALL three words — the fix must
        // select the same service, so it matches all too (any would catch
        // unrelated "...connectivity..." services).
        "Intel Connectivity" => disable_matching(&["intel", "connectivity", "network"], "Intel Connectivity", true),
        "Check Point" => disable_matching(&["tracsrvwrapper", "epwd"], "Check Point", false),
        "SmartByte" => disable_matching(&["smartbyte"], "SmartByte", false),
        "VPN Services" => stop_matching(&["vpn", "happservice"], "VPN"),
        "WinDivert Conflict" => {
            // An already-stopped service is fine — only the delete matters.
            let _ = run("net", &["stop", "WinDivert"]);
            run("sc", &["delete", "WinDivert"])?;
            Ok("Служба WinDivert остановлена и удалена".to_string())
        }
        "Conflicting Bypasses" => {
            let mut done = Vec::new();
            for svc in ["GoodbyeDPI", "discordfix_zapret", "winws1", "winws2"] {
                if service_exists(svc) {
                    let _ = run("net", &["stop", svc]);
                    run("sc", &["delete", svc])?;
                    done.push(svc.to_string());
                }
            }
            if done.is_empty() {
                return Err("Конфликтующие службы не найдены — удалять нечего".to_string());
            }
            Ok(format!("Удалены службы: {}", done.join(", ")))
        }
        "Hosts File" => fix_hosts(),
        other => Err(format!("Для проверки «{}» быстрого исправления нет", other)),
    }
}

/// Stop + disable every service whose `sc query` block matches the needles
/// (`all`: every needle must appear in the block, else any one of them).
fn disable_matching(needles: &[&str], label: &str, all: bool) -> Result<String, String> {
    let dump = all_services();
    let names = service_names_for(&dump, needles, all);
    if names.is_empty() {
        return Err(format!("Службы {} не найдены — отключать нечего", label));
    }
    let mut failed = Vec::new();
    for name in &names {
        let _ = run("sc", &["stop", name]); // already stopped is fine
        if let Err(e) = run("sc", &["config", name, "start=", "disabled"]) {
            failed.push(format!("{}: {}", name, e));
        }
    }
    if !failed.is_empty() {
        return Err(failed.join("; "));
    }
    Ok(format!("Службы остановлены и отключены: {}", names.join(", ")))
}

/// Stop every service whose `sc query` block matches any needle (VPN: the user
/// may want the services back, so they are NOT disabled).
fn stop_matching(needles: &[&str], label: &str) -> Result<String, String> {
    let dump = all_services();
    let names = service_names_for(&dump, needles, false);
    if names.is_empty() {
        return Err(format!("{}-службы не найдены — останавливать нечего", label));
    }
    let mut stopped = Vec::new();
    let mut failed = Vec::new();
    for name in &names {
        match run("sc", &["stop", name]) {
            Ok(_) => stopped.push(name.clone()),
            Err(e) => failed.push(format!("{}: {}", name, e)),
        }
    }
    if stopped.is_empty() {
        return Err(if failed.is_empty() {
            format!("Не удалось остановить {}-службы", label)
        } else {
            failed.join("; ")
        });
    }
    let mut msg = format!("Остановлены {}: {}", label, stopped.join(", "));
    if !failed.is_empty() {
        msg.push_str("; не остановлены — ");
        msg.push_str(&failed.join("; "));
    }
    Ok(msg)
}

/// Comment out the active youtube.com/youtu.be lines in the hosts file. Other
/// entries are preserved verbatim; commented lines are restored by removing #.
fn fix_hosts() -> Result<String, String> {
    let hosts_path = std::env::var("SystemRoot")
        .map(|sr| std::path::Path::new(&sr).join(r"System32\drivers\etc\hosts"))
        .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts"));
    let content = std::fs::read_to_string(&hosts_path)
        .map_err(|e| format!("Не удалось прочитать hosts: {}", e))?;
    let mut out = Vec::new();
    let mut commented = 0usize;
    for line in content.lines() {
        let lower = line.to_lowercase();
        let active = !line.trim().is_empty()
            && !line.trim_start().starts_with('#')
            && (lower.contains("youtube.com") || lower.contains("youtu.be"));
        if active {
            out.push(format!("# {}", line));
            commented += 1;
        } else {
            out.push(line.to_string());
        }
    }
    if commented == 0 {
        return Err("Активных записей youtube.com/youtu.be в hosts нет — исправлять нечего".to_string());
    }
    std::fs::write(&hosts_path, format!("{}\r\n", out.join("\r\n")))
        .map_err(|e| format!("Не удалось записать hosts (нужны права администратора?): {}", e))?;
    Ok(format!("Закомментировано строк в hosts: {}", commented))
}

fn all_services() -> String {
    run("sc", &["query"]).unwrap_or_default()
}

fn service_exists(name: &str) -> bool {
    run("sc", &["query", name]).is_ok()
}

/// Service names from an `sc query` dump whose block (SERVICE_NAME line plus
/// everything up to the next SERVICE_NAME) contains all/any of the needles.
/// `sc stop/config/delete` need the SERVICE_NAME value, not the display name —
/// hence block parsing instead of line matching.
fn service_names_for(dump: &str, needles: &[&str], all: bool) -> Vec<String> {
    let mut names = Vec::new();
    let mut name: Option<String> = None;
    let mut block = String::new();
    for line in dump.lines() {
        if let Some(rest) = line.trim_start().strip_prefix("SERVICE_NAME:") {
            if let Some(prev) = name.take() {
                if block_matches(&block, needles, all) {
                    names.push(prev);
                }
            }
            name = Some(rest.trim().to_string());
            block.clear();
        }
        if name.is_some() {
            block.push_str(line);
            block.push('\n');
        }
    }
    if let Some(last) = name {
        if block_matches(&block, needles, all) {
            names.push(last);
        }
    }
    names
}

fn block_matches(block: &str, needles: &[&str], all: bool) -> bool {
    let lower = block.to_lowercase();
    if all {
        needles.iter().all(|n| lower.contains(&n.to_lowercase()))
    } else {
        needles.iter().any(|n| lower.contains(&n.to_lowercase()))
    }
}

/// Run a command, decoding its output through the console decoder (the OEM code
/// page on Russian Windows). `sc.exe` is famously unreliable with exit codes —
/// a "[SC] … FAILED …" verdict in the output counts as failure even when the
/// exit code says otherwise.
fn run(program: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd
        .args(args)
        .output()
        .map_err(|e| format!("Не удалось запустить {}: {}", program, e))?;
    let stdout = crate::console::decode_output(&output.stdout);
    let stderr = crate::console::decode_output(&output.stderr);
    let failed = !output.status.success()
        || stdout.contains("FAILED")
        || stderr.contains("FAILED");
    if failed {
        let text = if !stdout.trim().is_empty() { stdout } else { stderr };
        let text = text.trim();
        return Err(if text.is_empty() {
            format!("{} завершился с ошибкой", program)
        } else {
            text.to_string()
        });
    }
    Ok(stdout.trim().to_string())
}