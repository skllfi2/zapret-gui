mod app;
mod config;
mod diagnostics;
mod tray;
mod ui;
mod zapret;

use app::AppState;
use rune::{AppSpec, App, Cx, El, col, row, text, WindowOptions};
use rune::tok::{self, type_};
use anomaly_rune_ui::{Paint, DensityProfile};
use ui::views;
use tray::TrayIcon;

/// Application version
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Application name
pub const APP_NAME: &str = "Zapret GUI";

fn main() {
    env_logger::init();

    // Initialize tray icon
    let mut tray = TrayIcon::new().ok();
    if let Some(ref mut t) = tray {
        if let Err(e) = t.show() {
            eprintln!("Failed to show tray icon: {}", e);
        }
    }

    // Create app with borderless window option
    let spec = AppSpec::<AppState> {
        ..AppSpec::new(APP_NAME, (900.0, 650.0), AppState::new, view)
    };
    
    let app = App::new(spec)
        .window_options(WindowOptions::default().borderless(true));
    
    app.run();
    
    // Cleanup tray icon on exit
    if let Some(mut t) = tray {
        t.hide();
    }
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = Some(true);
    let p = Paint::from_cx(cx, dark, DensityProfile::Utility);
    let t = tok::theme(dark.unwrap_or(false));

    // Build titlebar
    let titlebar = views::build_titlebar(s, p, t);

    // Build sidebar
    let sidebar = views::build_sidebar(s, t, dark.unwrap_or(false));

    // Build content area based on active section
    let content = match s.active_section {
        app::Section::Service => views::build_service_section(s, p, t),
        app::Section::Strategies => views::build_strategies_section(s, p, t),
        app::Section::Settings => views::build_settings_section(s, p, t),
        app::Section::Diagnostics => views::build_diagnostics_section(s, p, t),
        app::Section::Logs => views::build_logs_section(s, p, t),
        app::Section::About => views::build_about_section(s, p, t),
    };

    // Status bar at the bottom
    let status_bar = row()
        .key("status-bar")
        .w_full()
        .h(24.0)
        .fill(t.card)
        .px(16.0)
        .center_y()
        .gap(16.0)
        .child(
            text(s.status_summary())
                .font(type_::BODY)
                .color(t.text_secondary)
        )
        .child(
            col().grow(1.0)
        )
        .child(
            text(format!("Записей в логах: {}", s.logs.len()))
                .font(type_::BODY)
                .color(t.text_secondary)
        );

    // Main layout: titlebar + (sidebar + content) + status bar
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(titlebar)
        .child(
            row()
                .grow(1.0)
                .child(sidebar)
                .child(
                    col()
                        .grow(1.0)
                        .px(20.0)
                        .py(20.0)
                        .gap(16.0)
                        .child(content)
                )
        )
        .child(status_bar)
}
