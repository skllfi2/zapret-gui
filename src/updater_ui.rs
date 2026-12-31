//! Self-update UI wiring — zapret-gui's bridge to `rune-update`'s
//! `UpdaterService`, mirroring OpenCode Desktop's `features/updater` host
//! (`host.rs` lifecycle + poll loop, `surfaces/updater.rs` phases/toasts).
//!
//! The service runs off the UI thread; this module owns its UI-thread side:
//! - [`setup`] (via `AppSpec::setup`) starts the service with the app's
//!   `Waker` and an `AppHandle`-backed quit requester,
//! - [`poll_frame`] (via `AppSpec::poll`) drains worker messages every frame,
//!   fires transition toasts, resolves check/install tickets, and turns the
//!   `handoff_quit` latch into `tx.quit()` — the `--apply-update` supervisor
//!   then swaps the install root and relaunches the new build,
//! - [`quit_cleanup`] (via `App::on_quit_cleanup`) runs the passive
//!   install-on-quit pass before the process exits.
//!
//! The pure half (config, feed, platform, hooks, phase mapping) lives in
//! `src/updater_service.rs`.

#![cfg(windows)]

use std::sync::Arc;

use rune::{AppHandle, QuitReason, Tx, Waker};
use rune_update::machine::View;
use rune_update::service::{Answer, QuitDecision, QuitRequester, Ticket, UpdaterService};
use rune_update::store::{FileUpdateStore, UpdateStore};

use crate::app::AppState;
use crate::install;
use crate::updater_service::{
    build_feed, build_updater_config, feed_is_loopback, make_platform, mirror_of,
    UpdaterInputs, UpdateMirror, UpdatePhase, ZapretHooks,
};

/// Toast button id: "Перезапустить и установить" (Ready) — routes to
/// [`AppUpdater::manual_install`]; the machine picks the right effect per phase.
pub const TOAST_ACTION_INSTALL: &str = "zyd-update-install";
/// Toast button id: "Позже" — deliberately inert (the toast dismisses, the
/// staged update stays Ready for the dialog, settings, or install-on-quit).
pub const TOAST_ACTION_LATER: &str = "zyd-update-later";

/// The machine's quit-cancel reason string; a cancelled handoff is not an error
/// worth toasting.
const CANCELLED_REASON: &str = "Update cancelled";

/// UI-thread owner of one [`UpdaterService`] plus poll bookkeeping.
pub struct AppUpdater {
    service: UpdaterService,
    /// Last polled `revision()` — bumping means the view changed.
    seen: u64,
    /// Last polled `progress_revision()` — bumping means download progress moved.
    progress_seen: u64,
    /// Pending manual check ticket (settings / "Check for updates").
    check_ticket: Option<Ticket>,
    /// Pending manual install ticket.
    install_ticket: Option<Ticket>,
    /// Last rendered `(phase, version)` pair — transition toasts fire on change.
    last_key: Option<(UpdatePhase, String)>,
    /// The current check was user-initiated: an `UpToDate` outcome gets a toast.
    manual_check: bool,
}

impl AppUpdater {
    /// Builds config + feed + store + hooks + quit requester and starts the
    /// service. Called from the `AppSpec::setup` hook (real app runs only —
    /// headless/tests keep `app_handle == None` and never get here).
    pub fn start(s: &mut AppState, handle: AppHandle<AppState>, waker: Waker) {
        let Ok(exe) = std::env::current_exe() else {
            log::warn!("updater: no current_exe — self-update disabled");
            return;
        };
        let data_root = match install::data_dir() {
            Some(d) => d,
            None => {
                log::warn!("updater: no data dir — self-update disabled");
                return;
            }
        };
        let updates_dir = data_root.join("updates");
        if std::fs::create_dir_all(&updates_dir).is_err() {
            log::warn!(
                "updater: cannot create {} — self-update disabled",
                updates_dir.display()
            );
            return;
        }

        let cfg = build_updater_config(&UpdaterInputs {
            data_root: &data_root,
            // Self-update background checks are always on; the service itself is
            // gated by `auto_check` here.
            auto_check: true,
            install_on_quit: s.settings_install_on_quit(),
        });
        let feed = build_feed();

        // One store shared by service and platform (OpenCode pattern): ready /
        // quiet / staged receipts under `<data_root>/updates`.
        let store: Arc<dyn UpdateStore> =
            Arc::new(FileUpdateStore::new(updates_dir.join("updater-store.json")));

        // Localized error formatting: rune-update hands raw strings
        // ("Failed to install update <v>: <why>") to the hooks; wrap once here.
        let hooks: Arc<dyn rune_update::hooks::UpdateHooks> =
            Arc::new(ZapretHooks::new().with_error_formatter(move |err| {
                format!("Ошибка обновления: {err}")
            }));

        // Debug loopback feeds treat any copy as owned so the full in-app
        // restart loop is testable without an install.json receipt.
        let force_owned = feed_is_loopback();

        let make_platform = {
            let exe = exe.clone();
            let cfg = cfg.clone();
            let feed = feed.clone();
            let store: Arc<dyn UpdateStore> = store.clone();
            let hooks: Arc<dyn rune_update::hooks::UpdateHooks> = hooks.clone();
            Box::new(move || {
                make_platform(
                    &exe,
                    crate::updater_service::PlatformInputs {
                        config: &cfg,
                        feed,
                        store: Some(store),
                        hooks: Some(hooks),
                        force_owned,
                    },
                )
            }) as rune_update::service::MakePlatform
        };

        let quit_requester = make_quit_requester(&handle);

        let service = UpdaterService::start(
            &cfg,
            make_platform,
            Some(store),
            Some(hooks),
            Some(quit_requester),
            Some(waker),
        );

        s.updater = Some(AppUpdater {
            service,
            seen: 0,
            progress_seen: 0,
            check_ticket: None,
            install_ticket: None,
            last_key: None,
            manual_check: false,
        });
        log::info!("updater: service started");
    }

    /// Live UI projection of the service snapshot (dialog, Settings card).
    pub fn mirror(&self) -> UpdateMirror {
        mirror_of(self.service.snapshot())
    }

    /// User-initiated check (settings button).
    pub fn manual_check(&mut self) {
        self.manual_check = true;
        if let Some(t) = self.check_ticket.take() {
            self.service.forget(t);
        }
        let t = self.service.check();
        self.check_ticket = Some(t);
    }

    /// User-initiated install: restart into the staged build (Ready) or open
    /// the manual installer download (DownloadRequired).
    pub fn manual_install(&mut self) {
        let t = self.service.install();
        self.install_ticket = Some(t);
    }

    /// Settings toggle: install a staged update when the app quits.
    pub fn set_install_on_quit(&mut self, enabled: bool) {
        self.service.set_install_on_quit(enabled);
    }

    /// Passive install-on-quit at teardown (`App::on_quit_cleanup`): spawn the
    /// `--apply-update` helper (no relaunch) and wait for the spawn so the
    /// process cannot exit before the handoff exists.
    pub fn quitting(&mut self) {
        self.service.quitting();
        self.service.finish_quit();
    }

    /// Drains worker messages, updates toasts, resolves tickets, and executes
    /// the handoff quit. Returns `true` when the frame needs a re-render.
    pub fn poll(&mut self, s: &mut AppState, tx: &mut Tx) -> bool {
        self.service.poll();
        let revision = self.service.revision();
        let progress_revision = self.service.progress_revision();
        let revision_changed = revision != self.seen;
        let progress_changed = progress_revision != self.progress_seen;
        self.seen = revision;
        self.progress_seen = progress_revision;

        if revision_changed {
            self.transitions(s, tx);
        }

        if let Some(t) = self.check_ticket
            && let Some(Answer::Checked(_)) = self.service.take_answer(t)
        {
            self.check_ticket = None;
        }
        if let Some(t) = self.install_ticket
            && let Some(Answer::Installed(result)) = self.service.take_answer(t)
        {
            self.install_ticket = None;
            if let Err(why) = result
                && why != CANCELLED_REASON
            {
                s.toasts.push(
                    anomaly_rune_ui::Toast::danger("Ошибка обновления программы").description(why),
                    tx,
                );
            }
        }
        if let Some(err) = self.service.take_apply_error() {
            s.toasts.push(
                anomaly_rune_ui::Toast::danger("Ошибка обновления программы").description(err),
                tx,
            );
        }

        if self.service.take_handoff_quit() {
            // The `--apply-update` supervisor owns the staged bundle now: exit
            // so it can swap the install root and relaunch the new build.
            // (`relaunches()` is always false on Windows — the helper relaunches.)
            tx.quit();
            return true;
        }

        if progress_changed && matches!(self.service.snapshot().state, View::Downloading(_)) {
            // Keep frames flowing while the download progress bar animates.
            tx.animated();
        }
        revision_changed || progress_changed
    }

    /// Transition toasts — fired when `(phase, version)` changes.
    fn transitions(&mut self, s: &mut AppState, tx: &mut Tx) {
        let mirror = self.mirror();
        let key = (mirror.phase, mirror.version.clone().unwrap_or_default());
        if self.last_key.as_ref() == Some(&key) {
            return;
        }
        self.last_key = Some(key);
        let version = mirror.version.clone().unwrap_or_default();

        match mirror.phase {
            UpdatePhase::Ready => {
                let body = format!("Доступна версия {version}. Перезапустите приложение, чтобы установить.");
                s.status_message = Some(body.clone());
                s.toasts.push(
                    anomaly_rune_ui::Toast::new("Доступно обновление")
                        .description(body)
                        .tone(anomaly_rune_ui::Tone::Accent),
                    tx,
                );
            }
            UpdatePhase::UpToDate => {
                // Silent for background checks; the user asked when they see it.
                if self.manual_check {
                    self.manual_check = false;
                    s.toasts.push(
                        anomaly_rune_ui::Toast::new("Программа актуальна")
                            .tone(anomaly_rune_ui::Tone::Muted),
                        tx,
                    );
                }
            }
            UpdatePhase::Installed => {
                s.toasts.push(
                    anomaly_rune_ui::Toast::success(format!("Программа обновлена до {version}")),
                    tx,
                );
            }
            UpdatePhase::DownloadRequired => {
                let body = format!(
                    "Обновление до {version} доступно только через установщик setup.exe. Скачайте его с GitHub и запустите с --install-windows --quiet."
                );
                s.status_message = Some(body.clone());
                s.toasts.push(
                    anomaly_rune_ui::Toast::new("Требуется установка через установщик")
                        .description(body)
                        .tone(anomaly_rune_ui::Tone::Accent),
                    tx,
                );
            }
            UpdatePhase::Error => {
                let err = mirror.error.clone().unwrap_or_default();
                s.toasts.push(
                    anomaly_rune_ui::Toast::danger("Ошибка обновления программы").description(err),
                    tx,
                );
                self.manual_check = false;
            }
            UpdatePhase::Downloading | UpdatePhase::Starting | UpdatePhase::Disabled
            | UpdatePhase::Idle | UpdatePhase::Checking | UpdatePhase::Installing => {
                // Non-terminal or in-app phases: no toast noise on first frames.
            }
        }
    }
}

/// Quit consent for the update handoff: route through
/// `AppHandle::request_quit_then(QuitReason::Update)` so an OS session end
/// cancels the install. The callback approves immediately because zapret-gui
/// registers no `on_quit_request` dialog. The poll loop performs the actual
/// `tx.quit()` once the helper handoff latches.
fn make_quit_requester(handle: &AppHandle<AppState>) -> QuitRequester {
    let handle = handle.clone();
    Arc::new(move |_attempt, reply| {
        let handle = handle.clone();
        handle.request_quit_then(QuitReason::Update, move |approved| {
            reply(if approved {
                QuitDecision::Approved
            } else {
                QuitDecision::Cancelled
            });
        });
    })
}

/// `AppSpec::setup` — start the service once per real app run.
pub fn setup(s: &mut AppState, waker: Waker) {
    let Some(handle) = s.app_handle.clone() else {
        return; // headless / tests: no updater
    };
    AppUpdater::start(s, handle, waker);
}

/// `AppSpec::poll` — per-frame updater drain.
///
/// Takes the updater out of `AppState` for the duration of the poll so the
/// service can mutate `s` (toasts, status) without a borrow conflict.
pub fn poll_frame(s: &mut AppState, _dt: f64, tx: &mut Tx) -> bool {
    let mut opt = s.updater.take();
    let changed = opt.as_mut().is_some_and(|u| u.poll(s, tx));
    s.updater = opt;
    changed
}

/// `App::on_quit_cleanup` — passive install-on-quit before exit.
///
/// Spawns the `--apply-update` helper (no relaunch) so a staged update swaps
/// the install root before the process exits.
pub fn quit_cleanup(s: &mut AppState, cleanup: rune::QuitCleanup, _tx: &mut Tx) {
    if let Some(u) = s.updater.as_mut() {
        u.quitting();
    }
    cleanup.finish();
}


