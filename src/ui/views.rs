//! View functions for the Zapret GUI
//!
//! This module contains all the view building functions separated from main.rs
//! for better testability and maintainability.

use crate::app::{AppState, Section, EditingList, DohAction, open_url_in_browser, zapret_root};
use crate::config::{StartupPage, ThemeMode};
use crate::doh;
use crate::testing::TestKind;
use std::sync::atomic::Ordering;
use crate::updater::{applicable_update_size, is_owned_install, ProgramUpdateStatus};
use crate::zapret::settings::{GameFilterMode, YoutubeWsMode};
#[cfg(windows)]
use crate::updater_service::UpdatePhase;
#[cfg(windows)]
use crate::sound::UiSound;
use rune::{ChromeInsets, Color, El, ScrollSpec, Tx, col, el, icon, row, text};
use rune::tok::type_;
use anomaly_rune_ui::{
    Paint, SettingsDisclosure, SettingsRow, StatusPill, Tone, Toast,
    ConfirmButton, Callout, ModalPanel, ModalSheet, ModalWidth, ScrimBounds, AboutPane,
    Channel, CommandPalette, PaletteItem, NavItem, SettingsShell, Segmented,
    Button, ButtonTone, ButtonSize, Picker, PickerOption, SIDEBAR_SPRING, SurfaceLevel,
};
// The kit's SettingsSection, shadowed by ZYD's own (same API, Win11-aware card fill —
// see src/ui/section.rs); every call site below stays unchanged.
use crate::ui::section::SettingsSection;
use rune_kit::{Switch, WindowTitlebar};
use rune_theme_opencode::icons;

/// Build loading indicator if loading is active
fn build_loading_indicator(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    if !s.loading {
        return el().key("no-loading");
    }
    // Animated ring — the kit Loader (a third-arc turning once per 900 ms) —
    // instead of the old static refresh glyph: the motion says "work in flight"
    // while the message says what. While an async update apply is
    // downloading/staging, an indeterminate sweep bar shows the transfer.
    let applying = s.binary_apply_rx.is_some() || s.program_apply_rx.is_some();
    let mut card = col()
        .key("loading-indicator")
        .w_full()
        .fill(t.card)
        .radius(8.0)
        .px(16.0)
        .py(10.0)
        .gap(10.0);
    card = card.child(
        row()
            .key("loading-row")
            .gap(12.0)
            .center_y()
            .child(rune_kit::Loader::new().size(16.0).build(p.k))
            .child(
                text(&s.loading_message)
                    .font(type_::BODY)
                    .color(t.text_secondary),
            ),
    );
    if applying {
        card = card.child(rune_kit::Progress::new(None).essential(true).build(p.k));
    }
    card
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
        .help(if s.service_installed {
            "Пересоздать службу zapret с командной строкой выбранной стратегии («Стратегии») — так выбор стратегии применяется к службе"
        } else {
            "Установить службу zapret с командной строкой выбранной стратегии («Стратегии») — автоматический обход при запуске системы"
        })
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
            // The strategy the service runs: the one recorded in its registry
            // key (written on install / strategy start). The «Стратегии» page
            // owns selection + manual runs; this is just what the service uses.
            // When the picker holds a different strategy, say so — reinstalling
            // the service (binPath carries the strategy's command line) is how
            // a selection reaches the service.
            SettingsRow::new("service-strategy", "Стратегия службы")
                .description(match (s.active_strategy.as_deref(), s.selected_strategy.as_deref()) {
                    (Some(a), Some(sel)) if a != sel => {
                        format!("{} · выбрана другая: {} — «Переустановить службу» применит её", a, sel)
                    }
                    (Some(a), _) => a.to_string(),
                    (None, Some(sel)) => {
                        format!("Не задана — «Установить службу» применит выбранную: {}", sel)
                    }
                    (None, None) => "Не задана — установите службу с выбранной стратегией".to_string(),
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
        .child(build_loading_indicator(s, p, t))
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

/// Build the strategies section view: the original's strategy picker — every *.bat
/// in the zapret root as a selectable row (the original numbers them and parses the
/// chosen file's winws2 command line), then run/stop for the selection.
pub fn build_strategies_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let start_selected_btn = Button::new("Запустить вручную")
        .tone(ButtonTone::Neutral)
        .key("start-strategy")
        .disabled(s.selected_strategy.is_none())
        .help("Прямой запуск winws2 выбранной стратегии дочерним процессом приложения — мимо службы; выбор записывается в реестр. Чтобы служба работала по новой стратегии, переустановите её на странице «Служба»")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            if let Some(name) = s.selected_strategy.clone() {
                match s.start_strategy(&name) {
                    Ok(_) => { s.toasts.push(Toast::success(format!("Стратегия {} запущена", name)), tx); }
                    Err(e) => { s.toasts.push(Toast::danger("Ошибка запуска").description(e), tx); }
                }
            }
            tx.instant();
        })
        .build(p);

    let stop_strategy_btn = Button::new("Остановить стратегию")
        .tone(ButtonTone::Danger)
        .key("stop-strategy")
        .disabled(s.active_strategy.is_none())
        .help("Остановить вручную запущенную стратегию (winws2 — дочерний процесс); служба не затрагивается")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.stop_strategy() {
                Ok(_) => { s.toasts.push(Toast::success("Стратегия остановлена"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка остановки стратегии").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    // Sync the picker with what the service registry holds (the strategy the
    // service runs) — "select the registered one", not a separate registry view.
    let read_registry_btn = Button::new("Выбрать из реестра")
        .tone(ButtonTone::Ghost)
        .key("read-registry")
        .help("Выбрать в списке стратегию, записанную в реестре службы (как при запуске службы)")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.read_current_strategy();
            s.selected_strategy = s.active_strategy.clone();
            let msg = s.active_strategy.clone().unwrap_or_else(|| "не задана".to_string());
            s.toasts.push(Toast::new(format!("Выбрана стратегия из реестра: {}", msg)).tone(Tone::Accent), tx);
            tx.instant();
        })
        .build(p);

    // A single status row: the strategy currently applied (written to the
    // service registry on start). The picker below is the *selection*; this is
    // what is actually running — the two are distinct and both worth showing.
    let strategy_section = SettingsSection::new("strategies", "Стратегии обхода")
        .row(
            SettingsRow::new("current-strategy", "Активная стратегия")
                .description(s.active_strategy.as_deref().unwrap_or("Не запущена"))
                .build(p),
        );

    // Strategy selection moved into a modal (search + the full list behind one
    // button — `mount_strategy_picker_modal`): the page itself stays short —
    // status, the chooser, the selection's command, and the actions.
    let pick_btn = Button::new("Выбрать стратегию")
        .tone(ButtonTone::Primary)
        .key("pick-strategy")
        .help("Открыть окно выбора стратегии: поиск по списку *.bat рядом с приложением")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.strategy_filter.clear();
            s.strategy_picker_open = true;
            tx.instant();
        })
        .build(p);

    // What is selected, by name. The winws2 command line itself is NOT shown:
    // it's long, read-only, and nothing here edits it — the chooser modal marks
    // files whose command line couldn't be parsed, and this card repeats only
    // that warning when it applies.
    let selected_details: Option<El> = s.selected_strategy.as_ref().and_then(|name| {
        let st = s.strategies.iter().find(|st| st.name == *name)?;
        let row = SettingsRow::new("strategy-command", st.name.clone());
        let row = if st.args.is_empty() {
            row.description("Командная строка winws2 недоступна — файл *.bat не разобран")
        } else {
            row
        };
        Some(
            SettingsSection::new("strategy-details", "Выбранная стратегия")
                .row(row.build(p))
                .build(p),
        )
    });

    col()
        .gap(16.0)
        .child(build_loading_indicator(s, p, t))
        .child(build_error_message(s, p, t))
        .child(strategy_section.build(p))
        .child(pick_btn)
        .children(selected_details)
        // The strategy test battery moved to «Диагностика и тесты» — this page
        // is selection + command inspection + manual quick runs.
        .child(
            row()
                .gap(12.0)
                .child(start_selected_btn)
                .child(stop_strategy_btn)
                .child(read_registry_btn)
        )
}
/// Build the settings section view (OpenCode Desktop style: Switch toggles + Button actions)
pub fn build_settings_section(s: &AppState, p: Paint, t: rune::tok::Theme, layer: &mut Vec<El>, win: (f32, f32)) -> El {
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

    // Filters and modes as the original's menu choices (items 4-7): Game Filter
    // mode, IPSet filter switch, YouTube WS mode — each a SettingsRow with a
    // trailing control (the OpenCode pattern; no standalone switch rows).
    let game_filter_segmented = Segmented::new(
        "game-filter-mode",
        &GameFilterMode::LABELS,
        Some(s.game_filter.mode.index()),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.set_game_filter_mode_with_restart(GameFilterMode::from_index(index));
        tx.instant();
    })
    .build(p);

    let ipset_filter_switch = Switch::new(s.ipset_filter_enabled)
        .web()
        .key("toggle-ipset-filter")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.toggle_ipset_filter_with_restart();
            tx.instant();
        })
        .build(p.k);

    let youtube_ws_segmented = Segmented::new(
        "youtube-ws-mode",
        &YoutubeWsMode::LABELS,
        Some(s.youtube_ws.index()),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.set_youtube_ws_mode(YoutubeWsMode::from_index(index));
        tx.instant();
    })
    .build(p);

    let filters_section = SettingsSection::new("filters", "Фильтры и режимы")
        .row(
            SettingsRow::new("game-filter", "Game Filter")
                .description(format!(
                    "Режим фильтра игрового трафика · диапазоны: TCP {} · UDP {}",
                    s.game_filter.tcp_range, s.game_filter.udp_range
                ))
                .control(game_filter_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("ipset-filter", "IPSet Filter")
                .description("Фильтр по IP наборам из ipset-all.txt")
                .control(ipset_filter_switch)
                .build(p),
        )
        .row(
            SettingsRow::new("youtube-ws", "YouTube WS")
                .description("WebSocket-профиль googlevideo.com; применение — после перезапуска стратегии или переустановки службы")
                .control(youtube_ws_segmented)
                .build(p),
        );

    // Secure DNS (DoH): the diagnostics check warns when no interface has DoH
    // enabled (DohFlags > 0); this section is its full control — provider
    // pick, auto-detected installed provider, and the enable / disable /
    // switch confirmation modals. doh.rs carries the recipes (templates +
    // interface DNS + the DohFlags=1 the netsh/cmdlets miss — in the Windows
    // Settings UI that state reads «Включено (автоматический шаблон)»).
    let doh_provider_idx = s.doh_provider.min(doh::PROVIDERS.len() - 1);
    let selected = doh::PROVIDERS[doh_provider_idx];
    let doh_enabled = s.doh_status.as_ref().map(|st| st.enabled).unwrap_or(false);
    let detected = s
        .doh_status
        .as_ref()
        .map(|st| st.provider)
        .unwrap_or(doh::Detected::None);
    let doh_provider_segmented = Segmented::new("doh-provider", &doh::LABELS, Some(doh_provider_idx))
        .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
            s.doh_provider = index;
            tx.instant();
        })
        .build(p);

    // Status line: name the installed provider when it's one of ours; say so
    // when it's a third-party setup instead.
    let doh_status_desc = match &s.doh_status {
        None => "Состояние не определено — перезапустите приложение".to_string(),
        Some(st) if !st.enabled => {
            "Выключен — системный DoH не настроен; проверка диагностики предупреждает".to_string()
        }
        Some(st) => match st.provider {
            doh::Detected::Ours(installed) if installed.name == selected.name => format!(
                "Включён — провайдер: {} (серверы: {}). В Параметрах Windows: «Включено (автоматический шаблон)»",
                installed.name,
                st.servers.join(", ")
            ),
            doh::Detected::Ours(installed) => format!(
                "Включён — провайдер: {} (серверы: {}). Выбран {} — «Сменить провайдера» заменит один на другой",
                installed.name,
                st.servers.join(", "),
                selected.name
            ),
            doh::Detected::Other => format!(
                "Включён — DoH стороннего провайдера (серверы: {}), не из предлагаемых нами ({}). «Сменить провайдера» заменит его на выбранный",
                st.servers.join(", "),
                doh::LABELS.join(", ")
            ),
            doh::Detected::None => "DoH не включён".to_string(),
        },
    };

    // Button matrix: nothing installed → «Включить DoH» for the selection;
    // installed → «Отключить DoH» always, plus «Сменить провайдера» when the
    // selection differs from the installed provider (or it's third-party).
    let need_switch = match detected {
        doh::Detected::None => false,
        doh::Detected::Other => true,
        doh::Detected::Ours(installed) => installed.name != selected.name,
    };
    let mut doh_buttons: Vec<El> = Vec::new();
    if doh_enabled {
        doh_buttons.push(
            Button::new("Отключить DoH")
                .tone(ButtonTone::Danger)
                .size(ButtonSize::Small)
                .key("doh-disable")
                .help("Откроет окно подтверждения со списком того, что будет сделано")
                .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                    s.pending_doh = Some(DohAction::Disable);
                    tx.instant();
                })
                .build(p),
        );
        if need_switch {
            doh_buttons.push(
                Button::new("Сменить провайдера")
                    .tone(ButtonTone::Primary)
                    .size(ButtonSize::Small)
                    .key("doh-switch")
                    .help(format!(
                        "Заменит установленный DoH на {} — откроется окно подтверждения",
                        selected.name
                    ))
                    .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                        s.pending_doh = Some(DohAction::Switch);
                        tx.instant();
                    })
                    .build(p),
            );
        }
    } else {
        doh_buttons.push(
            Button::new("Включить DoH")
                .tone(ButtonTone::Primary)
                .size(ButtonSize::Small)
                .key("doh-enable")
                .help("Откроет окно подтверждения со списком того, что будет сделано")
                .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                    s.pending_doh = Some(DohAction::Enable);
                    tx.instant();
                })
                .build(p),
        );
    }
    let doh_actions = row()
        .key("doh-actions")
        .gap(8.0)
        .center_y()
        .children(doh_buttons);

    let doh_section = SettingsSection::new("doh", "Безопасный DNS (DoH)")
        .row(
            SettingsRow::new("doh-provider-row", "Провайдер DoH")
                .description("Какой DNS-сервер шифровать: его адреса станут DNS-серверами активных интерфейсов")
                .control(doh_provider_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("doh-status-row", "Системный DoH")
                .description(doh_status_desc)
                .control(doh_actions)
                .build(p),
        );

    // Program settings: theme + GUI self-update. The theme control moved here
    // from the sidebar foot; the choice persists through settings.theme_mode.
    // System / Light / Dark. In System mode the description shows what the
    // auto-detection currently resolved to (the last frame's dark state) —
    // the OS-theme change arrives through the runtime's redraw, so the label
    // is never stale for more than a frame.
    let theme_desc = if s.theme_mode == ThemeMode::System {
        let dark_now = crate::app::RESOLVED_DARK.load(Ordering::Relaxed);
        format!(
            "Системная — следует теме Windows, сейчас {}. Обновляется автоматически при смене темы в системе",
            if dark_now { "тёмная" } else { "светлая" }
        )
    } else {
        "Фиксированная тема, сохраняется между запусками. «Системная» автоматически следует теме Windows".to_string()
    };
    let theme_segmented = Segmented::new(
        "appearance",
        &ThemeMode::LABELS,
        Some(s.theme_mode.index()),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.theme_mode = ThemeMode::from_index(index);
        tx.set_color_scheme(s.color_scheme());
        s.save_settings();
        tx.instant();
    })
    .build(p);

    // Startup page: which section opens at launch — the start page (default)
    // or the one that was open when the app last closed.
    let startup_segmented = Segmented::new(
        "startup-page",
        &StartupPage::LABELS,
        Some(s.startup_page.index()),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.startup_page = StartupPage::from_index(index);
        s.save_settings();
        tx.instant();
    })
    .build(p);

    let program_update_desc = match &s.program_update_status {
        ProgramUpdateStatus::Idle => format!("Текущая версия: v{}", env!("CARGO_PKG_VERSION")),
        ProgramUpdateStatus::Checking => "Проверяю обновления на GitHub…".to_string(),
        ProgramUpdateStatus::NotConfigured => {
            "Репозиторий обновлений не настроен — укажите PROGRAM_RELEASES_LATEST в updater.rs".to_string()
        }
        ProgramUpdateStatus::NoReleases => {
            "На GitHub-репозитории релизов пока нет — обновление станет доступно после публикации первого релиза".to_string()
        }
        ProgramUpdateStatus::UpToDate => {
            format!("Установлена последняя версия v{}", env!("CARGO_PKG_VERSION"))
        }
        ProgramUpdateStatus::Available(info) => {
            // Show the size of the asset THIS copy's install type actually
            // downloads (the setup installer for an owned install, the bare exe
            // for a build-tree copy), so the figure matches the handoff rather
            // than the other asset's size.
            let size_bytes = applicable_update_size(info, is_owned_install());
            let size = if size_bytes > 0 {
                format!(", {:.1} МБ", size_bytes as f64 / 1_048_576.0)
            } else {
                String::new()
            };
            format!(
                "Доступна версия {} (сейчас v{}{})",
                info.version, info.current_version, size
            )
        }
        ProgramUpdateStatus::Error(e) => format!("Ошибка: {}", e),
    };
    let program_update_control = if matches!(s.program_update_status, ProgramUpdateStatus::Available(_)) {
        Button::new("Установить и перезапустить")
            .tone(ButtonTone::Primary)
            .size(ButtonSize::Small)
            .key("install-program-update")
            .help("Заменить исполняемый файл и перезапустить приложение")
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                // Kick off the async download (#1); drain_program_apply finalizes
                // — installer handoff for an owned copy, swap+relaunch for a dev
                // copy. Only an immediate refusal toasts here.
                if let Err(e) = s.begin_program_update() {
                    s.toasts.push(Toast::danger("Ошибка обновления программы").description(e), tx);
                }
                tx.instant();
            })
            .build(p)
    } else {
        Button::new("Проверить")
            .tone(ButtonTone::Neutral)
            .size(ButtonSize::Small)
            .key("check-program-update")
            .disabled(matches!(s.program_update_status, ProgramUpdateStatus::Checking))
            .help("Проверить обновления приложения на GitHub")
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                s.check_program_update();
                tx.instant();
            })
            .build(p)
    };

    let mut program_section = SettingsSection::new("program", "Программа")
        .row(
            SettingsRow::new("theme", "Тема оформления")
                .description(theme_desc)
                .control(theme_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("startup-page", "Стартовая страница")
                .description("Какой раздел открывается при запуске: «Стартовая» — всегда «Служба»; «Последняя открытая» — раздел, открытый перед выходом из приложения")
                .control(startup_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("program-update", "Обновление программы")
                .description(program_update_desc)
                .control(program_update_control)
                .build(p),
        );
    #[cfg(windows)]
    {
        // «Windows 11 Style» (Fluent / Mica): the hot-toggle the ТЗ asks for — the
        // DWM backdrop attribute flips through Rune (`Tx::set_window_backdrop`), the
        // view swaps to the translucent palettes on the next frame, and the window's
        // HWND is never recreated (it is created transparent from the start; see
        // main.rs). Below Windows 11 22H2 the backdrop never activates and the view
        // keeps the standard opaque theme on its own — the safe fallback.
        program_section = program_section
            .row(
                SettingsRow::new("win11-style", "Стиль Windows 11 (Mica)")
                    .description("Полупрозрачный фон в стиле Fluent: системный материал Mica виден сквозь titlebar, сайдбар и панель окна. Требует Windows 11 22H2 или новее — на других версиях Windows эффект не включается")
                    .switch_tx(s.win11_style, |s: &mut AppState, next: bool, tx: &mut Tx| {
                        s.win11_style = next;
                        tx.set_window_backdrop(crate::win11::requested_backdrop(next));
                        if s.sound_effects_enabled {
                            s.ui_sound(UiSound::Invoke);
                        }
                        s.save_settings();
                        tx.instant();
                    })
                    .build(p),
            )
            .row(
                SettingsRow::new("sound-effects", "Звуковые эффекты")
                    .description("Звук при кликах, переключателях и открытии диалогов")
                    .control(
                        Switch::new(s.sound_effects_enabled)
                            .web()
                            .key("toggle-sound-effects")
                            .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
                                s.sound_effects_enabled = !s.sound_effects_enabled;
                                if s.sound_effects_enabled {
                                    s.ui_sound(UiSound::Invoke);
                                }
                                tx.instant();
                            })
                            .build(p.k),
                    )
                    .build(p),
            )
            .row(
                SettingsRow::new("test-sound", "Проверка звука")
                    .description("Воспроизвести системный звук уведомления")
                    .control(
                        Button::new("Проверить звук")
                            .tone(ButtonTone::Neutral)
                            .size(ButtonSize::Small)
                            .key("test-sound")
                            .help("Воспроизвести системный звук уведомления")
                            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                                if s.sound_effects_enabled {
                                    s.ui_sound(UiSound::Invoke);
                                }
                                // Системный уведомляющий звук — не гейтится на
                                // настройке, чтобы пользователь услышал проверку.
                                if let Some(snd) = s.sound_service.as_ref() {
                                    let _ = snd.play_notification();
                                }
                                tx.instant();
                            })
                            .build(p),
                    )
                    .build(p),
            );
    }

    // Программное самообновление через rune-update (владелец установки setup.exe):
    // Check → Download → Ready → «Перезапустить и установить». Автопроверка при
    // старте (~45 с), тост «доступно обновление», install-on-quit.
    #[cfg(windows)]
    let self_update_section = build_program_self_update_section(s, p);

    // List editing actions
    let edit_general_btn = action_btn("edit-general", "Редактировать general", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::General));
    let edit_exclude_btn = action_btn("edit-exclude", "Редактировать exclude", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::Exclude));
    let edit_ipset_btn = action_btn("edit-ipset", "Редактировать ipset", ButtonTone::Neutral, |s: &mut AppState| s.begin_edit(EditingList::Ipset));
    let reload_lists_btn = action_btn("reload-lists", "Перечитать списки", ButtonTone::Primary, |s: &mut AppState| s.reload_lists());

    // List refresh actions — toasts carry the outcome (the legacy generic
    // status line is gone; these used to write to it silently)
    let update_ipset_btn = Button::new("Обновить IPSet")
        .tone(ButtonTone::Neutral)
        .key("update-ipset")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.update_ipset_list() {
                Ok(()) => { s.toasts.push(Toast::success("IPSet обновлён"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка обновления IPSet").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);
    let update_hosts_btn = Button::new("Обновить hosts")
        .tone(ButtonTone::Neutral)
        .key("update-hosts")
        .help("Записывает управляемые записи hosts (Telegram web, Discord voice); нужны права администратора")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.update_hosts_file() {
                Ok(()) => { s.toasts.push(Toast::success("hosts обновлён"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка обновления hosts").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    // List contents are no longer rendered inline (the read-only displays and
    // the inline editor crowded the page); editing happens in the modal mounted
    // by `mount_list_editor_modal` (see main.rs), opened by the buttons below.

    // The event journal: the old standalone Логи page, now a settings section —
    // the journal is a settings concern, not a navigation item.
    let clear_logs_btn = Button::new("Очистить журнал")
        .tone(ButtonTone::Danger)
        .key("clear-logs")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.clear_logs();
            tx.instant();
        })
        .build(p);

    let copy_logs_btn = Button::new("Копировать журнал")
        .tone(ButtonTone::Neutral)
        .key("copy-logs")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            match s.copy_logs_to_clipboard() {
                Ok(_) => { s.toasts.push(Toast::success("Журнал скопирован"), tx); }
                Err(e) => { s.toasts.push(Toast::danger("Ошибка копирования").description(e), tx); }
            }
            tx.instant();
        })
        .build(p);

    let logs_text = if s.logs.is_empty() {
        "Журнал пуст".to_string()
    } else {
        s.logs.join("\n")
    };

    let logs_display = col()
        .key("logs-display")
        .w_full()
        // Adaptive: grows with a stretched window, clamped.
        .h((win.1 * 0.22).clamp(140.0, 340.0))
        .fill(t.bg)
        .radius(6.0)
        .px(12.0)
        .py(8.0)
        .scroll(ScrollSpec::default())
        .child(
            text(&logs_text)
                .font(type_::BODY)
                .color(t.text)
                .wrap()
        );

    // Lists and the journal fold behind animated disclosures (the AppWatch
    // settings pattern on the design layer's own spring): summaries carry the
    // state while closed ("3 файла", "Записей: N"), the old sections' content
    // becomes the fold's rows.
    let lists_disclosure = SettingsDisclosure::new("lists-fold", "Списки", s.lists_open)
        .icon(&icons::FILE_DOCUMENT)
        .summary("3 файла")
        .on_toggle(|s: &mut AppState| s.lists_open = !s.lists_open)
        .row(
            SettingsRow::new("lists-info", "Файлы списков")
                .description("list-general.txt, list-exclude.txt, ipset-all.txt — кнопка «Редактировать» открывает окно правки; файлы хранятся в lists/ рядом с приложением")
                .build(p),
        )
        .row(
            row()
                .key("lists-edit-row")
                .w_full()
                .gap(12.0)
                .px(16.0)
                .py(10.0)
                .child(edit_general_btn)
                .child(edit_exclude_btn)
                .child(edit_ipset_btn),
        )
        .row(
            row()
                .key("lists-refresh-row")
                .w_full()
                .gap(12.0)
                .px(16.0)
                .py(10.0)
                .child(reload_lists_btn)
                .child(update_ipset_btn)
                .child(update_hosts_btn),
        )
        .build(p);

    let logs_disclosure = SettingsDisclosure::new("logs-fold", "Журнал событий", s.logs_open)
        .icon(&icons::BULLET_LIST)
        .summary(format!("Записей: {}", s.logs.len()))
        .on_toggle(|s: &mut AppState| s.logs_open = !s.logs_open)
        .row(
            col()
                .key("logs-display-row")
                .w_full()
                .px(16.0)
                .py(10.0)
                .child(logs_display),
        )
        .row(
            row()
                .key("logs-actions-row")
                .w_full()
                .gap(12.0)
                .px(16.0)
                .py(10.0)
                .child(clear_logs_btn)
                .child(copy_logs_btn),
        )
        .build(p);

    let settings_root = col()
        .gap(16.0)
        .child(build_loading_indicator(s, p, t))
        .child(build_error_message(s, p, t))
        .child(program_section.build(p));
    #[cfg(windows)]
    let settings_root = settings_root.child(self_update_section);
    settings_root
        .child(filters_section.build(p))
        .child(doh_section.build(p))
        .child(build_binary_updates_section(s, p, t))
        .child(build_active_fakes_section(s, p, layer))
        .child(lists_disclosure)
        .child(logs_disclosure)
}

/// The active fake blobs section — the original's "Replace Active Fakes"
/// (service.bat:978-1088). Each row shows which candidate .bin currently backs
/// the active blob (SHA256 match) and offers a picker that swaps it: the new
/// pattern takes effect on the next strategy start or service reinstall. Lives
/// next to the binary updates — both maintain `bin/`.
fn build_active_fakes_section(s: &AppState, p: Paint, layer: &mut Vec<El>) -> El {
    let options: Vec<PickerOption> = s
        .fakes
        .candidates
        .iter()
        .map(|name| PickerOption::new(name.clone(), name.clone()))
        .collect();

    // The Inline listbox caps at 360 px and the long .bin names
    // ("tls_clienthello_www_google_com_3.bin" — 36 chars) got clipped there.
    // Measure the longest label in its own type — the same call the design
    // layer uses for its label columns — and size the listbox to it exactly:
    // wide enough for the full name, no wider (a per-character estimate came
    // out visibly too wide). Chrome: row padding + gap + check column + list
    // padding + a hair of shaping safety.
    let row_title_style = p.row_title();
    let mut widest = 0.0f32;
    for o in &options {
        widest = widest.max(rune::text::measure(&o.label, &[], row_title_style, None).0);
    }
    let list_min_w = (widest + 56.0).clamp(200.0, 760.0);

    let fake_row = |key: &'static str, title: &'static str, discord: bool, current: Option<&str>, picker_state: &anomaly_rune_ui::PickerState, p: Paint, layer: &mut Vec<El>| -> El {
        let description = match current {
            Some(name) => format!("Текущий: {} — выберите другой файл, чтобы заменить", name),
            None => "Текущее содержимое не совпадает ни с одним .bin (своё или отсутствует)".to_string(),
        };
        let picker = Picker::new(
            format!("{}-fake-picker", key),
            &options,
            current,
            picker_state,
            move |s: &mut AppState| if discord { &mut s.discord_fake_picker } else { &mut s.game_fake_picker },
        )
        .style(anomaly_rune_ui::PickerStyle::Inline)
        .min_width(list_min_w)
        .label(title)
        .placeholder(if options.is_empty() { "Нет .bin в bin/" } else { "Заменить на..." })
        .on_choose(move |s: &mut AppState, id: &str, tx: &mut Tx| {
            match s.replace_active_fake(discord, id) {
                Ok(()) => {
                    s.toasts.push(
                        Toast::success(format!("Активный фейк {} заменён на {}", title, id)),
                        tx,
                    );
                }
                Err(e) => {
                    s.toasts.push(Toast::danger("Ошибка замены фейка").description(e), tx);
                }
            }
        })
        .build(p, layer);
        SettingsRow::new(key, title)
            .description(description)
            .control(picker)
            .build(p)
    };

    let refresh_btn = Button::new("Обновить список")
        .tone(ButtonTone::Ghost)
        .size(ButtonSize::Small)
        .key("refresh-fakes")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.refresh_fakes();
            tx.instant();
        })
        .build(p);

    SettingsDisclosure::new("active-fakes-fold", "Активные фейки", s.fakes_open)
        .icon(&icons::EYE)
        .summary("Discord UDP · GameFilter UDP")
        .on_toggle(|s: &mut AppState| s.fakes_open = !s.fakes_open)
        .row(fake_row(
            "discord-fake",
            "Discord UDP",
            true,
            s.fakes.discord_current.as_deref(),
            &s.discord_fake_picker,
            p,
            layer,
        ))
        .row(fake_row(
            "game-fake",
            "GameFilter UDP",
            false,
            s.fakes.game_current.as_deref(),
            &s.game_fake_picker,
            p,
            layer,
        ))
        .row(
            row()
                .key("refresh-fakes-row")
                .w_full()
                .px(16.0)
                .py(10.0)
                .child(refresh_btn),
        )
        .build(p)
}

/// The strategy test panel: test-kind and scope pickers, the run's status
/// line, start/cancel buttons, and the live output / finished report. The
/// native port of the original's interactive `utils/test zapret.ps1` menus —
/// the service and the app's own strategy are switched off for the run and
/// restored after it (see `AppState::start_strategy_tests`).
fn build_strategy_tests_panel(s: &AppState, p: Paint, t: rune::tok::Theme, win: (f32, f32)) -> El {
    let kind_segmented = Segmented::new(
        "test-kind",
        &[TestKind::Standard.label(), TestKind::Dpi.label()],
        Some(s.test_kind.index()),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.test_kind = TestKind::from_index(index);
        tx.instant();
    })
    .build(p);

    let scope_segmented = Segmented::new(
        "test-scope",
        &["Все стратегии", "Выбранная стратегия"],
        Some(s.test_scope as usize),
    )
    .on_pick(|s: &mut AppState, index, tx: &mut Tx| {
        s.test_scope = index as u8;
        tx.instant();
    })
    .build(p);

    // Status: the live progress line while running, the report summary after,
    // an idle hint before the first run.
    let status_desc = if s.test_running {
        match &s.test_progress {
            Some(progress) => format!(
                "[{}/{}] {} — {}",
                progress.index, progress.total, progress.config, progress.stage
            ),
            None => "Запуск...".to_string(),
        }
    } else if let Some(report) = &s.test_report {
        let path = report
            .report_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "не сохранён".to_string());
        format!(
            "Проверено {} из {} конфигураций (целей: {}). Лучшая стратегия: {}. Отчёт: {}",
            report.tested_configs,
            report.selected_configs,
            report.targets_count,
            report.best_strategy.as_deref().unwrap_or("нет"),
            path
        )
    } else {
        "Тесты не запускались. Служба и активная стратегия на время теста останавливаются и запускаются обратно".to_string()
    };

    let tests_section = SettingsSection::new("strategy-tests", "Проверка стратегий")
        .row(
            SettingsRow::new("test-kind-row", "Тип теста")
                .description("Стандартные: HTTP/1.1 + TLS 1.2/1.3 + ping по целям из utils/targets.txt. DPI: замер «freeze» на 16-20 КБ по suite dpi-checkers")
                .control(kind_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("test-scope-row", "Конфигурации")
                .description("Все general*.bat рядом с приложением, или только выбранная на странице «Стратегии»")
                .control(scope_segmented)
                .build(p),
        )
        .row(
            SettingsRow::new("test-status-row", "Статус")
                .description(status_desc)
                .build(p),
        );

    let start_btn = Button::new("Запустить тесты")
        .tone(ButtonTone::Primary)
        .key("start-strategy-tests")
        .disabled(s.test_running)
        .help("Прогнать тесты по конфигурациям (несколько минут; отмена доступна)")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            // Refusals (no admin rights, no configs) surface as a toast right
            // where the user clicked — the diagnostics page's error callout sits
            // at the top of the scroll, out of sight from the panel.
            if let Err(e) = s.start_strategy_tests() {
                s.toasts
                    .push(Toast::danger("Тесты не запущены").description(e), tx);
            }
            tx.instant();
        })
        .build(p);

    let cancel_btn = Button::new("Отменить")
        .tone(ButtonTone::Danger)
        .key("cancel-strategy-tests")
        .disabled(!s.test_running)
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.cancel_strategy_tests();
            tx.instant();
        })
        .build(p);

    // Live output while running; the full report text once finished.
    let display_text = match &s.test_report {
        Some(report) => report.report_text.clone(),
        None => s.test_output.clone(),
    };
    let display = if display_text.is_empty() {
        el().key("no-tests-display")
    } else {
        col()
            .key("strategy-tests-display")
            .w_full()
            // Adaptive: grows with a stretched window, clamped.
            .h((win.1 * 0.28).clamp(200.0, 420.0))
            .fill(t.bg)
            .radius(6.0)
            .px(12.0)
            .py(8.0)
            .scroll(ScrollSpec::default())
            .child(
                text(&display_text)
                    .font(type_::BODY)
                    .color(t.text)
                    .wrap()
            )
    };

    // Live progress while the battery runs: determinate once the worker
    // reports [i/n], indeterminate until the first progress event lands.
    let progress_bar = if s.test_running {
        let frac = s
            .test_progress
            .as_ref()
            .map(|pr| pr.index as f32 / pr.total.max(1) as f32);
        let value_text = s
            .test_progress
            .as_ref()
            .map(|pr| format!("{}/{}", pr.index, pr.total))
            .unwrap_or_else(|| "…".to_string());
        rune_kit::Progress::new(frac)
            .label("Ход проверки")
            .show_value()
            .value_text(value_text)
            .essential(true)
            .build(p.k)
    } else {
        el().key("no-test-progress")
    };

    col()
        .gap(16.0)
        .child(tests_section.build(p))
        .child(progress_bar)
        .child(
            row()
                .gap(12.0)
                .child(start_btn)
                .child(cancel_btn)
        )
        .child(display)
}

/// Build the diagnostics section view
pub fn build_diagnostics_section(s: &AppState, p: Paint, t: rune::tok::Theme, win: (f32, f32)) -> El {
    let run_diagnostics_btn = Button::new("Запустить диагностику")
        .tone(ButtonTone::Primary)
        .key("run-diagnostics")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            // Success → a success toast (the report is on the page); failures
            // keep run_diagnostics' red callout with the failed-check count.
            let ok = s.run_diagnostics();
            if ok {
                s.toasts.push(Toast::success("Диагностика завершена успешно"), tx);
            }
            tx.instant();
        })
        .build(p);

    // Results after a run: the summary row, then one row per PROBLEM check with
    // the Russian cause+fix advice (problems are what the user acts on —
    // failures first, then warnings), then the passed checks as ONE compact
    // list of names. The full list stays visible without the 18-row wall, and
    // the raw output remains in the disclosure below.
    let results = s.diagnostics_report.as_ref().map(|report| {
        let total_ms: u128 = report.checks.iter().map(|c| c.duration_ms).sum();
        let (status, tone) = if report.failed_checks > 0 {
            (format!("провалено {}", report.failed_checks), Tone::Danger)
        } else if report.warned_checks > 0 {
            (format!("предупреждений {}", report.warned_checks), Tone::Warning)
        } else {
            ("все пройдены".to_string(), Tone::Success)
        };
        let mut section = SettingsSection::new("diag-results", "Итоги диагностики")
            .row(
                // Severity as a trailing pill (tag), the numbers as the row line:
                // `description` and `status` write the SAME line slot, so both
                // can't coexist — the pill carries the verdict, the line the detail.
                SettingsRow::new("diag-summary", "Результат")
                    .tag(StatusPill::new(status).tone(tone).compact(true).build(p))
                    .description(format!(
                        "Пройдено {} из {} проверок · суммарно {} мс",
                        report.passed_checks, report.total_checks, total_ms
                    ))
                    .build(p),
            );

        // Problem rows: name + severity pill + the Russian cause-and-fix advice.
        let mut problems = report
            .checks
            .iter()
            .filter(|c| !c.success || c.warn)
            .collect::<Vec<_>>();
        problems.sort_by_key(|c| c.success); // failures (false) before warnings (true)
        for (i, check) in problems.iter().enumerate() {
            let (label, ctone) = if !check.success {
                ("провалена", Tone::Danger)
            } else {
                ("предупреждение", Tone::Warning)
            };
            let advice = crate::diagnostics::problem_advice(&check.name)
                .unwrap_or("Подробности — в «Подробном выводе» ниже.");
            let mut row = SettingsRow::new(format!("diag-problem-{}", i), check.name.clone())
                .tag(StatusPill::new(label).tone(ctone).compact(true).build(p))
                .description(advice);
            // DoH has its own two-way control (Settings + dedicated modal); the
            // problem row opens the enable side of it.
            if check.name == "Secure DNS (DoH)" {
                row = row.control(
                    Button::new("Настроить DoH")
                        .tone(ButtonTone::Neutral)
                        .size(ButtonSize::Small)
                        .key(format!("doh-fix-{}", i))
                        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                            s.pending_doh = Some(DohAction::Enable);
                            tx.instant();
                        })
                        .build(p),
                );
            } else if let Some(fix) = crate::fixes::available(&check.name) {
                // One-click fix behind a confirmation modal. Multi-service
                // fixes pre-fill the checkbox list with every discovered
                // service so the user can deselect before applying. Discovery
                // (`sc query`) runs at CLICK time — never during the view
                // build, which happens every frame.
                row = row.control(
                    Button::new("Быстрое исправление")
                        .tone(ButtonTone::Neutral)
                        .size(ButtonSize::Small)
                        .key(format!("quick-fix-{}", i))
                        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                            let discovered =
                                crate::fixes::discovered_services(&fix.check);
                            s.pending_fix_discovered = discovered.clone();
                            s.pending_fix_services = discovered; // all pre-checked
                            s.pending_fix = Some(fix.clone());
                            tx.instant();
                        })
                        .build(p),
                );
            }
            section = section.row(row.build(p));
        }

        // The passed checks as one compact list of names.
        let passed = report
            .checks
            .iter()
            .filter(|c| c.success && !c.warn)
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>();
        if !passed.is_empty() {
            section = section.row(
                SettingsRow::new("diag-passed", format!("Пройдено ({})", passed.len()))
                    .description(passed.join(" · "))
                    .build(p),
            );
        }
        section.build(p)
    });

    // The raw detailed report — folded behind a disclosure (it used to be the
    // whole page); the box keeps its scroll, the fold keeps the page short.
    let raw = s.diagnostics_report.as_ref().map(|report| {
        SettingsDisclosure::new("diag-raw-fold", "Подробный вывод", s.diag_raw_open)
            .icon(&icons::CODE_LINES)
            .summary(format!("{} проверок", report.total_checks))
            .on_toggle(|s: &mut AppState| s.diag_raw_open = !s.diag_raw_open)
            .row(
                col()
                    .key("diag-raw-row")
                    .w_full()
                    .px(16.0)
                    .py(10.0)
                    .child(
                        col()
                            .key("diagnostics-display")
                            .w_full()
                            // Adaptive: grows with a stretched window, clamped.
                            .h((win.1 * 0.38).clamp(240.0, 520.0))
                            .fill(t.bg)
                            .radius(6.0)
                            .px(12.0)
                            .py(8.0)
                            .scroll(ScrollSpec::default())
                            .child(
                                text(&s.diagnostics_output)
                                    .font(type_::BODY)
                                    .color(t.text)
                                    .wrap(),
                            ),
                    ),
            )
            .build(p)
    });

    let diagnostics_section = SettingsSection::new("diagnostics", "Системные проверки")
        .row(
            SettingsRow::new("diagnostics-info", "Проверки")
                .description("18 проверок только для чтения (BFE, прокси, TCP timestamps, Adguard, Killer, Intel, Check Point, SmartByte, пути, OneDrive, WinDivert, VPN, DNS, hosts, конфликтующие обходы) — только отчёт, без изменений системы")
                .build(p),
        );

    col()
        .gap(16.0)
        .child(build_loading_indicator(s, p, t))
        .child(build_error_message(s, p, t))
        .child(diagnostics_section.build(p))
        .child(run_diagnostics_btn)
        .children(results)
        .children(raw)
        // The strategy test battery lives here too (moved from «Стратегии»):
        // system checks and strategy batteries are one «проверки» concern, and
        // the page is named for both («Диагностика и тесты»).
        .child(build_strategy_tests_panel(s, p, t, win))
}

/// Build binary updates section
fn build_binary_updates_section(s: &AppState, p: Paint, t: rune::tok::Theme) -> El {
    let check_updates_btn = Button::new("Проверить обновления")
        .tone(ButtonTone::Primary)
        .key("check-binary-updates")
        .help("Проверить наличие обновлений для бинарников zapret")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.ui_sound(UiSound::Invoke);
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

    let status_text: String = match &s.update_check_status {
        crate::updater::UpdateCheckStatus::Idle => "Не проверялось".to_string(),
        crate::updater::UpdateCheckStatus::Checking => "Проверяется...".to_string(),
        crate::updater::UpdateCheckStatus::UpToDate => "Все актуально".to_string(),
        crate::updater::UpdateCheckStatus::UpdateAvailable(updates) => {
            format!("Доступно: {}", updates.len())
        },
        crate::updater::UpdateCheckStatus::Error(e) => {
            format!("Ошибка: {}", e)
        },
    };

    // The startup auto-check switch lives with the updates it controls (it
    // used to sit orphaned in the lists cluster).
    let auto_update_switch = Switch::new(s.auto_update_enabled)
        .web()
        .key("toggle-auto-update")
        .label("Автообновление")
        .description("Проверять обновления бинарников при запуске приложения")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.toggle_auto_update();
            tx.instant();
        })
        .build(p.k);

    // Animated disclosure fold (AppWatch's settings pattern, on the design
    // layer's own spring): the summary carries the check status while closed,
    // so the result is visible without opening it; the rows keep the old
    // section's content.
    let mut disclosure = SettingsDisclosure::new(
        "binary-updates-fold",
        "Обновления бинарников",
        s.updates_open,
    )
    .icon(&icons::OUTLINE_LIST_CHANGELOG)
    .summary(status_text.clone())
    .on_toggle(|s: &mut AppState| s.updates_open = !s.updates_open)
    .row(
        SettingsRow::new("update-status", "Статус")
            .description(status_text)
            .build(p),
    )
    .row(
        SettingsRow::new("auto-update", "Автообновление")
            .description("Фоновая проверка при запуске; результат — в статусе и журнале")
            .control(auto_update_switch)
            .build(p),
    )
    .row(
        row()
            .key("check-updates-row")
            .w_full()
            .px(16.0)
            .py(10.0)
            .child(check_updates_btn),
    );
    if !s.available_updates.is_empty() {
        disclosure = disclosure.row(updates_list);
    }
    disclosure.build(p)
}

/// Программное самообновление через `rune-update` (владелец установки setup.exe):
/// Check → Download (прогресс-бар) → Ready → «Перезапустить и установить».
/// Показывает фазу сервиса, кнопку проверки, при Ready — кнопку установки, а
/// также переключатель install-on-quit.
#[cfg(windows)]
fn build_program_self_update_section(s: &AppState, p: Paint) -> El {
    let mirror = s.updater.as_ref().map(|u| u.mirror());
    let phase = mirror.as_ref().map(|m| m.phase);
    let version = mirror.as_ref().and_then(|m| m.version.clone()).unwrap_or_default();

    let status_desc = match phase {
        Some(UpdatePhase::Idle) => "Не проверялось".to_string(),
        Some(UpdatePhase::Checking) => "Проверяю обновления на GitHub…".to_string(),
        Some(UpdatePhase::UpToDate) => {
            format!("Установлена последняя версия v{}", env!("CARGO_PKG_VERSION"))
        }
        Some(UpdatePhase::Ready) => {
            if version.is_empty() {
                "Обновление готово к установке".to_string()
            } else {
                format!("Доступна версия {version}")
            }
        }
        Some(UpdatePhase::DownloadRequired) => {
            "Требуется скачивание setup.exe вручную (GitHub → Releases)".to_string()
        }
        Some(UpdatePhase::Downloading) => "Скачивание обновления…".to_string(),
        Some(UpdatePhase::Installing) => "Установка обновления…".to_string(),
        Some(UpdatePhase::Installed) => {
            "Обновление будет применено при следующем запуске".to_string()
        }
        Some(UpdatePhase::Error) => "Ошибка проверки обновлений".to_string(),
        Some(UpdatePhase::Starting | UpdatePhase::Disabled) => "Готов к проверке".to_string(),
        None => "Сервис обновлений недоступен (не-Windows или headless)".to_string(),
    };

    let check_btn = Button::new("Проверить обновления")
        .tone(ButtonTone::Neutral)
        .size(ButtonSize::Small)
        .key("check-program-update-service")
        .disabled(matches!(phase, Some(UpdatePhase::Checking)))
        .help("Проверить обновления приложения через rune-update (latest.json)")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.ui_sound(UiSound::Invoke);
            if let Some(u) = s.updater.as_mut() {
                u.manual_check();
            }
            tx.instant();
        })
        .build(p);

    let install_btn = if matches!(phase, Some(UpdatePhase::Ready)) {
        Button::new("Перезапустить и установить")
            .tone(ButtonTone::Primary)
            .size(ButtonSize::Small)
            .key("install-program-update-service")
            .help("Перезапустить приложение и применить загруженное обновление")
            .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                if let Some(u) = s.updater.as_mut() {
                    u.manual_install();
                }
                tx.instant();
            })
            .build(p)
    } else {
        el().key("no-install-btn")
    };

    let quit_switch = Switch::new(s.install_on_quit)
        .web()
        .key("toggle-install-on-quit")
        .label("Установка при выходе")
        .description("Применять загруженное обновление программы при выходе из приложения")
        .on_toggle_tx(|s: &mut AppState, tx: &mut Tx| {
            s.install_on_quit = !s.install_on_quit;
            if let Some(u) = s.updater.as_mut() {
                u.set_install_on_quit(s.install_on_quit);
            }
            tx.instant();
        })
        .build(p.k);

    let progress = if matches!(phase, Some(UpdatePhase::Downloading)) {
        let frac = mirror
            .as_ref()
            .and_then(|m| m.progress)
            .unwrap_or(0.0);
        rune_kit::Progress::new(Some(frac))
            .label("Скачивание")
            .show_value()
            .essential(true)
            .build(p.k)
    } else {
        el().key("no-self-update-progress")
    };

    SettingsSection::new("program-self-update", "Самообновление программы")
        .row(
            SettingsRow::new("self-update-status", "Статус")
                .description(status_desc)
                .build(p),
        )
        .row(
            SettingsRow::new("self-update-progress", "Прогресс")
                .control(progress)
                .build(p),
        )
        .row(
            row()
                .key("self-update-actions")
                .w_full()
                .gap(12.0)
                .px(16.0)
                .py(10.0)
                .child(check_btn)
                .child(install_btn),
        )
        .row(
            SettingsRow::new("install-on-quit", "Install-on-quit")
                .control(quit_switch)
                .build(p),
        )
        .build(p)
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
            // Kick off the async apply (#1): the loading indicator renders on
            // the next frame and drain_binary_apply toasts the outcome. Only an
            // immediate refusal (bad index) toasts here.
            if let Err(e) = s.begin_binary_update(idx) {
                s.toasts.push(Toast::danger("Ошибка обновления").description(e), tx);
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

/// Mount the list-editing modal while a list is open for editing (`begin_edit`
/// set `editing_list`). A wide dialog with a multi-line editor bound to the
/// shared `editing_buffer` and Save/Cancel in the footer; the read-only inline
/// displays it replaces keep the Settings page uncluttered. Closing the sheet
/// (Escape) cancels; the backdrop does not dismiss, so edits are never lost by
/// a stray click.
pub fn mount_list_editor_modal(s: &AppState, p: Paint, layer: &mut Vec<El>) {
    if s.editing_list == EditingList::None {
        return;
    }
    let (file, description) = match s.editing_list {
        EditingList::General => (
            "list-general.txt",
            "Правила обхода для всего трафика — по одному правилу (диапазон IP, домен, порт) на строку.",
        ),
        EditingList::Exclude => (
            "list-exclude.txt",
            "Домены и адреса, исключённые из обхода — по одному на строку.",
        ),
        EditingList::Ipset => (
            "ipset-all.txt",
            "IP-наборы для IPSet Filter — по одному на строку.",
        ),
        EditingList::None => return,
    };

    // The kit's multi-line field: Return inserts a newline (this is a document,
    // not a chat composer), it fills the dialog and scrolls past a fixed height.
    let editor = rune_kit::TextArea::new(&s.editing_buffer)
        .rows(16)
        .max_height(400.0)
        .scroll_bar(true)
        .width(None)
        .return_inserts_newline(true)
        .placeholder("Одно правило на строку")
        .on_edit(|s: &mut AppState| &mut s.editing_buffer)
        .build(p.k)
        .key("list-editor-area");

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

    let panel = ModalPanel::new("list-editor", format!("Редактирование: {}", file), ModalWidth::Wide)
        .description(description)
        .body(editor)
        .button(cancel_btn)
        .button(save_btn)
        .build(p);

    ModalSheet::new("list-editor-sheet", panel)
        .bounds(ScrimBounds::Window)
        .click_outside(false)
        .on_close(|s: &mut AppState| {
            s.cancel_edit();
        })
        .mount(p, layer);
}

/// Mount the strategy chooser modal (opened by «Выбрать стратегию»): the search
/// field + the full *.bat list that used to live inline on the page. A click on
/// a row selects the strategy and closes the modal — the page behind then shows
/// the selection's command line. `win` is the live window size, so the list
/// grows with a stretched window (adaptive height, clamped).
pub fn mount_strategy_picker_modal(s: &AppState, p: Paint, layer: &mut Vec<El>, win: (f32, f32)) {
    if !s.strategy_picker_open {
        return;
    }

    let search = rune_kit::TextInput::new(&s.strategy_filter)
        .plain()
        .placeholder("Поиск стратегии…")
        .label("Поиск стратегии")
        .leading_icon(p.k.glyph.search)
        .leading_icon_size(14.0)
        .width(None)
        .on_edit(|s: &mut AppState| &mut s.strategy_filter)
        .build(p.k);

    // One row per strategy — the selected one gets a check mark and the pressed
    // fill, an unreadable command line stays listed with a warning mark. Rows
    // sit directly on the panel (no inner box), as the shell's own lists do.
    let c = &p.k.c;
    let filtered = s.filtered_strategies();
    let list_h = (win.1 - 300.0).clamp(300.0, 560.0);
    let mut list = col()
        .key("strategy-picker-modal")
        .w_full()
        .h(list_h)
        .gap(2.0)
        .scroll(ScrollSpec::default());
    if filtered.is_empty() {
        list = list.child(
            text(if s.strategies.is_empty() {
                "Стратегии не найдены — *.bat должны лежать рядом с приложением"
            } else {
                "Ничего не найдено — измените запрос"
            })
            .font(type_::BODY)
            .color(c.text_muted)
            .px(8.0)
            .py(8.0),
        );
    }
    for st in filtered {
        let selected = s.selected_strategy.as_deref() == Some(st.name.as_str());
        let name = st.name.clone();
        let broken = st.args.is_empty();
        let row_name = name.clone();
        let leading = if selected {
            icon(&icons::CHECK, 15.0).color(c.icon_accent)
        } else if broken {
            icon(&icons::WARNING, 15.0).color(p.warning())
        } else {
            el().size(15.0, 15.0).a11y_hidden()
        };
        let mut item = row()
            .key(format!("strategy-{}", name))
            .role("button")
            .label(row_name.clone())
            .w_full()
            .h(32.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(6.0)
            .fill(if selected { c.pressed } else { Color::TRANSPARENT })
            .hover(c.hover)
            .on_press(move |s: &mut AppState, tx: &mut Tx| {
                s.selected_strategy = Some(row_name.clone());
                s.strategy_picker_open = false; // selecting closes the chooser
                tx.instant();
            })
            .child(leading.a11y_hidden())
            .child(
                text(name)
                    .font(type_::BODY)
                    .color(if selected { c.text_base } else { c.text_muted })
                    .grow(1.0)
                    .truncate(),
            );
        if broken {
            item = item.child(text("нет команды").font(type_::BODY).color(c.text_muted));
        }
        list = list.child(item);
    }

    let body = col()
        .key("strategy-picker-body")
        .w_full()
        .gap(10.0)
        .child(search)
        .child(list);

    let cancel_btn = Button::new("Отмена")
        .tone(ButtonTone::Ghost)
        .key("picker-cancel")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.strategy_picker_open = false;
            tx.instant();
        })
        .build(p);

    let panel = ModalPanel::new("strategy-picker", "Выбор стратегии", ModalWidth::Wide)
        .description("Поиск и выбор стратегии обхода — список *.bat рядом с приложением; клик по строке выбирает стратегию и закрывает окно")
        .body(body)
        .button(cancel_btn)
        .build(p);

    ModalSheet::new("strategy-picker-sheet", panel)
        .bounds(ScrimBounds::Window)
        .click_outside(true)
        .on_close(|s: &mut AppState| {
            s.strategy_picker_open = false;
        })
        .mount(p, layer);
}

/// Mount the quick-fix confirmation modal: exactly what will run (commands and
/// side effects), an admin warning when the app isn't elevated, and Apply —
/// which runs the fix and immediately re-runs the diagnostics so the results
/// tell whether it worked.
pub fn mount_quick_fix_modal(s: &AppState, p: Paint, layer: &mut Vec<El>) {
    let Some(fix) = s.pending_fix.clone() else {
        return;
    };
    let mut description = fix.explanation.to_string();
    if fix.needs_admin && !s.is_admin {
        description.push_str(
            "\n\nПриложение запущено не от администратора — команда, скорее всего, завершится отказом в доступе. Нажмите «Повысить права» в верхней панели, дождитесь перезапуска и повторите исправление.",
        );
    }

    let cancel_btn = Button::new("Отмена")
        .tone(ButtonTone::Ghost)
        .key("quick-fix-cancel")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.pending_fix = None;
            s.pending_fix_services.clear();
            s.pending_fix_discovered.clear();
            tx.instant();
        })
        .build(p);

    let apply_btn = Button::new("Применить")
        .tone(ButtonTone::Primary)
        .key("quick-fix-apply")
        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
            s.pending_fix = None;
            s.pending_fix_discovered.clear();
            // Take the selection out before clearing it; single-command fixes
            // ignore it.
            let selected = std::mem::take(&mut s.pending_fix_services);
            match crate::fixes::apply_selection(&fix.check, &selected) {
                Ok(result) => {
                    s.toasts.push(Toast::success(format!("Исправление: {}", result)), tx);
                    // Re-run the diagnostics so the results reflect reality.
                    s.run_diagnostics();
                }
                Err(e) => {
                    s.toasts
                        .push(Toast::danger("Исправление не сработало").description(e), tx);
                }
            }
            tx.instant();
        })
        .build(p);

    let mut panel = ModalPanel::alert(
        "quick-fix",
        format!("Быстрое исправление: {}", fix.title),
        ModalWidth::Medium,
    )
    .description(description);

    // Multi-service fixes: list the discovered services as checkboxes (all
    // pre-checked) so the user chooses what the fix touches. The rows reuse
    // the strategy-chooser pattern — a check mark on the pressed fill — and
    // carry the aria-checked state for screen readers. The list stays visible
    // even with nothing checked (unchecking the last service must not make the
    // list vanish); "Применить" then refuses with «не выбраны».
    if fix.multi_service {
        let c = &p.k.c;
        // Render from the DISCOVERED list (stable rows); the checked state is
        // membership in the selection. Unchecking never removes a row.
        let services = s.pending_fix_discovered.clone();
        let mut list = col()
            .key("quick-fix-services")
            .w_full()
            .gap(2.0);
        list = list.child(
            text("Службы, которые будут затронуты — отметьте нужные:")
                .font(type_::BODY)
                .color(c.text_muted)
                .px(8.0)
                .pb(4.0),
        );
        if services.is_empty() {
            list = list.child(
                text("Службы не найдены — применять нечего")
                    .font(type_::BODY)
                    .color(c.text_muted)
                    .px(8.0)
                    .py(6.0),
            );
        }
        for svc in &services {
            let checked = s.pending_fix_services.iter().any(|x| x == svc);
            let name = svc.clone();
            let toggle_name = name.clone();
            let leading = if checked {
                icon(&icons::CHECK, 15.0).color(c.icon_accent)
            } else {
                el().size(15.0, 15.0).a11y_hidden()
            };
            list = list.child(
                row()
                    .key(format!("quick-fix-svc-{}", name))
                    .role("checkbox")
                    .checked(checked)
                    .label(name.clone())
                    .w_full()
                    .h(30.0)
                    .px(10.0)
                    .gap(8.0)
                    .center_y()
                    .radius(6.0)
                    .fill(if checked { c.pressed } else { Color::TRANSPARENT })
                    .hover(c.hover)
                    .on_press(move |s: &mut AppState, tx: &mut Tx| {
                        if let Some(pos) =
                            s.pending_fix_services.iter().position(|x| x == &toggle_name)
                        {
                            s.pending_fix_services.remove(pos);
                        } else {
                            s.pending_fix_services.push(toggle_name.clone());
                        }
                        tx.instant();
                    })
                    .child(leading.a11y_hidden())
                    .child(
                        text(name)
                            .font(type_::BODY)
                            .color(if checked { c.text_base } else { c.text_muted })
                            .grow(1.0)
                            .truncate(),
                    ),
            );
        }
        panel = panel.body(list);
    }

    panel = panel.button(cancel_btn).button(apply_btn);

    ModalSheet::new("quick-fix-sheet", panel.build(p))
        .bounds(ScrimBounds::Window)
        .click_outside(true)
        .on_close(|s: &mut AppState| {
            s.pending_fix = None;
            s.pending_fix_services.clear();
            s.pending_fix_discovered.clear();
        })
        .mount(p, layer);
}

/// Mount the DoH confirmation modal: exactly what the enable/disable recipe
/// does (templates, interface DNS swap, the DohFlags registry writes, cache
/// flush), an admin warning when the app isn't elevated, and Apply — which
/// runs [`doh::enable`] / [`doh::disable`] and refreshes the cached status.
pub fn mount_doh_modal(s: &AppState, p: Paint, layer: &mut Vec<El>) {
    let Some(action) = s.pending_doh else {
        return;
    };
    let provider = doh::PROVIDERS[s.doh_provider.min(doh::PROVIDERS.len() - 1)];

    let (title, description, tone) = match action {
        DohAction::Enable => (
            format!("Включить DoH — {}", provider.name),
            format!(
                "Будет выполнено:\n\
                 1. Зарегистрирован DoH-шаблон провайдера: {} → {} (netsh dns add encryption).\n\
                 2. DNS-серверы активных физических интерфейсов заменены на адреса провайдера — без этого Windows не пойдёт через DoH.\n\
                 3. Для каждого интерфейса выставлен DohFlags=1 в реестре (Dnscache\\InterfaceSpecificParameters\\…\\DohInterfaceSettings) — этот флаг не ставят ни netsh, ни PowerShell-cmdlets; без него Windows не включает шифрование. В Параметрах Windows → Сеть → DNS интерфейса состояние «DNS по протоколу HTTPS» станет «Включено (автоматический шаблон)».\n\
                 4. Кэш DNS сброшен (ipconfig /flushdns).\n\
                 \n\
                 Существующие DoH-настройки других серверов не меняются. Вернуть автоматические (DHCP) DNS-серверы можно в Параметрах Windows → Сеть и интернет → DNS интерфейса.\n\
                 \n\
                 Требуются права администратора.",
                provider.v4.iter().chain(provider.v6.iter()).copied()
                    .collect::<Vec<_>>().join(", "),
                provider.template
            ),
            ButtonTone::Primary,
        ),
        DohAction::Disable => (
            "Отключить DoH".to_string(),
            "Будет выполнено:\n\
             1. Удалены ключи DohInterfaceSettings\\Doh и Doh6 со всеми адресами, у которых DohFlags > 0 — DoH выключится на всех интерфейсах.\n\
             2. Удалены зарегистрированные шаблоны шифрования (netsh dns delete encryption).\n\
             3. Кэш DNS сброшен (ipconfig /flushdns).\n\
             \n\
             Назначение DNS-серверов интерфейсов не меняется: текущие адреса останутся, но запросы пойдут без шифрования. Включить обратно можно той же кнопкой.\n\
             \n\
             Требуются права администратора."
                .to_string(),
            ButtonTone::Danger,
        ),
        DohAction::Switch => {
            // What's installed now — named in the title and step 1.
            let installed = match s.doh_status.as_ref().map(|st| st.provider) {
                Some(doh::Detected::Ours(p)) => p.name.to_string(),
                Some(doh::Detected::Other) => "стороннего провайдера".to_string(),
                _ => "текущих настроек".to_string(),
            };
            (
                format!("Сменить провайдера DoH — {} → {}", installed, provider.name),
                format!(
                    "Будет выполнено:\n\
                     1. Текущие DoH-настройки удалены ({}): ключи DohInterfaceSettings\\Doh и Doh6 с DohFlags > 0 + зарегистрированные шаблоны шифрования.\n\
                     2. Включён DoH для {}: зарегистрирован шаблон {} → {}, DNS-серверы активных физических интерфейсов заменены на адреса провайдера, для каждого интерфейса выставлен DohFlags=1 (в Параметрах Windows — «Включено (автоматический шаблон)»), кэш DNS сброшен.\n\
                     \n\
                     Требуются права администратора.",
                    installed,
                    provider.name,
                    provider.v4.iter().chain(provider.v6.iter()).copied()
                        .collect::<Vec<_>>().join(", "),
                    provider.template
                ),
                ButtonTone::Primary,
            )
        }
    };

    let mut description = description;
    if !s.is_admin {
        description.push_str(
            "\n\nПриложение запущено не от администратора — команда, скорее всего, завершится отказом в доступе. Нажмите «Повысить права» в верхней панели, дождитесь перезапуска и повторите.",
        );
    }

    let cancel_btn = Button::new("Отмена")
        .tone(ButtonTone::Ghost)
        .key("doh-cancel")
        .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
            s.pending_doh = None;
            tx.instant();
        })
        .build(p);

    let apply_btn = Button::new("Применить")
        .tone(tone)
        .key("doh-apply")
        .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
            s.pending_doh = None;
            let result = match action {
                DohAction::Enable => {
                    let provider = doh::PROVIDERS[s.doh_provider.min(doh::PROVIDERS.len() - 1)];
                    doh::enable(&provider)
                }
                DohAction::Disable => doh::disable(),
                DohAction::Switch => {
                    let provider = doh::PROVIDERS[s.doh_provider.min(doh::PROVIDERS.len() - 1)];
                    doh::switch(&provider)
                }
            };
            match result {
                Ok(msg) => {
                    s.toasts.push(Toast::success(msg), tx);
                }
                Err(e) => {
                    s.toasts
                        .push(Toast::danger("DoH: не выполнено").description(e), tx);
                }
            }
            s.refresh_doh_status();
            tx.instant();
        })
        .build(p);

    let panel = ModalPanel::alert("doh", title, ModalWidth::Medium)
        .description(description)
        .button(cancel_btn)
        .button(apply_btn)
        .build(p);

    ModalSheet::new("doh-sheet", panel)
        .bounds(ScrimBounds::Window)
        .click_outside(true)
        .on_close(|s: &mut AppState| {
            s.pending_doh = None;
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
        PaletteItem::new("section-diagnostics", "Диагностика и тесты", "Разделы"),
        PaletteItem::new("section-about", "О программе", "Разделы"),
        // Commands
        PaletteItem::new("cmd-refresh", "Обновить статусы", "Команды"),
        PaletteItem::new("cmd-clear-logs", "Очистить журнал", "Команды"),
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
                "section-about" => s.active_section = Section::About,
                "cmd-refresh" => s.refresh_statuses(),
                "cmd-clear-logs" => s.clear_logs(),
                "cmd-check-updates" => s.check_binary_updates(),
                "cmd-toggle-theme" => {
                    // Toggle to the opposite of what's on screen; System
                    // materializes as an explicit Light/Dark.
                    let next = if crate::app::RESOLVED_DARK.load(Ordering::Relaxed) {
                        ThemeMode::Light
                    } else {
                        ThemeMode::Dark
                    };
                    s.theme_mode = next;
                    tx.set_color_scheme(s.color_scheme());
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


/// Build the about section view: identity (AboutPane with a tagline, an app mark
/// and a copyright), then the purpose, system info and project links, then the
/// live status. The update cards stay in Settings → Программа / Обновления
/// бинарников — AboutPane's own update card ships untranslated English strings.
pub fn build_about_section(s: &AppState, p: Paint) -> El {
    let version = env!("CARGO_PKG_VERSION");
    let app_name = "Zapret GUI";

    // The app mark: a globe on a raised square — the same identity the titlebar
    // carries, at AboutPane's 64 pt.
    let mark = row()
        .key("app-mark")
        .size(64.0, 64.0)
        .radius(14.0)
        .center()
        .fill(p.k.c.layer_02)
        .child(icon(&icons::GLOBE, 30.0).color(p.k.c.icon_base).a11y_hidden());

    let about_pane = AboutPane::new(app_name, version)
        .channel(Channel::Stable)
        .tagline("Обход DPI-блокировок на Windows — служба, стратегии и фильтры zapret в одном окне")
        .mark(mark)
        .copyright("Zapret GUI · обход DPI-блокировок на Windows")
        .build(p);

    // What the program is, in one row.
    let purpose_section = SettingsSection::new("purpose", "О программе")
        .row(
            SettingsRow::new("purpose-text", "Назначение")
                .description("Графическая оболочка для zapret — обхода DPI-блокировок на Windows. Управляет службой zapret (winws2 + WinDivert), стратегиями обхода из general*.bat, фильтрами игрового трафика и WebSocket-профилем YouTube. Диагностика — только чтение, без изменений системы.")
                .build(p),
        )
        .build(p);

    // System info: everything a bug report or a support conversation needs.
    let system_section = SettingsSection::new("system", "Системная информация")
        .row(
            SettingsRow::new("os", "Операционная система")
                // Warmed on a background thread at startup (main.rs); the OnceLock
                // read is instant once warm, and a cold one costs a single fetch.
                .description(crate::app::os_info_cached())
                .build(p),
        )
        .row(
            SettingsRow::new("gui-version", "Версия приложения")
                .description(format!("v{} · канал Stable", version))
                .build(p),
        )
        .row(
            SettingsRow::new("zapret-version", "Бинарники zapret")
                .description(match &s.zapret_version {
                    Some(v) => format!("v{} (version.txt)", v),
                    // Manually placed binaries carry no version — the updater
                    // writes version.txt on the first install, so the line says
                    // so instead of inventing one.
                    None => "не определена — зафиксируется после первого обновления бинарников (Настройки → Обновления бинарников)".to_string(),
                })
                .build(p),
        )
        .row(
            SettingsRow::new("install-path", "Каталог установки")
                .description(zapret_root().display().to_string())
                .build(p),
        )
        .row(
            SettingsRow::new("strategies-count", "Доступно стратегий")
                .description(format!("{}", s.strategies.len()))
                .build(p),
        )
        .build(p);

    // Project links: rows open the repo in the default browser. Own section
    // rather than AboutPane's — its "Links" header ships untranslated English.
    let link_row = |key: &'static str, title: &'static str, detail: &'static str, url: &'static str| {
        SettingsRow::new(key, title)
            .icon(&icons::GITHUB)
            .description(detail)
            .on_press_tx(move |s: &mut AppState, tx: &mut Tx| {
                if let Err(e) = open_url_in_browser(url) {
                    s.toasts.push(Toast::danger("Не удалось открыть ссылку").description(e), tx);
                }
            })
            .build(p)
    };
    let links_section = SettingsSection::new("links", "Проекты и ссылки")
        .row(link_row(
            "link-project",
            "Zapret GUI — репозиторий проекта",
            "Исходники, релизы и обновления этой оболочки — github.com/skllfi2/zapret-gui",
            "https://github.com/skllfi2/zapret-gui",
        ))
        .row(link_row(
            "link-zapret",
            "Zapret — оригинальный проект",
            "github.com/bol-van/zapret",
            "https://github.com/bol-van/zapret",
        ))
        .row(link_row(
            "link-flowseal",
            "Zapret Discord YouTube (Flowseal)",
            "Сборка бинарников winws2 / WinDivert — github.com/Flowseal/zapret-discord-youtube",
            "https://github.com/Flowseal/zapret-discord-youtube",
        ))
        .build(p);

    // The live status block ("Текущий статус") was removed: it duplicated the
    // «Служба» page (service state, strategy) and the journal count lives in
    // «Настройки → Журнал событий» — the About page stays about the project.
    col()
        .gap(16.0)
        .child(about_pane)
        .child(purpose_section)
        .child(system_section)
        .child(links_section)
}

/// Build one sidebar navigation item (polished Anomaly NavItem with icon),
/// optionally with a trailing slot at the item's end (a status pill, a count —
/// the kit's showcase pattern).
fn nav_item(
    s: &AppState,
    p: Paint,
    section: Section,
    key: &str,
    icon: &'static rune::Icon,
    title: &str,
    trailing: Option<El>,
) -> El {
    let is_active = s.active_section == section;
    let mut item = NavItem::new(key, icon, title)
        .selected(is_active)
        .shell(s.shell_style)
        .on_press(move |s: &mut AppState| {
            s.active_section = section;
            s.save_settings();
        });
    if let Some(trailing) = trailing {
        item = item.trailing(trailing);
    }
    item.build(p)
}

/// Height of the window's titlebar band (points) — OpenCode Desktop's Windows value
/// (`shell/view/chrome.rs`'s `TITLEBAR_H`). Must match `Titlebar::new(..)` in main.rs:
/// Rune draws the caption buttons (minimize/maximize/close) over this band's trailing
/// edge.
pub const TITLEBAR_H: f32 = 44.0;

/// Build the OpenCode-Desktop-style titlebar band: `rune_kit`'s `WindowTitlebar` — the
/// same component the Desktop shell uses (`shell/view/titlebar.rs`). Height and the
/// leading/trailing insets come from `cx.chrome_insets()`; the fill defaults to the kit's
/// `bg_deep`; the app mark + name + version sit at the leading position (14 pt in, as
/// Desktop's Windows row); the admin-rights control sits in the trailing slot (left of
/// the caption buttons); the bare stretch moves the window. `window_drag_thresholded`
/// keeps a slight miss near the caption buttons from grabbing the window at once.
///
/// `win11` — the Win11 palette is active. There the titlebar keeps no sidebar-collapse
/// button: the shell's own floating toggle (which carries its icon and rides the sidebar
/// edge) is the one control — see [`build_sidebar_toggle_mask`]. The standard theme keeps
/// the Desktop pattern (toggle here, shell's hidden under the mask).
pub fn build_titlebar_band(p: Paint, insets: ChromeInsets, sidebar_open: bool, is_admin: bool, win11: bool) -> El {
    let name_row = row()
        .gap(8.0)
        .center_y()
        .child(
            icon(&icons::GLOBE, 16.0)
                .color(p.k.c.icon_muted)
                .a11y_hidden(),
        )
        .child(
            text("Zapret GUI")
                .font(p.k.ty.ui_medium)
                .color(p.k.c.text_base)
        )
        .child(
            text(format!("v{}", env!("CARGO_PKG_VERSION")))
                .font(p.k.ty.small)
                .color(p.k.c.text_muted)
        );
    let mut bar = WindowTitlebar::from_insets(insets).key("titlebar");
    // Sidebar collapse lives in the titlebar — OpenCode Desktop's Windows row keeps
    // its sidebar toggle in it (leftmost leading item). Compact mode has no sidebar
    // to collapse, so the button is skipped there. The shell's own floating toggle
    // is masked out — see build_sidebar_toggle_mask. Under Win11 the shell's toggle
    // IS the control (icon included), so the titlebar keeps no button of its own.
    if !p.layout.compact_nav && !win11 {
        bar = bar.leading(sidebar_toggle_button(p, sidebar_open));
    }
    bar.leading(name_row)
        .trailing(admin_control(p, is_admin))
        .build(&p.k)
        .role("group")
        .window_drag_thresholded()
}

/// The titlebar's admin-rights control (Rune style — icon marks from the opencode
/// catalog, no emoji), in the trailing slot the insets keep clear of the caption
/// buttons: while elevated a shield mark + quiet label; while not, a warning mark +
/// a ghost UAC button that relaunches the app elevated. The sidebar foot carries
/// the service status instead.
fn admin_control(p: Paint, is_admin: bool) -> El {
    if is_admin {
        row()
            .key("admin-indicator")
            .gap(6.0)
            .center_y()
            .child(
                icon(&icons::SHIELD, 16.0)
                    .color(p.tone_mark(Tone::Success))
                    .a11y_hidden(),
            )
            .child(
                text("Администратор")
                    .font(p.k.ty.small)
                    .color(p.k.c.text_muted)
            )
    } else {
        row()
            .key("admin-elevate")
            .gap(6.0)
            .center_y()
            .child(
                icon(&icons::WARNING, 16.0)
                    .color(p.warning())
                    .a11y_hidden(),
            )
            .child(
                Button::new("Повысить права")
                    .tone(ButtonTone::GhostMuted)
                    .size(ButtonSize::Small)
                    .key("relaunch-admin")
                    .help("Перезапустить приложение с повышенными правами (UAC) — нужны для установки службы")
                    .on_press_tx(|s: &mut AppState, tx: &mut Tx| {
                        match s.relaunch_as_admin() {
                            // Ok: the elevated instance starts and this process exits.
                            Ok(()) => {}
                            Err(e) => { s.toasts.push(Toast::danger("Не удалось повысить права").description(e), tx); }
                        }
                        tx.instant();
                    })
                    .build(p),
            )
    }
}

/// The titlebar's sidebar-collapse button (OpenCode Desktop keeps its sidebar toggle
/// in the titlebar row on Windows). Same glyphs as the shell's own toggle:
/// LAYOUT_LEFT_FULL while open ("hide"), LAYOUT_LEFT while collapsed ("show").
fn sidebar_toggle_button(p: Paint, open: bool) -> El {
    let c = &p.k.c;
    row()
        .key("sidebar-toggle")
        .role("button")
        .label(if open { "Скрыть сайдбар" } else { "Показать сайдбар" })
        .size(36.0, 28.0)
        .radius(6.0)
        .center()
        .hover(c.hover)
        .press(c.pressed)
        .focusable(true)
        .on_press(|s: &mut AppState, tx: &mut Tx| {
            s.sidebar.toggle();
            tx.instant();
        })
        .child(
            icon(
                if open { &icons::LAYOUT_LEFT_FULL } else { &icons::LAYOUT_LEFT },
                16.0,
            )
            .color(c.icon_muted)
            .a11y_hidden(),
        )
}

/// Masks the shell's internal floating sidebar toggle. The pinned anomaly-rune-ui
/// (c173ff5) adds it unconditionally via `SettingsShell::sidebar` and `sidebar::toggle`
/// is `pub(crate)` — the only way to move the control into the titlebar is to cover its
/// resting spot: an opaque patch in the colour behind it (the shell ground `bg_deep`
/// while the sidebar is open, the floating panel's surface when collapsed), riding the
/// same spring so the two travel together. Geometry constants pinned to c173ff5:
/// TOGGLE=28, TOGGLE_TOP=PANEL_INSET(8)+(HEADER_H(48)-28)/2=18,
/// COLLAPSED_X=18+(85+16-18+32)-4-28=101, FloatingPanel sidebar_px.1=EDGE=2,
/// ground(FloatingPanel)=bg_deep. The 2 pt pad covers the toggle's 2 pt focus ring.
///
/// `win11` — the Win11 palette is active (the view gates it on the live backdrop). There
/// no cover is painted at all: the shell's own floating toggle stays visible as the
/// single sidebar-collapse control (icon included, riding the sidebar edge), and the
/// titlebar keeps no button of its own — see [`build_titlebar_band`]. That also retires
/// the constant-colour matching problem entirely: nothing has to blend into the
/// (wallpaper-tinted) material.
pub fn build_sidebar_toggle_mask(s: &AppState, p: Paint, win11: bool) -> El {
    if p.layout.compact_nav {
        return el().key("no-sidebar-mask");
    }
    if win11 {
        return el().key("no-sidebar-mask-win11");
    }
    const TOGGLE: f32 = 28.0;
    const TOGGLE_TOP: f32 = 18.0;
    const COLLAPSED_X: f32 = 101.0;
    const OPEN_RIGHT_INSET: f32 = 2.0;
    const PAD: f32 = 2.0;
    let (x, fill) = if s.sidebar.open {
        (s.sidebar.width - OPEN_RIGHT_INSET - TOGGLE, p.k.c.bg_deep)
    } else {
        (COLLAPSED_X, SurfaceLevel::Panel.fill(p))
    };
    el().key("sidebar-toggle-mask")
        .absolute(x - PAD, TOGGLE_TOP - PAD)
        .size(TOGGLE + 2.0 * PAD, TOGGLE + 2.0 * PAD)
        .fill(fill)
        .motion(SIDEBAR_SPRING)
        .a11y_hidden()
}

/// Build the full settings shell (sidebar + pane header + body) replacing the
/// hand-rolled titlebar/sidebar/content layout. Uses anomaly-rune-ui SettingsShell
/// with a resizable/collapsible sidebar and proper nav icons.
pub fn build_settings_shell(
    s: &AppState,
    p: Paint,
    t: rune::tok::Theme,
    layer: &mut Vec<El>,
    win: (f32, f32),
) -> El {
    // Body = active section content (the event journal lives inside Settings).
    // The overlay layer rides along for the Settings pickers' floating listboxes.
    // `win` is the live window size — the sections with fixed-height boxes use
    // it so they grow with a stretched window.
    let body = match s.active_section {
        Section::Service => build_service_section(s, p, t),
        Section::Strategies => build_strategies_section(s, p, t),
        Section::Settings => build_settings_section(s, p, t, layer, win),
        Section::Diagnostics => build_diagnostics_section(s, p, t, win),
        Section::About => build_about_section(s, p),
    };

    // Navigation: the working sections sit on top; Настройки and О программе pin
    // to the sidebar's foot (OpenCode Desktop's pattern — the shell lays the foot
    // out under a growing spacer). In compact mode (< 800 pt) the nav is one
    // scrolling strip and the foot is not rendered, so every section stays in it.
    //
    // The live service status rides the Служба item's trailing slot — the same row
    // as the button that opens the section (the kit's showcase trailing-pill
    // pattern), so status and control never drift apart. Compact mode keeps the
    // strip clean and puts a compact pill in the top bar's tools instead.
    let compact = p.layout.compact_nav;
    let service_tone = if s.service_running { Tone::Success } else { Tone::Muted };
    let service_label = if s.service_running { "Запущен" } else { "Остановлен" };
    let service_trailing = if compact {
        None
    } else {
        Some(
            StatusPill::new(service_label)
                .key("service-status")
                .tone(service_tone)
                .compact(true)
                .build(p),
        )
    };
    let nav = if compact {
        vec![
            nav_item(s, p, Section::Service, "nav-service", &icons::SERVER, "Служба", None),
            nav_item(s, p, Section::Strategies, "nav-strategies", &icons::GLOBE, "Стратегии", None),
            nav_item(s, p, Section::Settings, "nav-settings", &icons::SLIDERS, "Настройки", None),
            nav_item(s, p, Section::Diagnostics, "nav-diagnostics", &icons::MAGNIFYING_GLASS, "Диагностика и тесты", None),
            nav_item(s, p, Section::About, "nav-about", &icons::INFO, "О программе", None),
        ]
    } else {
        vec![
            nav_item(s, p, Section::Service, "nav-service", &icons::SERVER, "Служба", service_trailing),
            nav_item(s, p, Section::Strategies, "nav-strategies", &icons::GLOBE, "Стратегии", None),
            nav_item(s, p, Section::Diagnostics, "nav-diagnostics", &icons::MAGNIFYING_GLASS, "Диагностика и тесты", None),
        ]
    };

    // Sidebar foot: a hairline off the list above (the kit's showcase foot pattern),
    // then Настройки and О программе as nav items — same pills, same spine. Admin
    // rights live in the titlebar (see admin_control); the service status rides the
    // Служба item.
    let foot_rule = el()
        .key("sidebar-foot-rule")
        .w_full()
        .h(p.hair.max(0.5))
        .mb(4.0)
        .fill(if p.dark() { p.k.light(0.07) } else { p.k.dark_a(0.07) })
        .a11y_hidden();
    let foot = col()
        .key("sidebar-foot")
        .pt(6.0)
        .gap(2.0)
        .child(foot_rule)
        .child(nav_item(s, p, Section::Settings, "nav-settings", &icons::SLIDERS, "Настройки", None))
        .child(nav_item(s, p, Section::About, "nav-about", &icons::INFO, "О программе", None));

    let title = match s.active_section {
        Section::Service => "Служба",
        Section::Strategies => "Стратегии обхода",
        Section::Settings => "Настройки",
        Section::Diagnostics => "Диагностика и тесты",
        Section::About => "О программе",
    };

    // Window close/minimize/maximize are Rune's titlebar caption buttons now
    // (App::titlebar in main.rs); the pane header carries no custom close button.

    let mut shell = SettingsShell::new(title, body);
    shell = shell.style(s.shell_style).nav(nav);
    if compact {
        // The compact top bar ignores the sidebar foot; the service status moves
        // to the tools row beside the tabs.
        shell = shell.compact_foot(
            StatusPill::new(service_label)
                .tone(service_tone)
                .compact(true)
                .build(p),
        );
    } else {
        shell = shell.foot(foot);
    }
    shell = shell.sidebar(&s.sidebar, |s: &mut AppState| &mut s.sidebar);

    shell.build(p)
}
