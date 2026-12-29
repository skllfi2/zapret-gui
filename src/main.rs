use zapret_gui::app::{AppState, Section};
use rune::{AppSpec, App, Cx, El, ColorScheme, Titlebar, Tx, col};
use rune::tok;
use anomaly_rune_ui::{Paint, DensityProfile, ToastOverlay};
use zapret_gui::ui::views;

/// Application version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Application name
pub const APP_NAME: &str = "Zapret GUI";
/// Intended window content size in logical points.
pub const WINDOW_SIZE: (f32, f32) = (900.0, 650.0);

/// Global shortcut handler (Ctrl+Alt+T): toggle light/dark theme.
/// Must be a plain `fn` (no captures) per `App::global_shortcut` signature.
fn global_toggle_theme(s: &mut AppState, tx: &mut Tx) {
    let next = !s.dark.unwrap_or(true);
    s.dark = Some(next);
    // Persist like the in-settings switch does, so Ctrl+Alt+T survives a restart
    // instead of snapping back to the saved theme.
    s.save_settings();
    tx.set_color_scheme(if next { ColorScheme::Dark } else { ColorScheme::Light });
    tx.instant();
}

fn main() {
    // Windows installer/uninstaller dispatch (setup.exe overlay, --install-windows,
    // --uninstall) before any GUI or storage initialization; normal launches
    // return immediately (see src/install.rs).
    zapret_gui::install::run_cli_if_asked();

    // Single-instance guard: a second launch focuses the running window and
    // exits instead of competing for the machine-wide zapret service (install /
    // stop / start, binary swaps, strategy tests that stop/start winws2). Placed
    // AFTER run_cli_if_asked — which exits internally for every installer /
    // uninstaller CLI action — so the self-update handoff (`--install-windows`)
    // is never blocked by the guard, even while the copy it replaces still holds
    // the mutex.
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

    // Create app with borderless window option
    let spec = AppSpec::<AppState> {
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::new(APP_NAME, WINDOW_SIZE, AppState::new, view)
    };

    // Windows: no native titlebar — Rune draws its own frame with caption buttons
    // (minimize/maximize/close) over the trailing edge of the titlebar band, like
    // Electron's titleBarOverlay. borderless(true) ignores the titlebar, so it is gone.
    // centered(): open in the middle of the work area (taskbar excluded) instead
    // of wherever the window manager drops a new window.
    let app = App::new(spec)
        .color_scheme(ColorScheme::Dark)
        .global_shortcut("ctrl+alt+t", global_toggle_theme)
        .titlebar(Titlebar::new(views::TITLEBAR_H))
        .centered();

    app.run();
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let p = Paint::from_cx(cx, s.dark, DensityProfile::Utility);
    let dark = s.dark.unwrap_or(cx.system_dark());
    let t = tok::theme(dark);

    // Titlebar band in OpenCode Desktop's style (44pt, bg_deep, WindowTitlebar):
    // Rune draws the caption buttons over its trailing edge; from_insets reserves
    // room for them and the band's height follows the declared titlebar. The
    // sidebar-collapse toggle lives in it (OpenCode's Windows row keeps it there),
    // and so do the admin rights (shield mark / UAC button, trailing slot).
    let band = views::build_titlebar_band(p, cx.chrome_insets(), s.sidebar.open, s.is_admin);

    // The overlay layer is created first: the Settings shell pushes its
    // pickers' floating listboxes into it (the fakes section's Pickers), and
    // the modal/palette/toasts mount alongside it below.
    let mut layer: Vec<El> = Vec::new();

    // Settings shell under the band: the slot grows into the remaining height and
    // carries the mask over the shell's own floating sidebar toggle — that control
    // moved to the titlebar, and the pinned anomaly-rune-ui can't suppress it via API.
    let shell = views::build_settings_shell(s, p, t, &mut layer);
    let shell_slot = col().key("shell-slot").w_full().grow(1.0).min_h(0.0)
        .child(shell)
        .child(views::build_sidebar_toggle_mask(s, p));

    let window = col().key("window-root").w_full().h_full().child(band).child(shell_slot);

    // Mount overlay layer (modal + palette + toasts) above the window
    views::mount_update_modal(s, p, &mut layer);
    views::mount_list_editor_modal(s, p, &mut layer);
    views::mount_command_palette(s, p, &mut layer);
    ToastOverlay::new(&s.toasts, |s: &mut AppState| &mut s.toasts)
        .on_action(|_s: &mut AppState, _toast_id, _action_id, _tx| {
            // toast auto-dismisses after action
        })
        .mount(p, cx, &mut layer);

    rune_kit::root(window, layer)
}
