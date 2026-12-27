mod app;
mod config;
mod diagnostics;
mod ui;
mod zapret;

use app::AppState;
use rune::{AppSpec, Cx, El, col, el, row, text};
use rune::tok::{self, type_};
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
    let t = tok::theme(dark.unwrap_or(false));

    // Custom titlebar
    let titlebar = row()
        .window_drag()
        .key("titlebar")
        .w_full()
        .h(40.0)
        .fill(t.card)
        .px(12.0)
        .center_y()
        .child(
            text("Zapret GUI")
                .font(type_::TITLE)
                .color(t.text)
                .grow(1.0)
        )
        .child(
            el()
                .key("close-btn")
                .size(30.0, 30.0)
                .radius(4.0)
                .fill(t.control_off)
                .on_press(|_: &mut AppState| {
                    // TODO: implement window close
                    // For now, just log
                    eprintln!("Close button pressed");
                })
                .child(
                    text("✕")
                        .font(type_::BODY)
                        .color(t.text)
                )
        );

    // Service control buttons
    let install_btn = el()
        .key("install-service")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(if s.service_installed { t.control_off } else { tok::accent(0, dark.unwrap_or(false)) })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.install_service() {
                eprintln!("Error installing service: {}", e);
            }
        })
        .child(
            text(if s.service_installed { "Переустановить" } else { "Установить службу" })
                .font(type_::BODY)
                .color(t.text)
        );

    let remove_btn = el()
        .key("remove-service")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.remove_service() {
                eprintln!("Error removing service: {}", e);
            }
        })
        .child(
            text("Удалить службу")
                .font(type_::BODY)
                .color(t.text)
        );

    let start_service_btn = el()
        .key("start-service")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(if s.service_running { t.control_off } else { tok::accent(0, dark.unwrap_or(false)) })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_service() {
                eprintln!("Error starting service: {}", e);
            }
        })
        .child(
            text(if s.service_running { "Запущена" } else { "Запустить службу" })
                .font(type_::BODY)
                .color(t.text)
        );

    let stop_service_btn = el()
        .key("stop-service")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(if s.service_running { tok::accent(0, dark.unwrap_or(false)) } else { t.control_off })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.stop_service() {
                eprintln!("Error stopping service: {}", e);
            }
        })
        .child(
            text(if s.service_running { "Остановить службу" } else { "Остановлена" })
                .font(type_::BODY)
                .color(t.text)
        );

    // Service status section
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

    // Strategy control buttons
    let start_general_btn = el()
        .key("start-general")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(tok::accent(0, dark.unwrap_or(false)))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("general") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            text("Запустить: general")
                .font(type_::BODY)
                .color(t.text)
        );

    let start_alt_btn = el()
        .key("start-alt")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(tok::accent(0, dark.unwrap_or(false)))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("ALT") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            text("Запустить: ALT")
                .font(type_::BODY)
                .color(t.text)
        );

    let start_fake_btn = el()
        .key("start-fake")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(tok::accent(0, dark.unwrap_or(false)))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("FAKE") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            text("Запустить: FAKE")
                .font(type_::BODY)
                .color(t.text)
        );

    let stop_strategy_btn = el()
        .key("stop-strategy")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.stop_strategy() {
                eprintln!("Error stopping strategy: {}", e);
            }
        })
        .child(
            text("Остановить стратегию")
                .font(type_::BODY)
                .color(t.text)
        );

    let clear_logs_btn = el()
        .key("clear-logs")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            s.clear_logs();
        })
        .child(
            text("Очистить логи")
                .font(type_::BODY)
                .color(t.text)
        );

    // Strategy control section
    let strategy_section = SettingsSection::new("strategies", "Стратегии обхода")
        .row(
            SettingsRow::new("current-strategy", "Активная стратегия")
                .description(s.active_strategy.as_deref().unwrap_or("Не выбрана"))
                .build(p),
        );

    // Logs section - enhanced display
    let logs_text = if s.logs.is_empty() {
        "Логи пусты".to_string()
    } else {
        s.logs.join("\n")
    };

    // Create a scrollable logs display using col with fixed height
    let logs_display = col()
        .key("logs-display")
        .w_full()
        .h(400.0)
        .fill(t.bg)
        .radius(6.0)
        .child(
            text(&logs_text)
                .font(type_::BODY)
                .color(t.text)
        );

    let logs_section = SettingsSection::new("logs", "Логи")
        .row(
            SettingsRow::new("logs-info", "Информация")
                .description(format!("Записей в логах: {}", s.logs.len()))
                .build(p),
        );

    // Settings section - user lists
    let reload_lists_btn = el()
        .key("reload-lists")
        .size(150.0, 40.0)
        .radius(6.0)
        .fill(tok::accent(0, dark.unwrap_or(false)))
        .on_press(|s: &mut AppState| {
            s.reload_lists();
        })
        .child(
            text("Перечитать списки")
                .font(type_::BODY)
                .color(t.text)
        );

    let settings_section = SettingsSection::new("settings", "Настройки списков")
        .row(
            SettingsRow::new("list-general-info", "list-general.txt")
                .description(format!("Строк: {}", s.list_general.lines().count()))
                .build(p),
        )
        .row(
            SettingsRow::new("list-exclude-info", "list-exclude.txt")
                .description(format!("Строк: {}", s.list_exclude.lines().count()))
                .build(p),
        )
        .row(
            SettingsRow::new("ipset-all-info", "ipset-all.txt")
                .description(format!("Строк: {}", s.ipset_all.lines().count()))
                .build(p),
        );

    // List display areas
    let list_general_display = col()
        .key("list-general-display")
        .w_full()
        .h(200.0)
        .fill(t.bg)
        .radius(6.0)
        .child(
            text(&s.list_general)
                .font(type_::BODY)
                .color(t.text)
        );

    let list_exclude_display = col()
        .key("list-exclude-display")
        .w_full()
        .h(200.0)
        .fill(t.bg)
        .radius(6.0)
        .child(
            text(&s.list_exclude)
                .font(type_::BODY)
                .color(t.text)
        );

    let ipset_all_display = col()
        .key("ipset-all-display")
        .w_full()
        .h(200.0)
        .fill(t.bg)
        .radius(6.0)
        .child(
            text(&s.ipset_all)
                .font(type_::BODY)
                .color(t.text)
        );

    // Diagnostics section
    let run_diagnostics_btn = el()
        .key("run-diagnostics")
        .size(200.0, 40.0)
        .radius(6.0)
        .fill(tok::accent(0, dark.unwrap_or(false)))
        .on_press(|s: &mut AppState| {
            s.run_diagnostics();
        })
        .child(
            text("Запустить диагностику")
                .font(type_::BODY)
                .color(t.text)
        );

    let diagnostics_display = col()
        .key("diagnostics-display")
        .w_full()
        .h(300.0)
        .fill(t.bg)
        .radius(6.0)
        .child(
            text(&s.diagnostics_output)
                .font(type_::BODY)
                .color(t.text)
        );

    let diagnostics_section = SettingsSection::new("diagnostics", "Диагностика")
        .row(
            SettingsRow::new("diagnostics-info", "Системные проверки")
                .description("netsh winsock reset, netsh int ip reset, ipconfig /flushdns")
                .build(p),
        );

    // Build the complete UI with buttons
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .child(titlebar)
        .child(
            col()
                .gap(20.0)
                .px(20.0)
                .child(service_section.build(p))
        .child(
            col()
                .gap(10.0)
                .child(
                    col()
                        .gap(10.0)
                        .child(install_btn)
                        .child(remove_btn)
                )
                .child(
                    col()
                        .gap(10.0)
                        .child(start_service_btn)
                        .child(stop_service_btn)
                )
        )
        .child(strategy_section.build(p))
        .child(
            col()
                .gap(10.0)
                .child(
                    col()
                        .gap(10.0)
                        .child(start_general_btn)
                        .child(start_alt_btn)
                        .child(start_fake_btn)
                )
                .child(stop_strategy_btn)
        )
        .child(settings_section.build(p))
        .child(reload_lists_btn)
        .child(
            col()
                .gap(10.0)
                .child(
                    col()
                        .gap(5.0)
                        .child(text("list-general.txt").font(type_::BODY).color(t.text))
                        .child(list_general_display)
                )
                .child(
                    col()
                        .gap(5.0)
                        .child(text("list-exclude.txt").font(type_::BODY).color(t.text))
                        .child(list_exclude_display)
                )
                .child(
                    col()
                        .gap(5.0)
                        .child(text("ipset-all.txt").font(type_::BODY).color(t.text))
                        .child(ipset_all_display)
                )
        )
        .child(diagnostics_section.build(p))
        .child(run_diagnostics_btn)
        .child(diagnostics_display)
        .child(logs_section.build(p))
        .child(logs_display)
        .child(clear_logs_btn)
        )
}
