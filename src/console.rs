//! Console output decoding — one entry point for every tool the app runs.
//!
//! Windows console tools (`ipconfig`, `sc`, `reg`, `ping`, the strategy .bat
//! files, …) write their redirected stdout in the console's OEM code page —
//! CP866 on Russian Windows — so their raw bytes are usually NOT valid UTF-8.
//! `String::from_utf8_lossy` turned every Cyrillic character into U+FFFD
//! (the replacement diamonds the diagnostics page used to show). Decode order:
//! UTF-8 first (modern tools, `chcp 65001` environments), then the system OEM
//! code page via Win32 `MultiByteToWideChar`, then lossy as the last resort.
//!
//! The same module carries [`run_hidden`] — the one way the app runs a console
//! tool: no console window, decoded output, and `sc.exe`'s exit-code lie caught
//! (a "[SC] … FAILED …" verdict in the output counts as failure even when the
//! exit code says otherwise).

/// CREATE_NO_WINDOW: the fix/diagnostic commands must not flash console windows.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Run a console tool to completion with no window, decoding its output.
/// `Err` carries the tool's own text (access denied, service-not-found, …) for
/// the caller's toast; `Ok` the trimmed stdout.
pub fn run_hidden(program: &str, args: &[&str]) -> Result<String, String> {
    use std::process::Command;
    #[cfg(windows)]
    use std::os::windows::process::CommandExt;

    let mut cmd = Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let output = cmd
        .args(args)
        .output()
        .map_err(|e| format!("Не удалось запустить {}: {}", program, e))?;
    let stdout = decode_output(&output.stdout);
    let stderr = decode_output(&output.stderr);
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

/// Decode raw stdout/stderr bytes from a console tool into displayable text.
pub fn decode_output(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    // Fast path: already valid UTF-8 — identical to the old lossy decode, so
    // ASCII/UTF-8 output behaves exactly as before on every system.
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    #[cfg(windows)]
    {
        oem_decode(bytes).unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
    }
    #[cfg(not(windows))]
    {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

/// Decode bytes with the system's OEM code page (CP866 on Russian Windows).
/// One UTF-16 unit per input byte always fits for single-byte code pages — and
/// double-byte pages need even fewer units per byte — so a `bytes.len()`-sized
/// buffer takes the whole conversion in one pass; the return is the number of
/// units written, 0 meaning failure.
#[cfg(windows)]
fn oem_decode(bytes: &[u8]) -> Option<String> {
    use windows::Win32::Globalization::{
        GetOEMCP, MultiByteToWideChar, MULTI_BYTE_TO_WIDE_CHAR_FLAGS,
    };
    unsafe {
        let mut buf: Vec<u16> = vec![0; bytes.len()];
        let written = MultiByteToWideChar(
            GetOEMCP(),
            MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0),
            bytes,
            Some(buf.as_mut_slice()),
        );
        if written <= 0 {
            return None;
        }
        buf.truncate(written as usize);
        Some(String::from_utf16_lossy(&buf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_input_is_empty() {
        assert_eq!(decode_output(b""), "");
    }

    #[test]
    fn utf8_passes_through_unchanged() {
        // The fast path: valid UTF-8 (including Cyrillic) must come back
        // byte-identical, whatever the system code page.
        assert_eq!(decode_output("проверка ✓ 123".as_bytes()), "проверка ✓ 123");
    }

    #[cfg(windows)]
    #[test]
    fn cp866_bytes_never_degrade_to_replacement_chars() {
        // "сту" in CP866 (с=0xE1, т=0xE2, у=0xE3). Invalid UTF-8 overall, so it
        // takes the OEM path; on a Russian system (OEM CP 866) it must decode to
        // exactly "сту", and nowhere may U+FFFD appear.
        let decoded = decode_output(&[0xE1u8, 0xE2, 0xE3]);
        assert!(!decoded.is_empty());
        assert!(!decoded.contains('\u{FFFD}'));
        if unsafe { windows::Win32::Globalization::GetOEMCP() } == 866 {
            assert_eq!(decoded, "сту");
        }
    }
}