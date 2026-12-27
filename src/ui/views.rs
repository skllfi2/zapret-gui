//! View functions for the Zapret GUI
//!
//! This module contains all the view building functions separated from main.rs
//! for better testability and maintainability.

use crate::app::{AppState, Section, EditingList};
use rune::{Color, El, Tx, col, el, row, text, text_input, TextStyle};
use rune::tok::{self, type_, motion};
use anomaly_rune_ui::{
    Paint, SettingsSection, SettingsRow, StatusPill, Tone, Toast, ConfirmButton, Callout,
    ModalPanel, ModalSheet, ModalWidth, ScrimBounds, AboutPane, UpdateStatus as AnomalyUpdateStatus,
    Channel, CommandPalette, PaletteItem, NavItem, SettingsShell, Segmented,
    Button, ButtonTone, ButtonSize,
};
use rune_kit::Switch;
use rune_theme_opencode::icons;

/// Helper to create a hover color (slight white overlay for hover effect)
#[allow(dead_code)]
fn hover_color(_base: Color) -> Color {
    Color::WHITE.alpha(0.08)
}

/// Build loading indicator if loading is active
fn build_loading_indicator(s: &AppState, t: rune::tok::Theme) -> El {
    if !s.loading {
        return el().key("no-loading");
    }
    
    row()
        .key("loading-indicator")
        .w_full()
        .h(40.0)
        .fill(t.card)
        .radius(8.0)
        .px(16.0)
        .center_y()
        .gap(12.0)
        .child(
            text("⏳")
                .font(type_::BODY)
                .color(t.text)
        )
        .child(
            text(&s.loading_message)
                .font(type_::BODY)
                .color(t.text_secondary)
        )
}

/// Build error message if error is present (using Callout for polished styling)
fn build_error_message(s: &AppState, _p: Paint, _t: rune::tok::Theme) -> El {
    match &s.last_error {
        None => el().key("no-error"),
        Some(err) => Callout::danger("error-callout", "Ошибка")
            .description(err.as_str())
            .build(_p),
    }
}

/// Build the service section view
pub fn build_service_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let install_btn = Button::new(if s.service_installed { "Переустановить службу" } else { "Установить службу" })
        .tone(if s.service_installed { ButtonTone::Neutral } else { ButtonTone::Primary })
        .icon(&icons::DOWNLOAD)
        .key("install-service")
        .help("Установить службу zapret для автоматического обхода блокировок")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.install_service() {
                Ok(_) => { s.toasts.push(Toast::success("Служба установлена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка установки").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    // ConfirmButton: arm-then-confirm destructive action (replaces hand-rolled flow)
    let remove_btn = ConfirmButton::new(
        "remove-service",
        "Удалить службу",
        s.remove_state,
        |s: &mut AppState| &mut s.remove_state,
    )
    .confirm_label("Подтвердите удаление?")
    .disabled(!s.service_installed)
    .on_confirm(|s: &mut AppState, tx: &mut Tx| {
        match s.remove_service() {
            Ok(_) => { s.toasts.push(Toast::success("Служба удалена"), tx); }
            Err(e) => { s.toasts.push(Toast::danger("Ошибка удаления").description(e), tx); }
        }
        tx.instant();
    })
    .build(p);

    let start_service_btn = Button::new("Запустить службу")
        .tone(ButtonTone::Primary)
        .key("start-service")
        .disabled(s.service_running || !s.service_installed)
        .help("Запустить службу zapret")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.start_service() {
                Ok(_) => { s.toasts.push(Toast::success("Служба запущена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка запуска").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let stop_service_btn = Button::new("Остановить службу")
        .tone(ButtonTone::Neutral)
        .key("stop-service")
        .disabled(!s.service_running)
        .help("Остановить службу zapret")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.stop_service() {
                Ok(_) => { s.toasts.push(Toast::success("Служба остановлена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка остановки").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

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
        .child(build_loading_indicator(s, t))
        .child(build_error_message(s, p, t))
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

/// Build the strategies section view (OpenCode Desktop style Buttons)
pub fn build_strategies_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let start_general_btn = Button::new("Запустить: general")
        .tone(ButtonTone::Primary)
        .key("start-general")
        .help("Запустить стратегию general (базовая)")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.start_strategy("general") {
                Ok(_) => { s.toasts.push(Toast::success("Стратегия general запущена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка запуска general").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let start_alt_btn = Button::new("Запустить: ALT")
        .tone(ButtonTone::Neutral)
        .key("start-alt")
        .help("Запустить альтернативную стратегию ALT")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.start_strategy("ALT") {
                Ok(_) => { s.toasts.push(Toast::success("Стратегия ALT запущена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка запуска ALT").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let start_fake_btn = Button::new("Запустить: FAKE")
        .tone(ButtonTone::Neutral)
        .key("start-fake")
        .help("Запустить стратегию FAKE (обход DPI)")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.start_strategy("FAKE") {
                Ok(_) => { s.toasts.push(Toast::success("Стратегия FAKE запущена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка запуска FAKE").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let stop_strategy_btn = Button::new("Остановить стратегию")
        .tone(ButtonTone::Danger)
        .key("stop-strategy")
        .disabled(s.active_strategy.is_none())
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.stop_strategy() {
                Ok(_) => { s.toasts.push(Toast::success("Стратегия остановлена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка остановки стратегии").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let read_registry_btn = Button::new("Прочитать из реестра")
        .tone(ButtonTone::Ghost)
        .key("read-registry")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.read_current_strategy();
            let msg = s.active_strategy.clone().unwrap_or_else(|| "не выбрана".to_string());
            s.toasts.push(Toast::new(format!("Стратегия из реестра: {}", msg)).tone(Tone::Accent), tx);
            tx.instant();
        })
        .build(p);

    let strategy_section = SettingsSection::new("strategies", "Стратегии обхода")
        .row(
            SettingsRow::new("current-strategy", "Активная стратегия")
                .description(s.active_strategy.as_deref().unwrap_or("Не выбрана"))
                .build(p),
        )
        .row(
            SettingsRow::new("registry-strategy", "Стратегия в реестре")
                .description("Читается из HKLM\\System\\CurrentControlSet\\Services\\zapret")
                .build(p),
        );

    col()
        .gap(16.0)
        .child(build_loading_indicator(s, t))
        .child(build_error_message(s, p, t))
        .child(strategy_section.build(p))
        .child(
            row()
                .gap(12.0)
                .child(start_general_btn)
                .child(start_alt_btn)
                .child(start_fake_btn)
        )
        .child(
            row()
                .gap(12.0)
                .child(stop_strategy_btn)
                .child(read_registry_btn)
        )
}
/// Build the settings section view (OpenCode Desktop style: Switch toggles + Button actions)
pub fn build_settings_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    // Helper for action buttons with tone
    let action_btn = |key: &str, label: &str, tone: ButtonTone, on_press: fn(&mut AppState)| -> El {
        Button::new(label)
            .tone(tone)
            .key(key)
            .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                on_press(s);
                tx.instant();
            })
            .build(p)
    };

    // Filters as Switch toggles (auto-restart service on change)
    let game_filter_switch = Switch::new(s.game_filter_enabled)
        .web()
        .key("toggle-game-filter")
        .label("Game Filter")
        .description("Фильтр игрового трафика (UDP/TCP порты > 1023)")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.toggle_game_filter_with_restart();
            tx.instant();
        })
        .build(p.k);

    let ipset_filter_switch = Switch::new(s.ipset_filter_enabled)
        .web()
        .key("toggle-ipset-filter")
        .label("IPSet Filter")
        .description("Фильтр по IP наборам из ipset-all.txt")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.toggle_ipset_filter_with_restart();
            tx.instant();
        })
        .build(p.k);

    let auto_update_switch = Switch::new(s.auto_update_enabled)
        .web()
        .key("toggle-auto-update")
        .label("Автообновление")
        .description("Автоматически проверять обновления при запуске")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.toggle_auto_update();
            tx.instant();
        })
        .build(p.k);

    // List editing actions
    let edit_general_btn = action_btn("edit-general", "Редактировать general", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::General));
    let edit_exclude_btn = action_btn("edit-exclude", "Редактировать exclude", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::Exclude));
    let edit_ipset_btn = action_btn("edit-ipset", "Редактировать ipset", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::Ipset));
    let reload_lists_btn = action_btn("reload-lists", "Перечитать списки", ButtonTone::Primary, |s: &mut AppState| s.reload_lists());

    // Update actions
    let update_ipset_btn = action_btn("update-ipset", "Обновить IPSet", ButtonTone::Neutral, |s: &mut AppState| s.update_ipset_list());
    let update_hosts_btn = action_btn("update-hosts", "Обновить hosts", ButtonTone::Neutral, |s: &mut AppState| s.update_hosts_file());
    let check_updates_btn = action_btn("check-updates", "Проверить обновления", ButtonTone::Primary, |s: &mut AppState| s.check_updates());

    // P2 actions
    let youtube_ws_label = if s.youtube_ws_mode.is_empty() || s.youtube_ws_mode == "off" { "YouTube WS: выкл" } else { "YouTube WS: вкл" };
    let youtube_ws_btn = action_btn("youtube-ws", youtube_ws_label, ButtonTone::Neutral, |s: &mut AppState| s.cycle_youtube_ws());
    let replace_fakes_btn = action_btn("replace-fakes", "Заменить фейки", ButtonTone::Neutral, |s: &mut AppState| s.replace_active_fakes());
    let run_tests_btn = action_btn("run-tests", "Запустить тесты", ButtonTone::Neutral, |s: &mut AppState| s.run_tests());

    // Update status display
    let update_status_display = if s.update_status.is_empty() {
        el().key("update-status-empty")
    } else {
        col()
            .key("update-status")
            .w_full()
            .fill(t.bg)
            .radius(6.0)
            .px(12.0)
            .py(8.0)
            .child(text(&s.update_status).font(type_::BODY).color(t.text))
    };

    // List editing area (shown when editing)
    let editing_area = if s.editing_list != EditingList::None {
        let list_name = match s.editing_list {
            EditingList::General => "list-general.txt",
            EditingList::Exclude => "list-exclude.txt",
            EditingList::Ipset => "ipset-all.txt",
            EditingList::None => "",
        };

        let save_btn = Button::new("Сохранить")
            .tone(ButtonTone::Primary)
            .key("save-editing")
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                match s.save_editing() {
                    Ok(_) => { s.toasts.push(Toast::success("Список сохранён"), tx); }
                    Err(e) => { s.toasts.push(Toast::danger("Ошибка сохранения").description(e), tx); }
                }
                tx.instant();
            })
            .build(p);

        let cancel_btn = Button::new("Отмена")
            .tone(ButtonTone::Ghost)
            .key("cancel-editing")
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                s.cancel_edit();
                tx.instant();
            })
            .build(p);

        col()
            .key("editing-area")
            .w_full()
            .gap(8.0)
            .child(text(format!("Редактирование: {}", list_name)).font(type_::TITLE).color(t.text))
            .child(
                text_input(&s.editing_buffer, TextStyle::new(13.0, 400.0))
                    .key("list-editor")
                    .w_full()
                    .h(200.0)
                    .fill(t.bg)
                    .radius(6.0)
            )
            .child(
                row()
                    .gap(12.0)
                    .child(save_btn)
                    .child(cancel_btn)
            )
    } else {
        el().key("no-editing")
    };

    // List displays (read-only view)
    let list_displays = col()
        .gap(12.0)
        .child(
            col()
                .gap(4.0)
                .child(text("list-general.txt").font(type_::BODY).color(t.text_secondary))
                .child(
                    col()
                        .key("list-general-display")
                        .w_full()
                        .h(100.0)
                        .fill(t.bg)
                        .radius(6.0)
                        .px(12.0)
                        .py(8.0)
                        .child(text(&s.list_general).font(type_::BODY).color(t.text))
                )
        )
        .child(
            col()
                .gap(4.0)
                .child(text("list-exclude.txt").font(type_::BODY).color(t.text_secondary))
                .child(
                    col()
                        .key("list-exclude-display")
                        .w_full()
                        .h(100.0)
                        .fill(t.bg)
                        .radius(6.0)
                        .px(12.0)
                        .py(8.0)
                        .child(text(&s.list_exclude).font(type_::BODY).color(t.text))
                )
        )
        .child(
            col()
                .gap(4.0)
                .child(text("ipset-all.txt").font(type_::BODY).color(t.text_secondary))
                .child(
                    col()
                        .key("ipset-all-display")
                        .w_full()
                        .h(100.0)
                        .fill(t.bg)
                        .radius(6.0)
                        .px(12.0)
                        .py(8.0)
                        .child(text(&s.ipset_all).font(type_::BODY).color(t.text))
                )
        );

    col()
        .gap(16.0)
        .child(
            row()
                .gap(24.0)
                .child(game_filter_switch)
                .child(ipset_filter_switch)
        )
        .child(
            row()
                .gap(12.0)
                .child(edit_general_btn)
                .child(edit_exclude_btn)
                .child(edit_ipset_btn)
        )
        .child(editing_area)
        .child(reload_lists_btn)
        .child(list_displays)
        .child(
            row()
                .gap(12.0)
                .child(update_ipset_btn)
                .child(update_hosts_btn)
        )
        .child(check_updates_btn)
        .child(auto_update_switch)
        .child(update_status_display)
        .child(
            row()
                .gap(12.0)
                .child(youtube_ws_btn)
                .child(replace_fakes_btn)
                .child(run_tests_btn)
        )
}
/// Build the diagnostics section view
pub fn build_diagnostics_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let run_diagnostics_btn = Button::new("Запустить диагностику")
        .tone(ButtonTone::Primary)
        .key("run-diagnostics")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.run_diagnostics();
            s.toasts.push(Toast::new("Диагностика завершена").tone(Tone::Accent), tx);
            tx.instant();
        })
        .build(p);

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
        .child(build_loading_indicator(s, t))
        .child(build_error_message(s, p, t))
        .child(diagnostics_section.build(p))
        .child(run_diagnostics_btn)
        .child(diagnostics_display)
}

/// Build the logs section view
pub fn build_logs_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let clear_logs_btn = Button::new("Очистить логи")
        .tone(ButtonTone::Danger)
        .key("clear-logs")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.clear_logs();
            tx.instant();
        })
        .build(p);

    let copy_logs_btn = Button::new("Копировать логи")
        .tone(ButtonTone::Neutral)
        .key("copy-logs")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.copy_logs_to_clipboard() {
                Ok(_) => { s.toasts.push(Toast::success("Логи скопированы"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка копирования").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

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
        .child(
            row()
                .gap(12.0)
                .child(clear_logs_btn)
                .child(copy_logs_btn)
        )
        .child(logs_display)
}

/// Build the titlebar view
pub fn build_titlebar(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let refresh_btn = el()
        .key("refresh-btn")
        .size(32.0, 32.0)
        .radius(6.0)
        .fill(t.control_off)
        .motion(motion::SNAP)
        .on_press(|s: &mut AppState| {
            s.refresh_statuses();
        })
        .child(
            text("🔄")
                .font(type_::BODY)
                .color(t.text)
        );

    row()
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
            row()
                .gap(8.0)
                .center_y()
                .child(
                    text("⚡ Zapret GUI")
                        .font(type_::TITLE)
                        .color(t.text)
                )
                .child(
                    text(format!("v{}", env!("CARGO_PKG_VERSION")))
                        .font(type_::BODY)
                        .color(t.text_secondary)
                )
        )
        .child(
            col().grow(1.0)
        )
        .child(
            row()
                .gap(6.0)
                .center_y()
                .child(
                    // Pulsing dot = "service live" breathing indicator
                    if s.service_running {
                        p.pulsing_dot(Tone::Success)
                    } else {
                        p.pulsing_dot(Tone::Muted)
                    }
                )
                .child(
                    StatusPill::new(
                        if s.service_running { "✓ Запущен" } else { "✗ Остановлен" }
                    ).build(p)
                )
        )
        .child(
            StatusPill::new(
                s.active_strategy.as_deref().unwrap_or("Стратегия: нет")
            ).build(p)
        )
        .child(
            StatusPill::new(
                if s.is_admin { "👑 Админ" } else { "👤 Пользователь" }
            ).build(p)
        )
        .child(refresh_btn)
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
        )
}

/// Build binary updates section
fn build_binary_updates_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let check_updates_btn = Button::new("Проверить обновления")
        .tone(ButtonTone::Primary)
        .key("check-binary-updates")
        .help("Проверить наличие обновлений для бинарников zapret")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.check_binary_updates();
            tx.instant();
        })
        .build(p);

    let updates_list = if s.available_updates.is_empty() {
        el().key("no-updates")
    } else {
        col()
            .key("updates-list")
            .w_full()
            .gap(8.0)
            .children(s.available_updates.iter().enumerate().map(|(idx, update)| {
                let update_btn = Button::new("Обновить")
                    .tone(ButtonTone::Primary)
                    .size(ButtonSize::Small)
                    .key(format!("apply-update-{}", idx))
                    .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                        // Open confirmation modal instead of applying directly
                        s.pending_update = Some(idx);
                        tx.instant();
                    })
                    .build(p);

                col()
                    .key(format!("update-item-{}", idx))
                    .w_full()
                    .gap(4.0)
                    .child(
                        text(format!("{}: {} → {}", 
                            update.name, 
                            update.current_version, 
                            update.available_version))
                            .font(type_::BODY)
                            .color(t.text)
                    )
                    .child(update_btn)
            }))
    };

    let status_text = match &s.update_check_status {
        crate::updater::UpdateCheckStatus::Idle => "Не проверялось",
        crate::updater::UpdateCheckStatus::Checking => "Проверяется...",
        crate::updater::UpdateCheckStatus::UpToDate => "Все актуально",
        crate::updater::UpdateCheckStatus::UpdateAvailable(updates) => {
            // Safe to use len() since we're just displaying count
            Box::leak(format!("Доступно: {}", updates.len()).into_boxed_str())
        },
        crate::updater::UpdateCheckStatus::Error(e) => {
            Box::leak(format!("Ошибка: {}", e).into_boxed_str())
        },
    };

    let updates_section = SettingsSection::new("binary-updates", "Обновления бинарников")
        .row(
            SettingsRow::new("update-status", "Статус")
                .description(status_text)
                .build(p),
        );

    col()
        .gap(16.0)
        .child(updates_section.build(p))
        .child(check_updates_btn)
        .child(updates_list)
}

/// Mount the update-confirmation modal when a binary update is pending.
/// Shows update details (name, version transition, size) with Confirm/Cancel.
pub fn mount_update_modal(s: &AppState, p: Paint, layer: &mut Vec<El>) {
    let Some(idx) = s.pending_update else { return };
    let Some(update) = s.available_updates.get(idx) else { return };

    // Clone owned data so closures don't borrow from `s` (must be 'static)
    let name = update.name.clone();
    let description = format!(
        "{}: {} → {} ({:.1} МБ)\n\nСлужба будет перезапущена после обновления.",
        update.name, update.current_version, update.available_version,
        update.size_bytes as f64 / 1_048_576.0
    );
    let title = format!("Обновление {}", name);

    let cancel_btn = Button::new("Отмена")
        .tone(ButtonTone::Ghost)
        .key("modal-cancel")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.pending_update = None;
            tx.instant();
        })
        .build(p);

    let confirm_btn = Button::new("Обновить")
        .tone(ButtonTone::Primary)
        .key("modal-confirm")
        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
            s.pending_update = None;
            if let Err(e) = s.apply_binary_update(idx) {
                s.toasts.push(Toast::danger("Ошибка обновления").description(e), tx);
            } else {
                s.toasts.push(Toast::success(format!("{} обновлён", name)), tx);
            }
            tx.instant();
        })
        .build(p);

    let panel = ModalPanel::alert("update-confirm", title, ModalWidth::Narrow)
        .description(description)
        .button(cancel_btn)
        .button(confirm_btn)
        .build(p);

    ModalSheet::new("update-confirm-sheet", panel)
        .bounds(ScrimBounds::Window)
        .click_outside(true)
        .on_close(|s: &mut AppState| {
            s.pending_update = None;
        })
        .mount(p, layer);
}

/// Mount the command palette (Ctrl+K quick jump) when open.
/// Items: section navigation + common commands.
pub fn mount_command_palette(s: &AppState, p: Paint, layer: &mut Vec<El>) {
    if !s.palette.is_open() {
        return;
    }

    let items = vec![
        // Section navigation
        PaletteItem::new("section-service", "Служба", "Разделы"),
        PaletteItem::new("section-strategies", "Стратегии", "Разделы"),
        PaletteItem::new("section-settings", "Настройки", "Разделы"),
        PaletteItem::new("section-diagnostics", "Диагностика", "Разделы"),
        PaletteItem::new("section-logs", "Логи", "Разделы"),
        PaletteItem::new("section-about", "О программе", "Разделы"),
        // Commands
        PaletteItem::new("cmd-refresh", "Обновить статусы", "Команды"),
        PaletteItem::new("cmd-clear-logs", "Очистить логи", "Команды"),
        PaletteItem::new("cmd-check-updates", "Проверить обновления", "Команды"),
        PaletteItem::new("cmd-toggle-theme", "Переключить тему", "Команды"),
    ];

    CommandPalette::new(
        &s.palette,
        items,
        |s: &mut AppState| &mut s.palette,
        |s: &mut AppState, id: &str, tx: &mut Tx| {
            match id {
                "section-service" => s.active_section = Section::Service,
                "section-strategies" => s.active_section = Section::Strategies,
                "section-settings" => s.active_section = Section::Settings,
                "section-diagnostics" => s.active_section = Section::Diagnostics,
                "section-logs" => s.active_section = Section::Logs,
                "section-about" => s.active_section = Section::About,
                "cmd-refresh" => s.refresh_statuses(),
                "cmd-clear-logs" => s.clear_logs(),
                "cmd-check-updates" => s.check_binary_updates(),
                "cmd-toggle-theme" => {
                    let next = !s.dark.unwrap_or(cx_system_dark_default());
                    s.dark = Some(next);
                    tx.set_color_scheme(if next {
                        rune::ColorScheme::Dark
                    } else {
                        rune::ColorScheme::Light
                    });
                }
                _ => {}
            }
            s.save_settings();
            s.palette.close();
            tx.instant();
        },
    )
    .placeholder("Команда или раздел...")
    .mount(p, layer);
}

/// Default dark preference when state is None (follow OS -> default dark for this app)
fn cx_system_dark_default() -> bool {
    true
}

/// Map our update-check status to anomaly-rune-ui's AboutPane UpdateStatus
fn map_update_status(status: &crate::updater::UpdateCheckStatus, updates: &[crate::updater::BinaryUpdateInfo]) -> AnomalyUpdateStatus {
    match status {
        crate::updater::UpdateCheckStatus::Idle => AnomalyUpdateStatus::Disabled {
            reason: "Нажмите «Проверить обновления», чтобы найти новые версии бинарников".to_string(),
        },
        crate::updater::UpdateCheckStatus::Checking => AnomalyUpdateStatus::Checking,
        crate::updater::UpdateCheckStatus::UpToDate => AnomalyUpdateStatus::UpToDate,
        crate::updater::UpdateCheckStatus::UpdateAvailable(_) => {
            let version = updates.first()
                .map(|u| u.available_version.clone())
                .unwrap_or_else(|| "новая версия".to_string());
            AnomalyUpdateStatus::Available { version }
        }
        crate::updater::UpdateCheckStatus::Error(e) => AnomalyUpdateStatus::Failed {
            reason: e.clone(),
        },
    }
}

/// Build the about section view (AboutPane + status + binary updates)
pub fn build_about_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let version = env!("CARGO_PKG_VERSION");
    let app_name = "Zapret GUI";

    let update_status = map_update_status(&s.update_check_status, &s.available_updates);

    // AboutPane: app identity + update card with check/update action
    let about_pane = AboutPane::new(app_name, version)
        .channel(Channel::Stable)
        .update(update_status)
        .update_detail("Графический интерфейс для управления zapret — обход блокировок Discord, YouTube и Telegram. Автор: ZYD Project. Лицензия: MIT.")
        .on_update(|s: &mut AppState, tx: &mut Tx| {
            s.check_binary_updates();
            tx.instant();
        })
        .build(p);

    let status_info = col()
        .key("status-info")
        .w_full()
        .gap(8.0)
        .child(
            SettingsSection::new("status", "Текущий статус")
                .row(
                    SettingsRow::new("status-summary", "Сводка")
                        .description(s.status_summary())
                        .build(p),
                )
                .row(
                    SettingsRow::new("logs-count", "Записей в логах")
                        .description(format!("{}", s.logs.len()))
                        .build(p),
                )
                .build(p)
        );

    col()
        .gap(16.0)
        .child(about_pane)
        .child(status_info)
        .child(build_binary_updates_section(s, p, t))
}

/// Build one sidebar navigation item (polished Anomaly NavItem with icon).
fn nav_item(
    s: &AppState,
    p: Paint,
    section: Section,
    key: &str,
    icon: &'static rune::Icon,
    title: &str,
) -> El {
    let is_active = s.active_section == section;
    NavItem::new(key, icon, title)
        .selected(is_active)
        .shell(s.shell_style)
        .on_press(move |s: &mut AppState| {
            s.active_section = section;
            s.save_settings();
        })
        .build(p)
}

/// Build the full settings shell (sidebar + pane header + body) replacing the
/// hand-rolled titlebar/sidebar/content layout. Uses anomaly-rune-ui SettingsShell
/// with a resizable/collapsible sidebar and proper nav icons.
pub fn build_settings_shell(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    // Body = active section content
    let body = match s.active_section {
        Section::Service => build_service_section(s, p, t),
        Section::Strategies => build_strategies_section(s, p, t),
        Section::Settings => build_settings_section(s, p, t),
        Section::Diagnostics => build_diagnostics_section(s, p, t),
        Section::Logs => build_logs_section(s, p, t),
        Section::About => build_about_section(s, p, t),
    };

    // Navigation items with proper icons
    let nav = vec![
        nav_item(s, p, Section::Service, "nav-service", &icons::SERVER, "Служба"),
        nav_item(s, p, Section::Strategies, "nav-strategies", &icons::GLOBE, "Стратегии"),
        nav_item(s, p, Section::Settings, "nav-settings", &icons::SLIDERS, "Настройки"),
        nav_item(s, p, Section::Diagnostics, "nav-diagnostics", &icons::MAGNIFYING_GLASS, "Диагностика"),
        nav_item(s, p, Section::Logs, "nav-logs", &icons::CONSOLE, "Логи"),
        nav_item(s, p, Section::About, "nav-about", &icons::INFO, "О программе"),
    ];

    // Sidebar head: live service status (draggable region for borderless window)
    let head = row()
        .window_drag()
        .gap(6.0)
        .center_y()
        .child(
            if s.service_running { p.pulsing_dot(Tone::Success) } else { p.pulsing_dot(Tone::Muted) }
        )
        .child(
            StatusPill::new(
                if s.service_running { "Запущен" } else { "Остановлен" }
            ).build(p)
        );

    // Sidebar foot: appearance (Light/Dark) control
    let foot = Segmented::new("appearance", &["Light", "Dark"], s.dark.map(usize::from))
        .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
            s.dark = Some(index == 1);
            tx.set_color_scheme(if index == 1 {
                rune::ColorScheme::Dark
            } else {
                rune::ColorScheme::Light
            });
            tx.instant();
        })
        .build(p);

    let title = match s.active_section {
        Section::Service => "Служба",
        Section::Strategies => "Стратегии обхода",
        Section::Settings => "Настройки",
        Section::Diagnostics => "Диагностика",
        Section::Logs => "Журнал событий",
        Section::About => "О программе",
    };

    // Close button in the pane header (borderless window has no native close)
    let close_btn = el()
        .key("close-btn")
        .size(32.0, 32.0)
        .radius(6.0)
        .fill(t.control_off)
        .motion(motion::SNAP)
        .help("Закрыть приложение")
        .on_press(|_s: &mut AppState, tx: &mut Tx| {
            tx.quit();
        })
        .child(text("✕").font(type_::BODY).color(t.text));

    let mut shell = SettingsShell::new(title, body);
    shell = shell
        .style(s.shell_style)
        .head(head)
        .nav(nav)
        .foot(foot)
        .action(close_btn)
        .sidebar(&s.sidebar, |s: &mut AppState| &mut s.sidebar);

    shell.build(p)
}

/// Build the sidebar navigation view (legacy hand-rolled sidebar, kept as fallback)
pub fn build_sidebar(s: &AppState, t: rune::tok::Theme, dark: bool) -> El {
    let nav_item = |section: Section, label: &str, icon: &str| -> El {
        let is_active = s.active_section == section;
        el()
            .key(format!("nav-{}", label))
            .w_full()
            .h(48.0)
            .px(16.0)
            .radius(8.0)
            .fill(if is_active { tok::accent(0, dark) } else { t.card })
            .motion(motion::GLIDE)
            .on_press(move |s: &mut AppState| {
                s.active_section = section;
                // Save settings when switching sections
                s.save_settings();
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

    col()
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
        .child(nav_item(Section::Logs, "Логи", "📋"))
        .child(nav_item(Section::About, "О программе", "ℹ️"))
}
