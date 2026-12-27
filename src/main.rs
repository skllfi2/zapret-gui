mod app;
mod config;
mod diagnostics;
mod ui;
mod zapret;

use app::AppState;
use rune::{AppSpec, Cx, El};
use anomaly_rune_ui::{Paint, DensityProfile, page, SettingsSection, SettingsRow};

fn main() {
    env_logger::init();

    // Rune application entry point
    rune::run(AppSpec::<AppState> {
        ..AppSpec::new("Zapret GUI", (800.0, 600.0), AppState::new, view)
    });
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = Some(true); // TODO: make configurable
    let p = Paint::from_cx(cx, dark, DensityProfile::Utility);

    // Create settings section for zapret
    let service_section = SettingsSection::new("service", "Служба")
        .row(
            SettingsRow::new("service-status", "Статус службы")
                .description(if s.service_installed {
                    if s.service_running {
                        "Установлена и запущена"
                    } else {
                        "Установлена, но остановлена"
                    }
                } else {
                    "Не установлена"
                })
                .switch(s.service_running, |s: &mut AppState, on| {
                    // TODO: implement service start/stop
                    s.service_running = on;
                })
                .build(p),
        )
        .row(
            SettingsRow::new("admin-status", "Права администратора")
                .description(if s.is_admin {
                    "Запущено с правами администратора"
                } else {
                    "Требуется запуск от администратора"
                })
                .build(p),
        );

    let strategy_section = SettingsSection::new("strategies", "Стратегии обхода")
        .row(
            SettingsRow::new("current-strategy", "Активная стратегия")
                .description(s.active_strategy.as_deref().unwrap_or("Не выбрана"))
                .build(p),
        );

    // Use anomaly-rune-ui page component
    page(p, "zapret-gui", [
        service_section.build(p),
        strategy_section.build(p),
    ])
}
