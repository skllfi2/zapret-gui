use zapret_gui::app::{AppState, Section, RESOLVED_DARK};
use zapret_gui::config::{ThemeMode, UserSettings};
use rune::{AppSpec, App, Cx, El, ColorScheme, Titlebar, Tx, col};
use rune::tok;
use anomaly_rune_ui::{Paint, DensityProfile, ToastOverlay};
use zapret_gui::ui::views;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
#[cfg(target_os = "windows")]
use rune::WindowOptions;
#[cfg(windows)]
use std::time::Duration;

/// Application version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Application name
pub const APP_NAME: &str = "Zapret GUI";

/// The last live window size (`w_bits << 32 | h_bits`), written by `view` every
/// frame and read by [`save_window_size`] on close — the close hook gets no
/// `Cx`, so the size travels through this static. Zero until the first frame.
static WINDOW_SIZE_BITS: AtomicU64 = AtomicU64::new(0);

/// Whether the window was maximized in the last frame. A maximized window's
/// size is the screen, not a preference: saving it makes every launch open
/// fullscreen with the caption button reading "Maximize" (not "Restore"), so
/// the window feels unresizable. `view` records the flag; [`save_window_size`]
/// skips the save while it is set, keeping the last NORMAL size.
static WINDOW_MAXIMIZED: AtomicBool = AtomicBool::new(false);

/// Persist the window size on close: the user may have stretched the window,
/// and the next launch restores it (the AppSpec size below). `view` stores the
/// live size into [`WINDOW_SIZE_BITS`] every frame. A maximized window keeps
/// the previous normal size instead — see [`WINDOW_MAXIMIZED`].
fn save_window_size(s: &mut AppState, _tx: &mut Tx) {
    if WINDOW_MAXIMIZED.load(Ordering::Relaxed) {
        return;
    }
    let bits = WINDOW_SIZE_BITS.load(Ordering::Relaxed);
    if bits == 0 {
        return;
    }
    let w = f32::from_bits((bits >> 32) as u32);
    let h = f32::from_bits(bits as u32);
    // Sanity bounds — a degenerate report (minimized window, odd DPI) must not
    // overwrite a good persisted size.
    if (320.0..=4096.0).contains(&w) && (240.0..=4096.0).contains(&h) {
        s.settings.window_width = w;
        s.settings.window_height = h;
        s.save_settings();
    }
}

/// Global shortcut handler (Ctrl+Alt+T): toggle the theme to the opposite of
/// what's on screen. System materializes as an explicit Light/Dark — the
/// shortcut pins, it does not cycle back to System. Must be a plain `fn` (no
/// captures) per `App::global_shortcut` signature.
fn global_toggle_theme(s: &mut AppState, tx: &mut Tx) {
    let next = if RESOLVED_DARK.load(Ordering::Relaxed) {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    s.theme_mode = next;
    // Persist like the in-settings switch does, so Ctrl+Alt+T survives a restart
    // instead of snapping back to the saved theme.
    s.save_settings();
    tx.set_color_scheme(s.color_scheme());
    tx.instant();
}

fn main() {
    // Windows installer/uninstaller dispatch (setup.exe overlay, --install-windows,
    // --uninstall) before any GUI or storage initialization; normal launches
    // return immediately (see src/install.rs).
    zapret_gui::install::run_cli_if_asked();

    // Warm the OS-info cache off the main thread: the About page and the test
    // runner read the OnceLock, so the reg query subprocess never blocks the
    // startup path (it used to run inside AppState::new).
    std::thread::spawn(zapret_gui::app::warm_os_info_cache);

    // `--apply-update` supervisor handoff: the staged update swap + relaunch.
    // Runs BEFORE the single-instance mutex so an update-initiated relaunch is
    // never blocked by a running instance, and before any GUI/storage init; on a
    // normal app launch it returns immediately without touching the filesystem
    // or the registry (see src/install.rs for the win-install half).
    #[cfg(windows)]
    {
        let exe_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_default();
        let exe_dir_for_product = exe_dir.clone();
        rune_update::apply::run_if_asked_with(
            rune_update::apply::ApplyHostConfig::new(move || {
                // Data dir for apply receipts / quiet state; the supervisor
                // stages the swap under the install root tracked by install.json.
                zapret_gui::install::data_dir()
            })
            .with_windows(move || {
                rune_update::windows::supervisor::SupervisorConfig {
                    companion_dll: None,
                    product: Some(zapret_gui::updater_service::product_spec(
                        &exe_dir_for_product,
                    )),
                    registry_base: None,
                    ..Default::default()
                }
            }),
        );
    }

    // Single-instance guard: a second launch focuses the running window and
    // exits instead of competing for the machine-wide zapret service (install /
    // stop / start, binary swaps, strategy tests that stop/start winws2). Placed
    // AFTER run_cli_if_asked and run_if_asked_with — both exit internally for
    // every installer / uninstaller / apply-update CLI action — so the self-
    // update handoff is never blocked by the guard, even while the copy it
    // replaces still holds the mutex.
    if !zapret_gui::single_instance::acquire() {
        zapret_gui::single_instance::focus_existing();
        return;
    }

    // Establish DPI awareness BEFORE winit/tao query the monitor scale. tao's
    // EventLoop::new asks for PER_MONITOR_AWARE_V2, but its monitor scale query
    // (GetDpiForMonitor via shcore) is incompatible with V2 contexts: it fails and
    // winit falls back to scale 1.0, so the window opened at physical 900x650 on a
    // 130% display instead of 1170x845 (logical 692x500 for the shell's layout —
    // below the 800pt compact-nav breakpoint, and everything rendered too small).
    // Setting PER_MONITOR_AWARE (V1) here keeps GetDpiForMonitor working; tao's own
    // become_dpi_aware() then no-ops (awareness cannot be re-set) and the window is
    // created at the correct physical size with the runtime scale matching.
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::UI::HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE, SetProcessDpiAwarenessContext,
        };
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
    }

    env_logger::init();

    // Per-frame poll: expire toasts + tick confirm-button state + drain the
    // strategy-test worker's progress events + the startup auto-update check
    // (launch once, then drain its result) — all non-blocking
    fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if s.toasts.tick(now, tx) {
            changed = true;
        }
        if s.remove_state.tick(now) {
            changed = true;
        }
        if s.drain_test_events() {
            changed = true;
        }
        s.tick_auto_update();
        if s.drain_binary_update(tx) {
            changed = true;
        }
        if s.drain_program_update(tx) {
            changed = true;
        }
        // Apply paths (#1): the heavy download/verify/extract runs on a worker
        // thread; these drains settle the service restart + state (and toast the
        // outcome) on the main thread, so the UI never freezes mid-apply.
        if s.drain_binary_apply(tx) {
            changed = true;
        }
        if s.drain_program_apply(tx) {
            changed = true;
        }
        // Drain the rune-update self-update service (toasts, handoff quit).
        #[cfg(windows)]
        {
            if zapret_gui::updater_ui::poll_frame(s, now, tx) {
                changed = true;
            }
        }
        changed
    }

    // Keyboard shortcuts: Ctrl+1..6 switch sections, Ctrl+R refresh, Escape clears error
    fn on_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        use rune::Key;
        // Ctrl+<digit> switches sections in sidebar order: Service, Strategies,
        // Diagnostics, Settings, About. (Ctrl+3 and Ctrl+5 used to both hit
        // Settings — a leftover from the journal moving there.)
        let digit_section = if ev.is_command('1') { Some(Section::Service) }
            else if ev.is_command('2') { Some(Section::Strategies) }
            else if ev.is_command('3') { Some(Section::Diagnostics) }
            else if ev.is_command('4') { Some(Section::Settings) }
            else if ev.is_command('5') { Some(Section::About) }
            else { None };
        if let Some(section) = digit_section {
            s.active_section = section;
            s.save_settings();
            tx.instant();
            return true;
        }
        // Ctrl+R refresh statuses
        if ev.is_command('r') {
            s.refresh_statuses();
            tx.instant();
            return true;
        }
        // Ctrl+K toggle command palette
        if ev.is_command('k') {
            s.palette.toggle();
            tx.instant();
            return true;
        }
        // Escape clears error
        if ev.key == Key::Escape && s.last_error.is_some() {
            s.clear_error();
            tx.instant();
            return true;
        }
        false
    }

    // Create app with borderless window option.
    // Window size: restore what the user last left the window at (they may have
    // stretched it; `save_window_size` persists it on close). UserSettings::load
    // falls back to the 900×650 default for a missing/corrupt file; the clamps
    // keep a bad persisted value from opening an unusable window.
    let persisted = UserSettings::load(&UserSettings::default_path());
    let window_size = (
        persisted.window_width.clamp(420.0, 3840.0),
        persisted.window_height.clamp(300.0, 2160.0),
    );
    let mut spec = AppSpec::<AppState> {
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, window_size, AppState::new, view)
    };
    // Self-update service lifecycle: start with the app's Waker, drain worker
    // messages every frame (Windows only). `setup` reads `s.app_handle`, which
    // `.init()` below stores after `AppState::new()` constructs the state.
    #[cfg(windows)]
    {
        spec.setup = Some(zapret_gui::updater_ui::setup);
    }

    // Windows: no native titlebar — Rune draws its own frame with caption buttons
    // (minimize/maximize/close) over the trailing edge of the titlebar band, like
    // Electron's titleBarOverlay. borderless(true) ignores the titlebar, so it is gone.
    // centered(): open in the middle of the work area (taskbar excluded) instead
    // of wherever the window manager drops a new window.
    // The initial scheme follows the persisted appearance mode: System hands
    // the decision to the OS — Rune then follows theme changes live.
    let initial_scheme = match persisted.theme_mode_or_legacy() {
        ThemeMode::System => ColorScheme::System,
        ThemeMode::Light => ColorScheme::Light,
        ThemeMode::Dark => ColorScheme::Dark,
    };
    // The app icon, always present: build.rs embeds assets/zapret-gui.ico into the
    // exe (Explorer, shortcuts, and the window-icon fallback), and this sets the
    // window icon directly — taskbar, Alt-Tab and Rune's titlebar — so the icon is
    // there even where resource embedding was unavailable. Windows wants PNG/JPEG,
    // best square 256 px+: this is the 256×256 PNG entry of the .ico, kept as a
    // sibling asset. A failure here is a warning, never a crash — the exe resource
    // still applies.
    if let Err(e) = rune::set_app_icon(include_bytes!("../assets/zapret-gui.png")) {
        eprintln!("app icon not set: {e}");
    }

    let mut app = App::new(spec)
        .color_scheme(initial_scheme)
        .global_shortcut("ctrl+alt+t", global_toggle_theme)
        .titlebar(Titlebar::new(views::TITLEBAR_H))
        .on_close(save_window_size)
        .centered();
    // Windows «Windows 11 Style» (Fluent / Mica): the window is created transparent
    // from the start so toggling the style in Settings never recreates the HWND —
    // flipping the flag is a pure DWM attribute change (`Tx::set_window_backdrop`)
    // plus a palette swap in the view, both instant. With the style off the view
    // paints the standard opaque theme over the transparent surface, so the window
    // looks exactly like a plain opaque one. Rune owns the whole platform half:
    // the DirectComposition swap chain, `DWMWA_SYSTEMBACKDROP_TYPE`, the dark-mode
    // tint sync and the opaque fallback on systems that cannot draw the material.
    // The backdrop itself comes from the shared `win11::requested_backdrop` so the
    // startup request and the Settings hot-toggle can never drift apart.
    #[cfg(target_os = "windows")]
    {
        app = app.window_options(WindowOptions::default().transparent(true));
        if persisted.win11_style {
            app = app.window_backdrop(zapret_gui::win11::requested_backdrop(true));
        }
    }

    // Capture the AppHandle before the event loop blocks and store it in state
    // so the updater service (setup hook) can route quit consent through
    // `request_quit_then(QuitReason::Update)`. `.init()` replaces the state
    // constructor — we still run `AppState::new()` inside it.
    let handle = app.handle();
    let app = app.init(move || {
        let mut state = AppState::new();
        #[cfg(windows)]
        {
            state.app_handle = Some(handle.clone());
        }
        state
    });

    // Passive install-on-quit: before the process exits, spawn the
    // `--apply-update` helper so a staged update swaps the install root.
    #[cfg(windows)]
    let app = app.on_quit_cleanup(Duration::from_secs(15), zapret_gui::updater_ui::quit_cleanup);

    app.run();
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    // Resolved dark state: System follows the OS (the runtime keeps
    // `system_dark` current and requests a redraw when it changes), Light/Dark
    // are pinned. The cache feeds the theme toggles that get no Cx.
    let dark = s.resolved_dark(cx.system_dark());
    // «Windows 11 Style»: the Fluent «layer on Mica» palettes apply only while the
    // OS actually activated the backdrop — Windows 11 build 22621+, hardware GPU,
    // transparent DirectComposition surface. Every other case (the flag off,
    // Windows 10, WARP, a refused attribute) keeps the standard opaque theme, the
    // safe fallback: `cx.window_backdrop()` never flips optimistically, it reports
    // what DWM accepted.
    #[cfg(target_os = "windows")]
    let win11 = s.win11_style && cx.window_backdrop().is_active();
    #[cfg(not(target_os = "windows"))]
    let win11 = false;
    let p = if win11 {
        zapret_gui::win11::paint(dark, cx)
    } else {
        Paint::from_cx(cx, Some(dark), DensityProfile::Utility)
    };
    let t = if win11 {
        zapret_gui::win11::theme(dark)
    } else {
        tok::theme(dark)
    };
    RESOLVED_DARK.store(dark, Ordering::Relaxed);

    // Live window size: feeds the adaptive box heights (the sections with
    // fixed-height list/display boxes clamp against it, so they grow with a
    // stretched window) and is remembered for save_window_size on close.
    let win = cx.window_size();
    WINDOW_SIZE_BITS.store(
        ((win.0.to_bits() as u64) << 32) | win.1.to_bits() as u64,
        Ordering::Relaxed,
    );
    // Maximized state: while the window is maximized its size IS the screen —
    // save_window_size skips the write so the last NORMAL size survives.
    WINDOW_MAXIMIZED.store(cx.is_maximized(), Ordering::Relaxed);

    // Titlebar band in OpenCode Desktop's style (44pt, bg_deep, WindowTitlebar):
    // Rune draws the caption buttons over its trailing edge; from_insets reserves
    // room for them and the band's height follows the declared titlebar. The
    // sidebar-collapse toggle lives in it (OpenCode's Windows row keeps it there),
    // and so do the admin rights (shield mark / UAC button, trailing slot).
    let band = views::build_titlebar_band(p, cx.chrome_insets(), s.sidebar.open, s.is_admin, win11);

    // The overlay layer is created first: the Settings shell pushes its
    // pickers' floating listboxes into it (the fakes section's Pickers), and
    // the modal/palette/toasts mount alongside it below.
    let mut layer: Vec<El> = Vec::new();

    // Settings shell under the band: the slot grows into the remaining height and
    // carries the mask over the shell's own floating sidebar toggle — that control
    // moved to the titlebar, and the pinned anomaly-rune-ui can't suppress it via API.
    let shell = views::build_settings_shell(s, p, t, &mut layer, win);
    let shell_slot = col().key("shell-slot").w_full().grow(1.0).min_h(0.0)
        .child(shell)
        .child(views::build_sidebar_toggle_mask(s, p, win11));

    let window = col().key("window-root").w_full().h_full().child(band).child(shell_slot);

    // Mount overlay layer (modal + palette + toasts) above the window
    views::mount_update_modal(s, p, &mut layer);
    views::mount_list_editor_modal(s, p, &mut layer);
    views::mount_strategy_picker_modal(s, p, &mut layer, win);
    views::mount_quick_fix_modal(s, p, &mut layer);
    views::mount_doh_modal(s, p, &mut layer);
    views::mount_command_palette(s, p, &mut layer);
    ToastOverlay::new(&s.toasts, |s: &mut AppState| &mut s.toasts)
        .on_action(|_s: &mut AppState, _toast_id, _action_id, _tx| {
            // toast auto-dismisses after action
        })
        .mount(p, cx, &mut layer);

    rune_kit::root(window, layer)
}
