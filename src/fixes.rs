//! One-click quick fixes for diagnostics findings.
//!
//! Every fix belongs to a diagnostics check; the results list shows a «Быстрое
//! исправление» button on problem rows, and a confirmation modal spells out
//! exactly what will run (commands, side effects, admin requirement) before
//! anything executes. Fixes are strictly user-initiated — the diagnostics stay
//! read-only on their own.
//!
//! Multi-service fixes (Killer, Intel, Check Point, SmartByte, VPN, Conflicting
//! Bypasses) act on a SELECTION: [`discovered_services`] enumerates what the
//! scan finds when the modal opens (all pre-checked) and [`apply_selection`]
//! acts only on the checked ones.
//!
//! Checks whose fix is not a command (move the app off a Cyrillic/OneDrive path,
//! refresh the binaries) have no fix here — their advice text already says what
//! to do by hand. DoH is the exception: it has a full two-way control in
//! [`crate::doh`] (Settings page + its own confirmation modal), not a fixes.rs
//! entry.

use crate::console::run_hidden as run;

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
    /// Whether this fix acts on a set of discovered services (the modal lists
    /// them as checkboxes). True for the six multi-service checks below.
    pub multi_service: bool,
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
            "Для отмеченных служб будет выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужбы будут отключены (не удалены) — включить обратно можно через services.msc. Отметьте нужные службы в списке ниже. Требуются права администратора.",
            true,
        ),
        "Intel Connectivity" => (
            "Отключить службу Intel Connectivity",
            "Для отмеченной службы будет выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужба будет отключена (не удалена) — включить обратно можно через services.msc. Требуются права администратора.",
            true,
        ),
        "Check Point" => (
            "Отключить службы Check Point",
            "Для отмеченных служб (TracSrvWrapper, EPWD) будет выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужбы будут отключены (не удалены). Для полного удаления переустановите/удалите Check Point. Отметьте нужные службы в списке ниже. Требуются права администратора.",
            true,
        ),
        "SmartByte" => (
            "Отключить службу SmartByte",
            "Для отмеченной службы будет выполнено:\n  sc stop <служба>\n  sc config <служба> start= disabled\n\nСлужба будет отключена (не удалена) — включить обратно можно через services.msc. Требуются права администратора.",
            true,
        ),
        "VPN Services" => (
            "Остановить VPN-службы",
            "Для отмеченных служб будет выполнено:\n  sc stop <служба>\n\nАктивные VPN-подключения будут разорваны. Службы не отключаются — запустить их снова можно вручную при необходимости. Отметьте нужные службы в списке ниже. Требуются права администратора.",
            true,
        ),
        "WinDivert Conflict" => (
            "Освободить WinDivert",
            "Будут выполнены команды:\n  net stop WinDivert\n  sc delete WinDivert\n\nОстанавливает и удаляет службу WinDivert, которую занимает другой обход — zapret поставит свой драйвер при следующем запуске. Требуются права администратора.",
            true,
        ),
        "Conflicting Bypasses" => (
            "Удалить конфликтующие службы обходов",
            "Для отмеченных служб (GoodbyeDPI, discordfix_zapret, winws1, winws2) будет выполнено:\n  net stop <служба>\n  sc delete <служба>\n\nСлужбы будут удалены из системы (вернуть их можно только переустановкой соответствующих программ). Отметьте нужные службы в списке ниже. Требуются права администратора.",
            true,
        ),
        "Hosts File" => (
            "Закомментировать записи YouTube в hosts",
            "В файле hosts (C:\\Windows\\System32\\drivers\\etc\\hosts) активные строки с youtube.com или youtu.be будут закомментированы (символом # в начале). Остальные записи и формат файла (кодировка, переносы строк) сохраняются байт в байт.\n\nПеред записью создаётся резервная копия hosts.bak, после записи содержимое проверяется; при сбое файл восстанавливается из копии. Комментированные строки можно вернуть, убрав #. Требуются права администратора.",
            true,
        ),
        _ => return None,
    };
    Some(QuickFix {
        check: check.to_string(),
        title,
        explanation,
        needs_admin,
        multi_service: is_multi_service(check),
    })
}

/// The checks that act on a set of discovered services (checkbox list in the
/// modal instead of a bare apply).
pub fn is_multi_service(check: &str) -> bool {
    matches!(
        check,
        "Killer Services"
            | "Intel Connectivity"
            | "Check Point"
            | "SmartByte"
            | "VPN Services"
            | "Conflicting Bypasses"
    )
}

/// The service names a multi-service fix would act on — the confirmation modal
/// lists them as checkboxes (all pre-checked) so the user can deselect. Empty
/// for single-command fixes: those act on one thing, nothing to choose.
pub fn discovered_services(check: &str) -> Vec<String> {
    match check {
        "Killer Services" => service_names_for(&all_services(), &["killer"], false),
        // The check matches blocks containing ALL three words — the fix must
        // select the same service, so it matches all too (any would catch
        // unrelated "...connectivity..." services).
        "Intel Connectivity" => service_names_for(&all_services(), &["intel", "connectivity", "network"], true),
        "Check Point" => service_names_for(&all_services(), &["tracsrvwrapper", "epwd"], false),
        "SmartByte" => service_names_for(&all_services(), &["smartbyte"], false),
        "VPN Services" => service_names_for(&all_services(), &["vpn", "happservice"], false),
        "Conflicting Bypasses" => {
            let mut found = Vec::new();
            for svc in ["GoodbyeDPI", "discordfix_zapret", "winws1", "winws2"] {
                if service_exists(svc) {
                    found.push(svc.to_string());
                }
            }
            found
        }
        _ => Vec::new(),
    }
}

/// Apply a fix. Multi-service fixes act on exactly `selected` (the modal's
/// checked services — an empty selection is an error, not "all"); single-command
/// fixes ignore the selection. Returns a human-readable result for the success
/// toast; errors carry the command's own output (access denied, …) for the
/// failure toast.
pub fn apply_selection(check: &str, selected: &[String]) -> Result<String, String> {
    match check {
        "Killer Services" => disable_selected(selected, "Killer"),
        "Intel Connectivity" => disable_selected(selected, "Intel Connectivity"),
        "Check Point" => disable_selected(selected, "Check Point"),
        "SmartByte" => disable_selected(selected, "SmartByte"),
        "VPN Services" => stop_selected(selected, "VPN"),
        "Conflicting Bypasses" => delete_selected(selected),
        _ => apply_single(check),
    }
}

/// Apply the fix for a check with its full discovered service set (the
/// no-modal path: CLI, tests, programmatic use).
pub fn apply(check: &str) -> Result<String, String> {
    apply_selection(check, &discovered_services(check))
}

/// The single-command fixes — everything that is not a service selection.
fn apply_single(check: &str) -> Result<String, String> {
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
        "WinDivert Conflict" => {
            // An already-stopped service is fine — only the delete matters.
            let _ = run("net", &["stop", "WinDivert"]);
            run("sc", &["delete", "WinDivert"])?;
            Ok("Служба WinDivert остановлена и удалена".to_string())
        }
        "Hosts File" => fix_hosts(),
        other => Err(format!("Для проверки «{}» быстрого исправления нет", other)),
    }
}

/// Stop + disable the SELECTED services (Killer/Intel/CheckPoint/SmartByte).
fn disable_selected(services: &[String], label: &str) -> Result<String, String> {
    if services.is_empty() {
        return Err(format!(
            "Службы {} не выбраны — отметьте нужные в списке",
            label
        ));
    }
    let mut failed = Vec::new();
    for name in services {
        let _ = run("sc", &["stop", name]); // already stopped is fine
        if let Err(e) = run("sc", &["config", name, "start=", "disabled"]) {
            failed.push(format!("{}: {}", name, e));
        }
    }
    if !failed.is_empty() {
        return Err(failed.join("; "));
    }
    Ok(format!(
        "Службы остановлены и отключены: {}",
        services.join(", ")
    ))
}

/// Stop only the SELECTED services (VPN: the user may want them back, so they
/// are NOT disabled).
fn stop_selected(services: &[String], label: &str) -> Result<String, String> {
    if services.is_empty() {
        return Err(format!(
            "{}-службы не выбраны — отметьте нужные в списке",
            label
        ));
    }
    let mut stopped = Vec::new();
    let mut failed = Vec::new();
    for name in services {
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

/// Delete the SELECTED bypass services (Conflicting Bypasses: stop + sc delete).
fn delete_selected(services: &[String]) -> Result<String, String> {
    if services.is_empty() {
        return Err("Службы не выбраны — отметьте нужные в списке".to_string());
    }
    let mut done = Vec::new();
    for svc in services {
        let _ = run("net", &["stop", svc]);
        run("sc", &["delete", svc])?;
        done.push(svc.clone());
    }
    Ok(format!("Удалены службы: {}", done.join(", ")))
}

/// Comment out the active youtube.com/youtu.be lines in the hosts file.
///
/// Safety chain — hosts is a system file and must never be corrupted:
///
/// * **byte-level processing**: the file is read as `Vec<u8>` and written back
///   with only a `# ` prefix inserted before matched lines — encoding
///   (UTF-8/ANSI/BOM), mixed LF/CRLF and a missing trailing newline survive
///   byte-for-byte. The old string-based version refused non-UTF-8 hosts
///   (ANSI Cyrillic comments are common) and normalised line endings.
/// * **token matching**: the same predicate as the diagnostics check
///   ([`crate::diagnostics::hosts_line_is_youtube`]) — exact or subdomain
///   domains, never substring: `notyoutube.com` and `youtube.com.evil.tld`
///   stay untouched.
/// * **backup → temp → atomic rename → verification**: `hosts.bak` is copied
///   before the write, the new content lands in `hosts.tmp` and replaces the
///   file through an atomic rename (Windows `MoveFileExW REPLACE_EXISTING` —
///   a crash mid-write can only lose the temp file), then the written file is
///   read back; if active youtube entries somehow remain, the backup is
///   restored and the failure is reported.
fn fix_hosts() -> Result<String, String> {
    fix_hosts_at(&hosts_path())
}

fn hosts_path() -> std::path::PathBuf {
    std::env::var("SystemRoot")
        .map(|sr| std::path::Path::new(&sr).join(r"System32\drivers\etc\hosts"))
        .unwrap_or_else(|_| std::path::PathBuf::from(r"C:\Windows\System32\drivers\etc\hosts"))
}

fn fix_hosts_at(hosts_path: &std::path::Path) -> Result<String, String> {
    let bytes = std::fs::read(hosts_path)
        .map_err(|e| format!("Не удалось прочитать hosts: {}", e))?;
    let (out, commented) = comment_youtube_lines(&bytes);
    if commented == 0 {
        return Err("Активных записей youtube.com/youtu.be в hosts нет — исправлять нечего".to_string());
    }
    let bak = hosts_path.with_extension("bak");
    let tmp = hosts_path.with_extension("tmp");
    std::fs::copy(hosts_path, &bak)
        .map_err(|e| format!("Не удалось создать резервную копию hosts ({}): {}", bak.display(), e))?;
    std::fs::write(&tmp, &out)
        .map_err(|e| format!("Не удалось записать временный файл ({}): {}", tmp.display(), e))?;
    if let Err(e) = std::fs::rename(&tmp, hosts_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Не удалось заменить hosts (нужны права администратора?): {}", e));
    }
    let verify = std::fs::read(hosts_path)
        .map_err(|e| format!("Не удалось прочитать hosts обратно: {}", e))?;
    let content = String::from_utf8_lossy(&verify);
    if crate::diagnostics::hosts_has_youtube_entries(&content) {
        let _ = std::fs::rename(&bak, hosts_path);
        return Err("Проверка hosts после записи не пройдена — файл восстановлен из резервной копии (hosts.bak)".to_string());
    }
    Ok(format!(
        "Закомментировано строк в hosts: {}. Резервная копия: {}",
        commented,
        bak.display()
    ))
}

/// Comment out the active youtube lines in `bytes`: the result differs from the
/// input ONLY by a `# ` prefix before each matched line. Line terminators, BOM,
/// non-UTF-8 bytes and a missing trailing newline are preserved exactly.
fn comment_youtube_lines(bytes: &[u8]) -> (Vec<u8>, usize) {
    let mut out: Vec<u8> = Vec::with_capacity(bytes.len() + 64);
    let mut commented = 0usize;
    let mut start = 0;
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'\n' {
            let (piece, was) = comment_youtube_line(&bytes[start..i]);
            commented += was as usize;
            out.extend_from_slice(&piece);
            out.push(b'\n');
            start = i + 1;
        }
    }
    if start < bytes.len() {
        // The trailing line without '\n' — kept without adding one.
        let (piece, was) = comment_youtube_line(&bytes[start..]);
        commented += was as usize;
        out.extend_from_slice(&piece);
    }
    (out, commented)
}

/// One hosts line: when it is an active youtube entry (token match on a lossy
/// decode — matching is read-only), a `# ` prefix is inserted. The `\r` before
/// `\n` stays at the line's end, so CRLF files stay CRLF.
fn comment_youtube_line(line: &[u8]) -> (Vec<u8>, bool) {
    let body = line.strip_suffix(b"\r").unwrap_or(line);
    let text = String::from_utf8_lossy(body);
    if crate::diagnostics::hosts_line_is_youtube(&text) {
        let mut v = Vec::with_capacity(line.len() + 2);
        v.extend_from_slice(b"# ");
        v.extend_from_slice(line);
        (v, true)
    } else {
        (line.to_vec(), false)
    }
}

fn all_services() -> String {
    run("sc", &["query"]).unwrap_or_default()
}

fn service_exists(name: &str) -> bool {
    run("sc", &["query", name]).is_ok()
}

/// The SERVICE_NAME label is LOCALIZED on Russian Windows ("Имя_службы:") —
/// sc.exe translates its own output. Block parsing must match both, or the
/// dump yields zero services on a Russian system (the needles themselves are
/// English words inside the service names, locale-independent).
const SERVICE_NAME_LABELS: [&str; 2] = ["SERVICE_NAME:", "Имя_службы:"];

/// Service names from an `sc query` dump whose block (SERVICE_NAME line plus
/// everything up to the next SERVICE_NAME) contains all/any of the needles.
/// `sc stop/config/delete` need the SERVICE_NAME value, not the display name —
/// hence block parsing instead of line matching.
fn service_names_for(dump: &str, needles: &[&str], all: bool) -> Vec<String> {
    let mut names = Vec::new();
    let mut name: Option<String> = None;
    let mut block = String::new();
    for line in dump.lines() {
        let trimmed = line.trim_start();
        let rest = SERVICE_NAME_LABELS
            .iter()
            .find_map(|label| trimmed.strip_prefix(label));
        if let Some(rest) = rest {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_youtube_lines_marks_only_active_domain_token_lines() {
        let src = b"# header\r\n0.0.0.0 youtube.com\r\n127.0.0.1 notyoutube.com\r\n127.0.0.1 youtube.com.evil.tld\r\n127.0.0.1 www.youtu.be\r\n2.2.2.2 # youtube.com\r\n1.1.1.1 ok.example\r\n";
        let (out, n) = comment_youtube_lines(src);
        assert_eq!(n, 2);
        let s = String::from_utf8_lossy(&out).into_owned();
        assert!(s.contains("# 0.0.0.0 youtube.com\r\n"));
        assert!(s.contains("# 127.0.0.1 www.youtu.be\r\n"));
        // Unrelated, lookalike and commented lines survive verbatim.
        assert!(s.contains("127.0.0.1 notyoutube.com\r\n"));
        assert!(s.contains("127.0.0.1 youtube.com.evil.tld\r\n"));
        assert!(s.contains("2.2.2.2 # youtube.com\r\n"));
        assert!(s.contains("1.1.1.1 ok.example\r\n"));
        assert!(s.starts_with("# header\r\n"));
    }

    #[test]
    fn comment_youtube_lines_preserves_bytes_encoding_and_newlines() {
        // BOM + ANSI (CP1251) bytes + mixed CRLF/LF endings + no trailing
        // newline: every byte survives except the inserted "# " prefixes.
        let src = b"\xEF\xBB\xBF# \xF3\xE5\xE3\r\n0.0.0.0 youtube.com\n1.1.1.1 x";
        let (out, n) = comment_youtube_lines(src);
        assert_eq!(n, 1);
        assert_eq!(
            out,
            b"\xEF\xBB\xBF# \xF3\xE5\xE3\r\n# 0.0.0.0 youtube.com\n1.1.1.1 x"
        );
    }

    #[test]
    fn comment_youtube_lines_no_matches_returns_input_unchanged() {
        let src = b"1.1.1.1 example.com\n";
        let (out, n) = comment_youtube_lines(src);
        assert_eq!(n, 0);
        assert_eq!(out, src);
    }

    #[test]
    fn fix_hosts_at_preserves_the_standard_hosts_content() {
        // The real Windows default hosts shape (Microsoft copyright header,
        // example comment lines, the localhost mappings) with a user's youtube
        // block appended: the fix must touch ONLY the youtube lines — the
        // standard part survives byte for byte.
        let dir = tempfile::tempdir().unwrap();
        let hosts = dir.path().join("hosts");
        let original = concat!(
            "# Copyright (c) 1993-2009 Microsoft Corp.\r\n",
            "#\r\n",
            "# This is a sample hosts file used by Microsoft TCP/IP for Windows.\r\n",
            "#\r\n",
            "# This file contains the mappings of IP addresses to host names. Each\r\n",
            "# entry should be kept on an individual line.\r\n",
            "#\r\n",
            "# For example:\r\n",
            "#\r\n",
            "#      102.54.94.97     rhino.acme.com          # source host\r\n",
            "#      38.25.63.10      x.com                   # my host\r\n",
            "#\r\n",
            "127.0.0.1       localhost\r\n",
            "::1             localhost\r\n",
            "\r\n",
            "0.0.0.0 youtube.com\r\n",
            "127.0.0.1 www.youtube.com\r\n",
            "0.0.0.0 youtu.be\r\n",
            "127.0.0.1 spotify.com\r\n",
        )
        .as_bytes();
        std::fs::write(&hosts, original).unwrap();

        let msg = fix_hosts_at(&hosts).unwrap();
        assert!(msg.contains('3'), "три youtube-строки: {msg}");

        let after = String::from_utf8_lossy(&std::fs::read(&hosts).unwrap()).into_owned();
        // The standard part is untouched, line for line…
        for standard in [
            "# Copyright (c) 1993-2009 Microsoft Corp.\r\n",
            "#      102.54.94.97     rhino.acme.com          # source host\r\n",
            "127.0.0.1       localhost\r\n",
            "::1             localhost\r\n",
        ] {
            assert!(after.contains(standard), "стандартная запись потеряна: {standard:?}");
        }
        // …the user's non-youtube entry survives too…
        assert!(after.contains("127.0.0.1 spotify.com\r\n"));
        // …and ONLY the youtube lines gained the "# " prefix.
        assert!(after.contains("# 0.0.0.0 youtube.com\r\n"));
        assert!(after.contains("# 127.0.0.1 www.youtube.com\r\n"));
        assert!(after.contains("# 0.0.0.0 youtu.be\r\n"));
        assert!(!after.contains("\r\n0.0.0.0 youtube.com\r\n"));
        // The whole file differs from the original by exactly the three prefixes.
        let expected = String::from_utf8_lossy(original)
            .replace("0.0.0.0 youtube.com\r\n", "# 0.0.0.0 youtube.com\r\n")
            .replace("127.0.0.1 www.youtube.com\r\n", "# 127.0.0.1 www.youtube.com\r\n")
            .replace("0.0.0.0 youtu.be\r\n", "# 0.0.0.0 youtu.be\r\n");
        assert_eq!(after, expected);
        // The backup is the original, byte for byte — full rollback.
        assert_eq!(std::fs::read(dir.path().join("hosts.bak")).unwrap(), original);
    }

    #[test]
    fn fix_hosts_at_backs_up_comments_and_verifies() {
        let dir = tempfile::tempdir().unwrap();
        let hosts = dir.path().join("hosts");
        let original = b"# h\r\n0.0.0.0 youtube.com\r\n1.1.1.1 keep.example\r\n";
        std::fs::write(&hosts, original).unwrap();

        let msg = fix_hosts_at(&hosts).unwrap();
        assert!(msg.contains("2") || msg.contains("1"));
        // The matched line is commented; everything else is byte-identical.
        assert_eq!(
            std::fs::read(&hosts).unwrap(),
            b"# h\r\n# 0.0.0.0 youtube.com\r\n1.1.1.1 keep.example\r\n"
        );
        // The backup holds the original; the temp file is gone.
        assert_eq!(std::fs::read(dir.path().join("hosts.bak")).unwrap(), original);
        assert!(!dir.path().join("hosts.tmp").exists());

        // A second run finds nothing active: error, file untouched.
        let err = fix_hosts_at(&hosts).unwrap_err();
        assert!(err.contains("нечего"));
        assert_eq!(
            std::fs::read(&hosts).unwrap(),
            b"# h\r\n# 0.0.0.0 youtube.com\r\n1.1.1.1 keep.example\r\n"
        );
    }

    const SC_QUERY_DUMP: &str = "SERVICE_NAME: BFE
        TYPE               : 20  WINNT_SHARE_MODE
        STATE              : 4  RUNNING
        DISPLAY_NAME       : Base Filtering Engine

SERVICE_NAME: KillerService
        TYPE               : 110  WINNT_SHARE_MODE
        STATE              : 1  STOPPED
        DISPLAY_NAME       : Killer Network Service

SERVICE_NAME:vpnhelper
        TYPE               : 20  WINNT_SHARE_MODE
        STATE              : 4  RUNNING
        DISPLAY_NAME       : VPN Helper

SERVICE_NAME: IntelConnect
        TYPE               : 110  WINNT_SHARE_MODE
        STATE              : 4  RUNNING
        DISPLAY_NAME       : Intel Connectivity Network Service
";

    #[test]
    fn any_needle_matches_one_word_blocks() {
        let names = service_names_for(SC_QUERY_DUMP, &["killer"], false);
        assert_eq!(names, vec!["KillerService"]);
    }

    #[test]
    fn all_needles_need_every_word_in_the_block() {
        let names = service_names_for(SC_QUERY_DUMP, &["intel", "connectivity", "network"], true);
        assert_eq!(names, vec!["IntelConnect"]);
        // "any" would ALSO catch the Killer block ("Killer Network Service"
        // contains "network") — exactly why the Intel fix matches all three.
        let any = service_names_for(SC_QUERY_DUMP, &["intel", "connectivity", "network"], false);
        assert_eq!(any, vec!["KillerService", "IntelConnect"]);
    }

    #[test]
    fn vpn_needles_match_name_or_display() {
        let names = service_names_for(SC_QUERY_DUMP, &["vpn", "happservice"], false);
        assert_eq!(names, vec!["vpnhelper"]);
    }

    /// Russian Windows localizes sc.exe's own labels ("Имя_службы:" instead of
    /// "SERVICE_NAME:") — the real dump that broke service discovery once.
    #[test]
    fn russian_localized_labels_parse() {
        const DUMP_RU: &str = "Имя_службы: AmneziaVPN-service
Выводимое_имя: AmneziaVPN-service
        Тип
               : 10  WIN32_OWN_PROCESS
        Состояние          : 4  RUNNING

Имя_службы: BFE
Выводимое_имя: Base Filtering Engine
";
        let names = service_names_for(DUMP_RU, &["vpn", "happservice"], false);
        assert_eq!(names, vec!["AmneziaVPN-service"]);
        // The BFE block must not leak into the VPN match.
        let names = service_names_for(DUMP_RU, &["bfe"], false);
        assert_eq!(names, vec!["BFE"]);
    }

    #[test]
    fn empty_selection_is_an_error_not_all() {
        let err = disable_selected(&[], "Killer").unwrap_err();
        assert!(err.contains("не выбраны"));
        let err = stop_selected(&[], "VPN").unwrap_err();
        assert!(err.contains("не выбраны"));
        let err = delete_selected(&[]).unwrap_err();
        assert!(err.contains("не выбраны"));
    }

    #[test]
    fn multi_service_flag_covers_exactly_the_six_checks() {
        for check in [
            "Killer Services",
            "Intel Connectivity",
            "Check Point",
            "SmartByte",
            "VPN Services",
            "Conflicting Bypasses",
        ] {
            assert!(is_multi_service(check), "{} must be multi-service", check);
            let fix = available(check).expect("fix exists");
            assert!(fix.multi_service);
        }
        for check in ["TCP Timestamps", "Proxy", "Hosts File", "WinDivert Conflict"] {
            assert!(!is_multi_service(check));
        }
        assert!(!is_multi_service("Secure DNS (DoH)"));
    }

    #[test]
    fn unknown_check_has_no_fix() {
        assert!(available("Nonexistent Check").is_none());
    }

    /// Debug aid (run with `cargo test -- --ignored --nocapture`): the real
    /// `sc query` dump through the real decoder and block parser.
    #[test]
    #[ignore]
    fn real_sc_query_pipeline() {
        let dump = all_services();
        println!("dump len: {}", dump.len());
        println!("dump head: {:?}", &dump.chars().take(300).collect::<String>());
        let vpn = service_names_for(&dump, &["vpn", "happservice"], false);
        println!("vpn names: {:?}", vpn);
        let killer = service_names_for(&dump, &["killer"], false);
        println!("killer names: {:?}", killer);
        assert!(!dump.is_empty(), "sc query returned nothing");
    }
}