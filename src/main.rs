mod app;
mod config;
mod diagnostics;
mod ui;
mod zapret;

use app::{AppState, Section};
use rune::{AppSpec, App, Cx, El, col, el, row, text, WindowOptions};
use rune::tok::{self, type_, motion};
use anomaly_rune_ui::{Paint, DensityProfile, SettingsSection, SettingsRow, StatusPill};

fn main() {
    env_logger::init();

    // Create app with borderless window option
    let spec = AppSpec::<AppState> {
        ..AppSpec::new("Zapret GUI", (900.0, 650.0), AppState::new, view)
    };
    
    let app = App::new(spec)
        .window_options(WindowOptions::default().borderless(true));
    
    app.run();
}

fn view(s: &AppState, cx: &mut Cx<AppState>) -> El {
    let dark = Some(true);
    let p = Paint::from_cx(cx, dark, DensityProfile::Utility);
    let t = tok::theme(dark.unwrap_or(false));

    // Custom titlebar with status indicators and animations
    let titlebar = row()
        .window_drag()
        .key("titlebar")
        .w_full()
        .h(48.0)
        .fill(t.card)
        .px(16.0)
        .center_y()
        .gap(12.0)
        .motion(motion::SNAP)
        .child(
            text("⚡ Zapret GUI")
                .font(type_::TITLE)
                .color(t.text)
                .grow(1.0)
        )
        .child(
            StatusPill::new(
                if s.service_running { "✓ Запущен" } else { "✗ Остановлен" }
            ).build(p)
        )
        .child(
            StatusPill::new(
                if s.is_admin { "👑 Админ" } else { "👤 Пользователь" }
            ).build(p)
        )
        .child(
            el()
                .key("close-btn")
                .size(32.0, 32.0)
                .radius(6.0)
                .fill(t.control_off)
                .motion(motion::SNAP)
                .on_press(|_: &mut AppState| {
                    eprintln!("Close button pressed");
                })
                .child(
                    text("✕")
                        .font(type_::BODY)
                        .color(t.text)
                )
        );

    // Sidebar navigation with icons and animations
    let nav_item = |section: Section, label: &str, icon: &str| -> El {
        let is_active = s.active_section == section;
        el()
            .key(format!("nav-{}", label))
            .w_full()
            .h(48.0)
            .px(16.0)
            .radius(8.0)
            .fill(if is_active { tok::accent(0, dark.unwrap_or(false)) } else { t.card })
            .motion(motion::GLIDE)
            .on_press(move |s: &mut AppState| {
                s.active_section = section;
                // Refresh statuses when switching sections
                s.check_admin();
                s.check_service_status();
            })
            .child(
                row()
                    .gap(12.0)
                    .center_y()
                    .child(
                        text(icon)
                            .font(type_::BODY)
                            .color(if is_active { t.text } else { t.text_secondary })
                    )
                    .child(
                        text(label)
                            .font(type_::BODY)
                            .color(if is_active { t.text } else { t.text_secondary })
                    )
            )
    };

    let sidebar = col()
        .key("sidebar")
        .w(220.0)
        .h_full()
        .fill(t.card)
        .px(16.0)
        .py(16.0)
        .gap(8.0)
        .child(nav_item(Section::Service, "Служба", "🔧"))
        .child(nav_item(Section::Strategies, "Стратегии", "🚀"))
        .child(nav_item(Section::Settings, "Настройки", "⚙️"))
        .child(nav_item(Section::Diagnostics, "Диагностика", "🔍"))
        .child(nav_item(Section::Logs, "Логи", "📋"));

    // Content area based on active section
    let content = match s.active_section {
        Section::Service => build_service_section(s, p, t),
        Section::Strategies => build_strategies_section(s, p, t),
        Section::Settings => build_settings_section(s, p, t),
        Section::Diagnostics => build_diagnostics_section(s, p, t),
        Section::Logs => build_logs_section(s, p, t),
    };

    // Main layout: titlebar + (sidebar + content)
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
}

fn build_service_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let install_btn = el()
        .key("install-service")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(if s.service_installed { t.control_off } else { tok::accent(0, true) })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.install_service() {
                eprintln!("Error installing service: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text(if s.service_installed { "🔄" } else { "📦" }).font(type_::BODY).color(t.text))
                .child(text(if s.service_installed { "Переустановить" } else { "Установить службу" })
                    .font(type_::BODY)
                    .color(t.text))
        );

    let remove_btn = el()
        .key("remove-service")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.remove_service() {
                eprintln!("Error removing service: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🗑️").font(type_::BODY).color(t.text))
                .child(text("Удалить службу")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let start_service_btn = el()
        .key("start-service")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(if s.service_running { t.control_off } else { tok::accent(0, true) })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_service() {
                eprintln!("Error starting service: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("▶️").font(type_::BODY).color(t.text))
                .child(text(if s.service_running { "Запущена" } else { "Запустить службу" })
                    .font(type_::BODY)
                    .color(t.text))
        );

    let stop_service_btn = el()
        .key("stop-service")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(if s.service_running { tok::accent(0, true) } else { t.control_off })
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.stop_service() {
                eprintln!("Error stopping service: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("⏸️").font(type_::BODY).color(t.text))
                .child(text(if s.service_running { "Остановить службу" } else { "Остановлена" })
                    .font(type_::BODY)
                    .color(t.text))
        );

    let service_section = SettingsSection::new("service", "Статус службы")
        .row(
            SettingsRow::new("service-status", "Состояние")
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

    col()
        .gap(16.0)
        .child(service_section.build(p))
        .child(
            row()
                .gap(12.0)
                .child(install_btn)
                .child(remove_btn)
        )
        .child(
            row()
                .gap(12.0)
                .child(start_service_btn)
                .child(stop_service_btn)
        )
}

fn build_strategies_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let start_general_btn = el()
        .key("start-general")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(tok::accent(0, true))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("general") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🌐").font(type_::BODY).color(t.text))
                .child(text("Запустить: general")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let start_alt_btn = el()
        .key("start-alt")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(tok::accent(0, true))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("ALT") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🔀").font(type_::BODY).color(t.text))
                .child(text("Запустить: ALT")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let start_fake_btn = el()
        .key("start-fake")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(tok::accent(0, true))
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.start_strategy("FAKE") {
                eprintln!("Error starting strategy: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🎭").font(type_::BODY).color(t.text))
                .child(text("Запустить: FAKE")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let stop_strategy_btn = el()
        .key("stop-strategy")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            if let Err(e) = s.stop_strategy() {
                eprintln!("Error stopping strategy: {}", e);
            }
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("⏹️").font(type_::BODY).color(t.text))
                .child(text("Остановить стратегию")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let strategy_section = SettingsSection::new("strategies", "Стратегии обхода")
        .row(
            SettingsRow::new("current-strategy", "Активная стратегия")
                .description(s.active_strategy.as_deref().unwrap_or("Не выбрана"))
                .build(p),
        );

    col()
        .gap(16.0)
        .child(strategy_section.build(p))
        .child(
            row()
                .gap(12.0)
                .child(start_general_btn)
                .child(start_alt_btn)
                .child(start_fake_btn)
        )
        .child(stop_strategy_btn)
}

fn build_settings_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let reload_lists_btn = el()
        .key("reload-lists")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(tok::accent(0, true))
        .on_press(|s: &mut AppState| {
            s.reload_lists();
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🔄").font(type_::BODY).color(t.text))
                .child(text("Перечитать списки")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let settings_section = SettingsSection::new("settings", "Списки доменов и IP")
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

    let list_general_display = col()
        .key("list-general-display")
        .w_full()
        .h(150.0)
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .child(
            text(&s.list_general)
                .font(type_::BODY)
                .color(t.text)
        );

    let list_exclude_display = col()
        .key("list-exclude-display")
        .w_full()
        .h(150.0)
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .child(
            text(&s.list_exclude)
                .font(type_::BODY)
                .color(t.text)
        );

    let ipset_all_display = col()
        .key("ipset-all-display")
        .w_full()
        .h(150.0)
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .child(
            text(&s.ipset_all)
                .font(type_::BODY)
                .color(t.text)
        );

    col()
        .gap(16.0)
        .child(settings_section.build(p))
        .child(reload_lists_btn)
        .child(
            col()
                .gap(8.0)
                .child(text("list-general.txt").font(type_::BODY).color(t.text))
                .child(list_general_display)
        )
        .child(
            col()
                .gap(8.0)
                .child(text("list-exclude.txt").font(type_::BODY).color(t.text))
                .child(list_exclude_display)
        )
        .child(
            col()
                .gap(8.0)
                .child(text("ipset-all.txt").font(type_::BODY).color(t.text))
                .child(ipset_all_display)
        )
}

fn build_diagnostics_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let run_diagnostics_btn = el()
        .key("run-diagnostics")
        .size(220.0, 44.0)
        .radius(8.0)
        .fill(tok::accent(0, true))
        .on_press(|s: &mut AppState| {
            s.run_diagnostics();
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🔍").font(type_::BODY).color(t.text))
                .child(text("Запустить диагностику")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let diagnostics_display = col()
        .key("diagnostics-display")
        .w_full()
        .grow(1.0)
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .child(
            text(&s.diagnostics_output)
                .font(type_::BODY)
                .color(t.text)
        );

    let diagnostics_section = SettingsSection::new("diagnostics", "Системные проверки")
        .row(
            SettingsRow::new("diagnostics-info", "Команды")
                .description("netsh winsock reset, netsh int ip reset, ipconfig /flushdns")
                .build(p),
        );

    col()
        .gap(16.0)
        .child(diagnostics_section.build(p))
        .child(run_diagnostics_btn)
        .child(diagnostics_display)
}

fn build_logs_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let clear_logs_btn = el()
        .key("clear-logs")
        .size(200.0, 44.0)
        .radius(8.0)
        .fill(t.control_off)
        .on_press(|s: &mut AppState| {
            s.clear_logs();
        })
        .child(
            row()
                .gap(8.0)
                .center_y()
                .child(text("🗑️").font(type_::BODY).color(t.text))
                .child(text("Очистить логи")
                    .font(type_::BODY)
                    .color(t.text))
        );

    let logs_text = if s.logs.is_empty() {
        "Логи пусты".to_string()
    } else {
        s.logs.join("\n")
    };

    let logs_display = col()
        .key("logs-display")
        .w_full()
        .grow(1.0)
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .child(
            text(&logs_text)
                .font(type_::BODY)
                .color(t.text)
        );

    let logs_section = SettingsSection::new("logs", "Журнал событий")
        .row(
            SettingsRow::new("logs-info", "Информация")
                .description(format!("Записей в логах: {}", s.logs.len()))
                .build(p),
        );

    col()
        .gap(16.0)
        .child(logs_section.build(p))
        .child(clear_logs_btn)
        .child(logs_display)
}
