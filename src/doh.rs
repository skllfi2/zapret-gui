//! System-wide DNS-over-HTTPS (DoH) control for Windows 11.
//!
//! The diagnostics check (service.bat:551-563) only WARNS when no interface has
//! DoH enabled (DohFlags > 0 under
//! `HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters`).
//! This module turns that warning into a one-click fix in both directions:
//!
//! * [`enable`] registers the provider's DoH templates (`netsh dns add
//!   encryption`), points the active physical interfaces at the provider's DNS
//!   (`Set-DnsClientServerAddress` — without this Windows never queries the
//!   provider's IPs, so DoH would stay inert), sets the per-interface
//!   `DohFlags=1` the netsh/cmdlets are famously missing (the helgeklein /
//!   NextDNS recipe — without the flag the Settings UI still shows "not
//!   encrypted"), and flushes the DNS cache.
//! * [`disable`] deletes every `DohInterfaceSettings\Doh[6]` key with
//!   DohFlags > 0 and unregisters the templates. The interface DNS assignment
//!   is left untouched (documented in the confirmation modal).
//!
//! Everything needs elevation; the confirmation modal warns when the app is not
//! running as admin. The parsing helpers are pure functions over captured
//! command output so the logic is unit-testable without touching the system.

use std::net::IpAddr;

/// A DoH provider the user can enable: its resolver IPs and DoH template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provider {
    pub name: &'static str,
    pub template: &'static str,
    pub v4: [&'static str; 2],
    pub v6: [&'static str; 2],
}

/// The provider catalog (order = Settings segmented control order).
pub const PROVIDERS: [Provider; 4] = [
    Provider {
        name: "Cloudflare",
        template: "https://cloudflare-dns.com/dns-query",
        v4: ["1.1.1.1", "1.0.0.1"],
        v6: ["2606:4700:4700::1111", "2606:4700:4700::1001"],
    },
    Provider {
        name: "Quad9",
        template: "https://dns.quad9.net/dns-query",
        v4: ["9.9.9.9", "149.112.112.112"],
        v6: ["2620:fe::fe", "2620:fe::9"],
    },
    Provider {
        name: "Google",
        template: "https://dns.google/dns-query",
        v4: ["8.8.8.8", "8.8.4.4"],
        v6: ["2001:4860:4860::8888", "2001:4860:4860::8844"],
    },
    Provider {
        name: "AdGuard",
        template: "https://dns.adguard.com/dns-query",
        v4: ["94.140.14.14", "94.140.15.15"],
        v6: ["2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"],
    },
];

/// Labels for the Settings segmented control, in [`PROVIDERS`] order.
pub const LABELS: [&str; 4] = ["Cloudflare", "Quad9", "Google", "AdGuard"];

/// One DoH-enabled server found under an interface's DohInterfaceSettings.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DohEntry {
    /// The interface GUID folder name, braces included (`{2919A696-…}`).
    pub guid: String,
    /// `Doh` (IPv4) or `Doh6` (IPv6).
    pub family: String,
    /// The resolver IP the flags belong to.
    pub ip: String,
    /// The DohFlags value (> 0 = encryption enabled for this server).
    pub flags: u64,
}

impl DohEntry {
    /// The registry key whose deletion turns this entry's DoH off.
    fn key_path(&self) -> String {
        format!(
            r"HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters\{}\DohInterfaceSettings\{}\{}",
            self.guid, self.family, self.ip
        )
    }
}

/// Which catalog provider (if any) the enabled DoH servers belong to — the
/// auto-detection behind the Settings status line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Detected {
    /// Nothing is enabled.
    #[default]
    None,
    /// The enabled servers include a catalog provider's addresses; the
    /// provider with the most matches wins (a mixed setup still names its
    /// dominant provider).
    Ours(&'static Provider),
    /// DoH is enabled, but none of the servers belong to the catalog.
    Other,
}

/// Match enabled server IPs against the catalog (pure; unit-tested).
pub fn detect_provider(servers: &[String]) -> Detected {
    if servers.is_empty() {
        return Detected::None;
    }
    let mut best: Option<(usize, &'static Provider)> = None;
    for provider in PROVIDERS.iter() {
        let mut hits = 0usize;
        for ip in provider.v4.iter().chain(provider.v6.iter()) {
            if servers.iter().any(|s| s == ip) {
                hits += 1;
            }
        }
        if hits > 0 && best.map(|(b, _)| hits > b).unwrap_or(true) {
            best = Some((hits, provider));
        }
    }
    match best {
        Some((_, provider)) => Detected::Ours(provider),
        None => Detected::Other,
    }
}

/// Current system DoH state — the same signal the diagnostics check reads.
#[derive(Debug, Clone, Default)]
pub struct Status {
    /// True when at least one interface has DohFlags > 0.
    pub enabled: bool,
    /// The enabled resolver IPs (unique, for the status line).
    pub servers: Vec<String>,
    /// Which catalog provider the enabled servers belong to (auto-detection).
    pub provider: Detected,
}

/// Scan `InterfaceSpecificParameters` for DohFlags values (read-only).
pub fn status() -> Status {
    let out = crate::console::run_hidden(
        "reg",
        &[
            "query",
            r"HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters",
            "/s",
        ],
    )
    .unwrap_or_default();
    status_from_reg_dump(&out)
}

/// Parse a `reg query … /s` dump into DoH entries (pure; unit-tested).
pub fn status_from_reg_dump(dump: &str) -> Status {
    let entries = doh_entries_from_reg_dump(dump);
    let mut servers: Vec<String> = Vec::new();
    let mut enabled = false;
    for e in &entries {
        if e.flags > 0 {
            enabled = true;
            if !servers.iter().any(|s| *s == e.ip) {
                servers.push(e.ip.clone());
            }
        }
    }
    let provider = detect_provider(&servers);
    Status { enabled, servers, provider }
}

/// All DohFlags values under DohInterfaceSettings (any value, for inspection).
pub fn doh_entries_from_reg_dump(dump: &str) -> Vec<DohEntry> {
    let mut entries = Vec::new();
    let mut current_key = String::new();
    for line in dump.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // Key lines start at column 0 with the hive; value lines are indented.
        if !line.starts_with(char::is_whitespace)
            && trimmed.to_ascii_uppercase().starts_with("HKEY")
        {
            current_key = trimmed.to_string();
            continue;
        }
        let mut tokens = trimmed.split_whitespace();
        let (Some(name), Some(value)) = (tokens.next(), tokens.last()) else {
            continue;
        };
        if !name.eq_ignore_ascii_case("DohFlags") {
            continue;
        }
        // reg prints hex with a 0x prefix; tolerate plain decimal too.
        let value = value
            .strip_prefix("0x")
            .or_else(|| value.strip_prefix("0X"))
            .and_then(|v| u64::from_str_radix(v, 16).ok())
            .or_else(|| value.parse::<u64>().ok())
            .unwrap_or(0);
        if let Some((guid, family, ip)) = parse_doh_key(&current_key) {
            entries.push(DohEntry {
                guid,
                family,
                ip,
                flags: value,
            });
        }
    }
    entries
}

/// Strict GUID shape for registry folder names: `{8-4-4-4-12}` hex. GUIDs come
/// from system output (reg dumps, Get-NetAdapter), but they compose registry
/// key paths — including deletion — so the shape is validated before trust
/// (defence in depth against a malformed or spoofed dump).
fn is_guid(s: &str) -> bool {
    let Some(inner) = s.strip_prefix('{').and_then(|r| r.strip_suffix('}')) else {
        return false;
    };
    let groups: Vec<&str> = inner.split('-').collect();
    if groups.len() != 5 {
        return false;
    }
    let widths = [8usize, 4, 4, 4, 12];
    groups
        .iter()
        .zip(widths)
        .all(|(g, w)| g.len() == w && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// Split an `InterfaceSpecificParameters\{guid}[\DohInterfaceSettings\Doh[6]<ip>]`
/// key path into its parts; None when the key is not a DoH server key.
fn parse_doh_key(key: &str) -> Option<(String, String, String)> {
    let marker = r"InterfaceSpecificParameters\";
    let (_, rest) = key.rsplit_once(marker)?;
    let segs: Vec<&str> = rest.split('\\').collect();
    // segs: [guid] | [guid, DohInterfaceSettings] | [guid, DohInterfaceSettings, Doh|Doh6, ip]
    if segs.len() < 4 {
        return None;
    }
    if !segs[1].eq_ignore_ascii_case("DohInterfaceSettings") {
        return None;
    }
    let family = segs[2].to_string();
    if !family.eq_ignore_ascii_case("Doh") && !family.eq_ignore_ascii_case("Doh6") {
        return None;
    }
    // GUID shape + IP parseability: the parts compose the registry key path
    // that gets deleted, so they are validated before use.
    if !is_guid(segs[0]) || segs[3].parse::<IpAddr>().is_err() {
        return None;
    }
    Some((
        segs[0].to_string(),
        family,
        segs[3].to_string(),
    ))
}

/// An active physical network interface (from Get-NetAdapter).
struct NetInterface {
    name: String,
    /// Braced GUID, exactly as the registry folder names it — shape-validated.
    guid: String,
    /// InterfaceIndex as a number: it is interpolated into the PowerShell DNS
    /// command, so only an integer can ever reach that string.
    index: u32,
}

/// Pure parse of `Get-NetAdapter` output lines (`name|guid|index`). Only rows
/// with a strict GUID shape and a numeric index are kept: both fields end up
/// inside registry key paths and the PowerShell command, so the system output
/// is validated by shape before trust.
fn parse_interface_lines(out: &str) -> Vec<NetInterface> {
    let mut ifaces = Vec::new();
    for line in out.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('|').collect();
        if parts.len() != 3 || !is_guid(parts[1]) {
            continue;
        }
        if let Ok(index) = parts[2].parse::<u32>() {
            ifaces.push(NetInterface {
                name: parts[0].to_string(),
                guid: parts[1].to_string(),
                index,
            });
        }
    }
    ifaces
}

/// The active physical interfaces (Wi-Fi/Ethernet, Status=Up) with their
/// registry GUIDs and indexes — the targets for the DNS server swap and the
/// DohFlags writes.
fn active_interfaces() -> Result<Vec<NetInterface>, String> {
    let out = crate::console::run_hidden(
        "powershell",
        &[
            "-NoProfile",
            "-Command",
            "Get-NetAdapter -Physical | Where-Object Status -eq 'Up' | ForEach-Object { '{0}|{1}|{2}' -f $_.Name, $_.InterfaceGuid, $_.InterfaceIndex }",
        ],
    )?;
    let ifaces = parse_interface_lines(&out);
    if ifaces.is_empty() {
        return Err("Активных физических интерфейсов не найдено — подключите сеть и повторите".to_string());
    }
    Ok(ifaces)
}

/// Whether `netsh dns show encryption` already lists `ip` with `template`
/// (blocks are delimited by lines carrying an IP token; locale-independent —
/// only the IP and the template URL are matched, never the Russian/English
/// labels).
fn template_registered(show_output: &str, ip: &str, template: &str) -> bool {
    encryption_blocks(show_output)
        .into_iter()
        .any(|(block_ip, block)| block_ip == ip && block.contains(template))
}

/// Split `netsh dns show encryption` output into (ip, block-text) pairs.
fn encryption_blocks(output: &str) -> Vec<(String, String)> {
    let mut blocks: Vec<(String, String)> = Vec::new();
    for line in output.lines() {
        let ip = line
            .split_whitespace()
            .find_map(|t| t.parse::<IpAddr>().ok().map(|_| t.to_string()));
        match ip {
            Some(ip) => blocks.push((ip, String::new())),
            None => {
                if let Some(last) = blocks.last_mut() {
                    last.1.push_str(line);
                    last.1.push('\n');
                }
            }
        }
    }
    blocks
}

/// Enable DoH for `provider`. Returns a human-readable summary for the toast.
///
/// Steps (each reported on failure): register the provider's templates → swap
/// the interfaces' DNS servers to the provider → set DohFlags=1 per interface
/// → flush the DNS cache. A template that is ALREADY registered with the same
/// URL counts as success (built-in/duplicate `netsh add` verdicts vary).
pub fn enable(provider: &Provider) -> Result<String, String> {
    // 1. Templates: delete-then-add per IP, then VERIFY via `show encryption`
    //    (the delete may fail on built-ins and the add may then report a
    //    duplicate — the verification is the source of truth).
    let mut ips: Vec<&str> = provider.v4.iter().chain(provider.v6.iter()).copied().collect();
    ips.sort(); // stable order for the messages
    for ip in &ips {
        // Ignore the delete's verdict: "not registered" is fine.
        let _ = crate::console::run_hidden(
            "netsh",
            &["dns", "delete", "encryption", &format!("server={}", ip), "protocol=doh"],
        );
        let _ = crate::console::run_hidden(
            "netsh",
            &[
                "dns",
                "add",
                "encryption",
                &format!("server={}", ip),
                &format!("dohtemplate={}", provider.template),
                "autoupgrade=yes",
                "udpfallback=no",
            ],
        );
    }
    let show = crate::console::run_hidden("netsh", &["dns", "show", "encryption"]).unwrap_or_default();
    let mut missing = Vec::new();
    for ip in &ips {
        if !template_registered(&show, ip, provider.template) {
            missing.push(*ip);
        }
    }
    if !missing.is_empty() {
        return Err(format!(
            "Не удалось зарегистрировать DoH-шаблоны для {}: {}",
            provider.name,
            missing.join(", ")
        ));
    }

    // 2. Interfaces: DNS servers → the provider's addresses.
    let ifaces = active_interfaces()?;
    for iface in &ifaces {
        let mut addrs: Vec<String> = Vec::new();
        for ip in provider.v4.iter().chain(provider.v6.iter()) {
            addrs.push(format!("'{}'", ip));
        }
        let cmd = format!(
            "Set-DnsClientServerAddress -InterfaceIndex {} -ServerAddresses {}",
            iface.index,
            addrs.join(",")
        );
        crate::console::run_hidden("powershell", &["-NoProfile", "-Command", &cmd])
            .map_err(|e| format!("Интерфейс «{}»: {}", iface.name, e))?;
    }

    // 3. DohFlags=1 per interface — the flag netsh and the cmdlets never write.
    let mut failed = Vec::new();
    for iface in &ifaces {
        for ip in provider.v4.iter() {
            if let Err(e) = set_doh_flags(iface, "Doh", ip) {
                failed.push(format!("{} {} — {}", iface.name, ip, e));
            }
        }
        for ip in provider.v6.iter() {
            if let Err(e) = set_doh_flags(iface, "Doh6", ip) {
                failed.push(format!("{} {} — {}", iface.name, ip, e));
            }
        }
    }
    if !failed.is_empty() {
        return Err(format!("Не удалось выставить DohFlags: {}", failed.join("; ")));
    }

    // 4. Flush the cache so the change takes effect immediately.
    let _ = crate::console::run_hidden("ipconfig", &["/flushdns"]);

    Ok(format!(
        "DoH включён: {} — интерфейсов: {}, DNS-серверы заменены на {}",
        provider.name,
        ifaces.len(),
        provider.v4.join(", ")
    ))
}

/// Write `DohFlags = 1` (REG_QWORD) under the interface's DohInterfaceSettings
/// for one resolver IP. `reg add` creates the intermediate keys.
fn set_doh_flags(iface: &NetInterface, family: &str, ip: &str) -> Result<(), String> {
    let key = format!(
        r"HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters\{}\DohInterfaceSettings\{}\{}",
        iface.guid, family, ip
    );
    crate::console::run_hidden(
        "reg",
        &[
            "add",
            &key,
            "/v",
            "DohFlags",
            "/t",
            "REG_QWORD",
            "/d",
            "1",
            "/f",
        ],
    )
    .map(|_| ())
}

/// Disable DoH everywhere: delete every DohInterfaceSettings\Doh[6] key with
/// DohFlags > 0 and unregister the templates. The interface DNS assignment is
/// NOT touched (the modal says so). Returns a summary for the toast; an error
/// when nothing is enabled or nothing could be deleted (no elevation).
pub fn disable() -> Result<String, String> {
    match remove_all()? {
        Some(msg) => Ok(msg),
        None => Err("DoH не включён — отключать нечего".to_string()),
    }
}

/// Replace the current DoH configuration with `provider`: remove whatever is
/// enabled now (a third-party setup, another catalog provider, or nothing),
/// then run the full [`enable`] recipe for the selected one. A real failure
/// while removing (no elevation, …) aborts before the switch starts.
pub fn switch(provider: &Provider) -> Result<String, String> {
    remove_all()?;
    enable(provider)
}

/// Delete every enabled DoH key + its templates. `Ok(None)` = nothing was
/// enabled; `Ok(Some(summary))` = removed; `Err` = a real failure (access
/// denied — reporting success then would be a lie).
fn remove_all() -> Result<Option<String>, String> {
    let dump = crate::console::run_hidden(
        "reg",
        &[
            "query",
            r"HKLM\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters",
            "/s",
        ],
    )
    .unwrap_or_default();
    let entries = doh_entries_from_reg_dump(&dump);
    let active: Vec<&DohEntry> = entries.iter().filter(|e| e.flags > 0).collect();
    if active.is_empty() {
        return Ok(None);
    }

    let mut deleted = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let mut ips: Vec<String> = Vec::new();
    for e in &active {
        match crate::console::run_hidden("reg", &["delete", &e.key_path(), "/f"]) {
            Ok(_) => deleted += 1,
            Err(err) => failed.push(format!("{}: {}", e.ip, err)),
        }
        if !ips.iter().any(|s| *s == e.ip) {
            ips.push(e.ip.clone());
        }
    }
    // Not one key deleted means the deletes all failed — almost certainly no
    // elevation; reporting success would be a lie.
    if deleted == 0 {
        return Err(format!(
            "Не удалось удалить ключи DoH (нужны права администратора?): {}",
            failed.join("; ")
        ));
    }
    for ip in &ips {
        let _ = crate::console::run_hidden(
            "netsh",
            &["dns", "delete", "encryption", &format!("server={}", ip), "protocol=doh"],
        );
    }
    let _ = crate::console::run_hidden("ipconfig", &["/flushdns"]);

    let mut msg = format!(
        "DoH отключён: ключей удалено — {}, адресов — {}. DNS-серверы интерфейсов не менялись",
        deleted,
        ips.len()
    );
    if !failed.is_empty() {
        msg.push_str("; не удалены — ");
        msg.push_str(&failed.join("; "));
    }
    Ok(Some(msg))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_DUMP: &str = "\
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\DohInterfaceSettings
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\DohInterfaceSettings\\Doh
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\DohInterfaceSettings\\Doh\\149.112.112.112
    DohFlags    REG_QWORD    0x2
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\DohInterfaceSettings\\Doh\\9.9.9.9
    DohFlags    REG_QWORD    0x11
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\DohInterfaceSettings\\Doh6\\2620:fe::9
    DohFlags    REG_QWORD    0x0
HKEY_LOCAL_MACHINE\\System\\CurrentControlSet\\Services\\Dnscache\\InterfaceSpecificParameters\\{2919A696-252A-46C9-A07A-78DB17D41446}\\OtherSetting
    SomeValue    REG_DWORD    0x5
";

    #[test]
    fn parses_enabled_and_disabled_entries() {
        let status = status_from_reg_dump(SAMPLE_DUMP);
        assert!(status.enabled);
        assert_eq!(status.servers, vec!["149.112.112.112", "9.9.9.9"]);
        // The sample's servers are Quad9's — auto-detection must name it.
        match status.provider {
            Detected::Ours(p) => assert_eq!(p.name, "Quad9"),
            other => panic!("expected Quad9, got {:?}", other),
        }
    }

    #[test]
    fn guid_validation_accepts_only_the_strict_shape() {
        assert!(is_guid("{2919A696-252A-46C9-A07A-78DB17D41446}"));
        assert!(!is_guid("2919A696-252A-46C9-A07A-78DB17D41446")); // no braces
        assert!(!is_guid("{2919A696-252A-46C9-A07A-78DB17D41446}..\\..\\x")); // trailing junk
        assert!(!is_guid("{2919A696252A46C9A07A78DB17D41446}")); // no dashes
        assert!(!is_guid("{2919A696-252A-46C9-A07A-78DB17D4144Z}")); // non-hex
        assert!(!is_guid("{2919A696-252A-46C9-A07A-78DB17D41446")); // unclosed
        assert!(!is_guid(""));
    }

    #[test]
    fn interface_lines_are_guid_and_index_validated() {
        let out = "Ethernet|{2919A696-252A-46C9-A07A-78DB17D41446}|12\n\
                   Wi-Fi|{2919A696-252A-46C9-A07A-78DB17D41445}|7\n\
                   BadIndex|{2919A696-252A-46C9-A07A-78DB17D4144}|not-a-number\n\
                   BadGuid|{junk}|3\n\
                   Malformed|{2919A696-252A-46C9-A07A-78DB17D41445}\n";
        let ifaces = parse_interface_lines(out);
        assert_eq!(ifaces.len(), 2);
        assert_eq!(ifaces[0].name, "Ethernet");
        assert_eq!(ifaces[0].index, 12);
        assert_eq!(ifaces[1].index, 7);
    }

    #[test]
    fn doh_key_rejects_malformed_guid_and_ip() {
        let base = r"HKEY_LOCAL_MACHINE\System\CurrentControlSet\Services\Dnscache\InterfaceSpecificParameters";
        let good = format!(
            r"{base}\{{2919A696-252A-46C9-A07A-78DB17D41446}}\DohInterfaceSettings\Doh\9.9.9.9"
        );
        assert!(parse_doh_key(&good).is_some());
        // A guid segment carrying path junk must not reach the delete path.
        let evil_guid = format!(
            r"{base}\{{2919A696-252A-46C9-A07A-78DB17D41446}}....\DohInterfaceSettings\Doh\9.9.9.9"
        );
        assert!(parse_doh_key(&evil_guid).is_none());
        let bad_ip = format!(
            r"{base}\{{2919A696-252A-46C9-A07A-78DB17D41446}}\DohInterfaceSettings\Doh\not-an-ip"
        );
        assert!(parse_doh_key(&bad_ip).is_none());
    }

    #[test]
    fn detect_provider_names_the_catalog_match() {
        let quad9 = vec![
            "9.9.9.9".to_string(),
            "149.112.112.112".to_string(),
            "2620:fe::fe".to_string(),
        ];
        match detect_provider(&quad9) {
            Detected::Ours(p) => assert_eq!(p.name, "Quad9"),
            other => panic!("{:?}", other),
        }
        let adguard = vec!["94.140.14.14".to_string()];
        match detect_provider(&adguard) {
            Detected::Ours(p) => assert_eq!(p.name, "AdGuard"),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn detect_provider_most_hits_wins_ties_go_to_catalog_order() {
        // One Cloudflare hit + one Google hit: tie → the earlier catalog
        // entry (Cloudflare) wins deterministically.
        let mixed = vec!["1.1.1.1".to_string(), "8.8.8.8".to_string()];
        match detect_provider(&mixed) {
            Detected::Ours(p) => assert_eq!(p.name, "Cloudflare"),
            other => panic!("{:?}", other),
        }
        // Two Google hits beat one Cloudflare hit.
        let skewed = vec!["1.1.1.1".to_string(), "8.8.8.8".to_string(), "8.8.4.4".to_string()];
        match detect_provider(&skewed) {
            Detected::Ours(p) => assert_eq!(p.name, "Google"),
            other => panic!("{:?}", other),
        }
    }

    #[test]
    fn detect_provider_unknown_or_empty() {
        let unknown = vec!["192.168.1.1".to_string(), "2620:fe::99".to_string()];
        assert_eq!(detect_provider(&unknown), Detected::Other);
        assert_eq!(detect_provider(&[]), Detected::None);
    }

    #[test]
    fn zero_flags_count_as_disabled() {
        let dump = SAMPLE_DUMP.replace("0x11", "0x0").replace("0x2", "0x0");
        let status = status_from_reg_dump(&dump);
        assert!(!status.enabled);
        assert!(status.servers.is_empty());
    }

    #[test]
    fn non_doh_values_and_keys_are_ignored() {
        let entries = doh_entries_from_reg_dump(SAMPLE_DUMP);
        // 3 DohFlags lines, but the 0x0 one and the OtherSetting value don't
        // become enabled servers; the Doh6 entry is still parsed.
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].family, "Doh");
        assert_eq!(entries[0].ip, "149.112.112.112");
        assert_eq!(entries[0].flags, 0x2);
        assert_eq!(entries[2].family, "Doh6");
        assert_eq!(entries[2].ip, "2620:fe::9");
    }

    #[test]
    fn empty_dump_is_disabled() {
        let status = status_from_reg_dump("");
        assert!(!status.enabled);
    }

    #[test]
    fn template_registration_check_is_locale_independent() {
        let show = "\
Параметры шифрования для 9.9.9.9 
----------------------------------------------------------------------
Шаблон DNS по протоколу HTTPS     : https://dns.quad9.net/dns-query
Автоматическое обновление                : no

Encryption settings for 1.1.1.1
----------------------------------------------------------------------
DNS-over-HTTPS template          : https://cloudflare-dns.com/dns-query
";
        assert!(template_registered(show, "9.9.9.9", "https://dns.quad9.net/dns-query"));
        assert!(template_registered(show, "1.1.1.1", "https://cloudflare-dns.com/dns-query"));
        assert!(!template_registered(show, "1.1.1.1", "https://dns.quad9.net/dns-query"));
        assert!(!template_registered(show, "8.8.8.8", "https://dns.google/dns-query"));
    }

    #[test]
    fn doh_key_path_targets_the_server_key() {
        let e = DohEntry {
            guid: "{2919A696}".to_string(),
            family: "Doh".to_string(),
            ip: "1.1.1.1".to_string(),
            flags: 1,
        };
        assert!(e.key_path().ends_with(r"\DohInterfaceSettings\Doh\1.1.1.1"));
        assert!(e.key_path().starts_with(r"HKLM\System\CurrentControlSet"));
    }
}