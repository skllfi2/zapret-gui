//! Single-instance guard for the Windows GUI.
//!
//! Two copies of the app competing for the one machine-wide zapret service
//! (install/stop/start, binary swaps, strategy tests that stop/start winws2) is
//! the worst failure mode this tool has — so a second launch must not start a
//! second GUI. A named, session-local mutex is held for the lifetime of the
//! primary process; a second launch finds it already owned, brings the running
//! window to the front (best effort), and exits.
//!
//! Placement matters: [`acquire`] is called *after*
//! [`crate::install::run_cli_if_asked`], which exits the process internally for
//! every installer/uninstaller CLI action (`--install-windows`, `--uninstall`,
//! the `RNWINSETUP_V1` overlay). So the self-update handoff — a fresh
//! `zapret-gui.exe --install-windows` spawned by an owned copy — never reaches
//! this guard and is never blocked by it, even while the copy it replaces still
//! holds the mutex (that copy exits before the installer swaps the root).

/// Try to become the sole running instance.
///
/// Returns `true` when this process is the primary instance — the mutex is then
/// held until the process exits (the OS closes the handle), so the guard needs
/// no explicit release. Returns `false` when another instance is already
/// running; the caller should exit without building a second GUI. Off Windows
/// this always returns `true` (no guard).
pub fn acquire() -> bool {
    #[cfg(windows)]
    {
        windows::acquire()
    }
    #[cfg(not(windows))]
    {
        true
    }
}

/// Bring an already-running instance's window to the front so the user sees
/// something happened instead of a silent no-op. Best effort: a missing window
/// or a focus the OS refuses is ignored.
pub fn focus_existing() {
    #[cfg(windows)]
    windows::focus_existing();
}

#[cfg(windows)]
mod windows {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows::Win32::System::Threading::CreateMutexW;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    /// Session-local mutex name. A per-user app (installed under
    /// `%LOCALAPPDATA%\Programs`), so two different user *sessions* may each run
    /// one instance — they never share a desktop or a service-control flow. A
    /// plain (unprefixed) name lives in the session namespace and needs no
    /// admin right to create, unlike a `Global\` mutex.
    const MUTEX_NAME: &str = "ZapretGUI_SingleInstance";

    /// The Win32 window title, matched by [`focus_existing`]. Must equal
    /// `APP_NAME` in `main.rs`.
    const WINDOW_TITLE: &str = "Zapret GUI";

    /// Null-terminated UTF-16 for a `PCWSTR` parameter. The returned buffer must
    /// outlive the call, so callers keep it in scope across the FFI call.
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn acquire() -> bool {
        let name_w = wide(MUTEX_NAME);
        let name = PCWSTR(name_w.as_ptr());
        // SAFETY: `name` points at a live null-terminated UTF-16 buffer for the
        // duration of the call; `false` means "do not take initial ownership"
        // (we only probe). CreateMutexW returns Ok for both "created" and
        // "already existed" — GetLastError() distinguishes them. The handle is
        // forgotten (never closed) so the mutex stays owned until the process
        // exits, which is exactly the guard's lifetime semantics.
        unsafe {
            match CreateMutexW(None, false, name) {
                // windows-rs's HANDLE is `Copy` with no drop-close, so simply not
                // closing it keeps the mutex owned until the process exits (the OS
                // closes the handle then) — exactly the guard's lifetime. No
                // explicit release is needed (and `mem::forget` on a Copy is a
                // no-op).
                Ok(_) => {
                    if GetLastError() == ERROR_ALREADY_EXISTS {
                        return false;
                    }
                    true
                }
                // Could not create the mutex (e.g. access denied): fail open and
                // run the GUI rather than brick the app over a guard we cannot
                // even test.
                Err(_) => true,
            }
        }
    }

    pub fn focus_existing() {
        let class = PCWSTR(std::ptr::null()); // NULL class = search every class
        let title_w = wide(WINDOW_TITLE);
        let title = PCWSTR(title_w.as_ptr());
        // SAFETY: both pointers are live for the call. A NULL result (no such
        // window) yields Ok(default HWND); ShowWindow/SetForegroundWindow on it
        // simply return false, which we ignore — best effort by design.
        unsafe {
            if let Ok(hwnd) = FindWindowW(class, title) {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
            }
        }
    }
}