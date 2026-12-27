use zapret_gui::app::{AppState, Section};
use rune::{AppSpec, App, Cx, El, WindowOptions, ColorScheme, Tx};
use rune::tok;
use anomaly_rune_ui::{Paint, DensityProfile, ToastOverlay};
use zapret_gui::ui::views;
use zapret_gui::tray::TrayIcon;

/// Application version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Application name
pub const APP_NAME: &str = "Zapret GUI";

/// Global shortcut handler (Ctrl+Alt+T): toggle light/dark theme.
/// Must be a plain `fn` (no captures) per `App::global_shortcut` signature.
fn global_toggle_theme(s: &mut AppState, tx: &mut Tx) {
    let next = !s.dark.unwrap_or(true);
    s.dark = Some(next);
    tx.set_color_scheme(if next { ColorScheme::Dark } else { ColorScheme::Light });
    tx.instant();
}

fn main() {
    env_logger::init();

    // Initialize tray icon
    let mut tray = TrayIcon::new().ok();
    if let Some(ref mut t) = tray {
        if let Err(e) = t.show() {
            eprintln!("Failed to show tray icon: {}", e);
        }
    }

    // Per-frame poll: expire toasts + tick confirm-button state
    fn poll(s: &mut AppState, now: f64, tx: &mut Tx) -> bool {
        let mut changed = false;
        if s.toasts.tick(now, tx) {
            changed = true;
        }
        if s.remove_state.tick(now) {
            changed = true;
        }
        changed
    }

    // Keyboard shortcuts: Ctrl+1..6 switch sections, Ctrl+R refresh, Escape clears error
    fn on_key(s: &mut AppState, ev: &rune::KeyEvent, tx: &mut Tx) -> bool {
        use rune::Key;
        // Ctrl+<digit> section switching
        let digit_section = if ev.is_command('1') { Some(Section::Service) }
            else if ev.is_command('2') { Some(Section::Strategies) }
            else if ev.is_command('3') { Some(Section::Settings) }
            else if ev.is_command('4') { Some(Section::Diagnostics) }
            else if ev.is_command('5') { Some(Section::Logs) }
            else if ev.is_command('6') { Some(Section::About) }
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
        ..AppSpec::new(APP_NAME, (900.0, 650.0), AppState::new, view)
    };

    let app = App::new(spec)
        .color_scheme(ColorScheme::Dark)
        .global_shortcut("ctrl+alt+t", global_toggle_theme)
        .window_options(WindowOptions::default().borderless(true));

    app.run();

    // Cleanup tray icon on exit
    if let Some(mut t) = tray {
        t.hide();
    }
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let p = Paint::from_cx(cx, s.dark, DensityProfile::Utility);
    let dark = s.dark.unwrap_or(cx.system_dark());
    let t = tok::theme(dark);

    // Settings shell: resizable/collapsible sidebar (nav + status + appearance)
    // + pane header (title) + body (active section content)
    let window = views::build_settings_shell(s, p, t);

    // Mount overlay layer (modal + palette + toasts) above the window
    let mut layer: Vec<El> = Vec::new();
    views::mount_update_modal(s, p, &mut layer);
    views::mount_command_palette(s, p, &mut layer);
    ToastOverlay::new(&s.toasts, |s: &mut AppState| &mut s.toasts)
        .on_action(|_s: &mut AppState, _toast_id, _action_id, _tx| {
            // toast auto-dismisses after action
        })
        .mount(p, cx, &mut layer);

    rune_kit::root(window, layer)
}
