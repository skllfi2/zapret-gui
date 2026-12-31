//! Self-update wiring for zapret-gui's OWN binary, on top of `rune-update`'s
//! [`UpdaterService`](rune_update::service::UpdaterService) (pattern: OpenCode
//! Desktop `packages/desktop/features/updater`, piloted in AppWatch-Rust).
//!
//! This module is the pure, testable half of the wiring: config assembly, feed
//! selection (GitHub Releases CDN feed via `releases/latest/download/latest.json`),
//! the Windows platform backend, product identity (shared with the win-install
//! contract in `src/install.rs`), and the `View` → UI-phase projection.
//!
//! The thread/glue half (service start with the app's `Waker` and `AppHandle`,
//! the poll loop, toasts, dialogs) is wired in `src/main.rs` and `src/app.rs`.
//!
//! Update transport: `schema: 1` manifests served as the `latest.json` release
//! asset of `skllfi2/zapret-gui`
//! (`releases/latest/download/latest.json` — zero-rate-limit CDN redirect).
//! Targets: `windows-x86_64` = the bare `zapret-gui.exe` (in-app payload) and
//! `windows-x64-setup` = the `*setup*.exe` installer (external-download fallback
//! for copies the updater does not own, e.g. build-tree dev copies).
//!
//! Trust (T-039 pending): Ed25519 manifest signatures and the Authenticode
//! publisher check stay `Disabled` until the signing PFX lands; integrity is
//! carried by the manifest SHA-256 per target.

#![cfg(windows)]

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rune_update::config::UpdaterConfig;
use rune_update::feed::{Feed, GitHubReleasesFeed, StaticJsonFeed};
use rune_update::hooks::{ProfileLease, UpdateHooks};
use rune_update::machine::View;
use rune_update::model::{BuildChannel, TargetArch, TargetOs, TargetPlatform};
use rune_update::platform::Platform;
use rune_update::service::Snapshot;
use rune_update::trust::{MacTeamPolicy, SignatureMode, TrustPolicy, WindowsPublisherPolicy};
use rune_update::transport::{Transport, UreqTransport};
use rune_update::windows::{WindowsOptions, WindowsPlatform};

/// Release repository hosting the `latest.json` manifest and payload assets.
pub const FEED_OWNER: &str = "skllfi2";
pub const FEED_REPO: &str = "zapret-gui";

/// Environment override for the feed URL (debug builds only — release builds
/// always use GitHub). Pattern: OpenCode `OPENCODE_RUNE_UPDATE_FEED`.
pub const FEED_ENV: &str = "ZAPRET_GUI_UPDATE_FEED";

/// Reverse-DNS identity shared with the win-install contract (`src/install.rs`
/// `ProductSpec`, tray `AppUserModelID`, toast activator).
pub const APP_ID: &str = "io.github.skllfi2.zapret-gui";
/// Filesystem-safe slug (staging directories, manifest `app` field).
pub const APP_SLUG: &str = "zapret-gui";
/// The GUI executable name (sibling sweeps, manifest artifact stem).
pub const GUI_EXE: &str = "zapret-gui";

/// First scheduled check fires this long after launch (task: 30–60 s).
pub const INITIAL_DELAY: Duration = Duration::from_secs(45);
/// Periodic background check interval (matches the tracked-apps 6 h default).
pub const CHECK_INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// The manifest target key carrying the bare executable (in-app payload).
pub const TARGET_KEY_EXE: &str = "windows-x86_64";
/// The manifest target key carrying the `*setup*.exe` installer (the
/// external-download fallback slug; the feed resolves the `windows-x86_64-setup`
/// alias too).
pub const TARGET_KEY_SETUP: &str = "windows-x64-setup";

/// Pure [`UpdatePhase`] projection of a [`View`]. Used by the UI to render the
/// one update flow: Check → Download → Ready → "Перезапустить и установить".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdatePhase {
    Starting,
    Disabled,
    Idle,
    Checking,
    Downloading,
    UpToDate,
    Installed,
    Ready,
    DownloadRequired,
    Installing,
    Error,
}

pub const fn phase_of(view: &View) -> UpdatePhase {
    match view {
        View::Starting => UpdatePhase::Starting,
        View::Disabled => UpdatePhase::Disabled,
        View::Idle => UpdatePhase::Idle,
        View::Checking => UpdatePhase::Checking,
        View::Downloading(_) => UpdatePhase::Downloading,
        View::UpToDate => UpdatePhase::UpToDate,
        View::Installed(_) => UpdatePhase::Installed,
        View::Ready(_) => UpdatePhase::Ready,
        View::DownloadRequired(_) => UpdatePhase::DownloadRequired,
        View::Installing(_) => UpdatePhase::Installing,
        View::Error(_) => UpdatePhase::Error,
    }
}

/// Pure [`Snapshot`] → [`UpdateMirror`] projection for the UI.
#[derive(Debug, Clone)]
pub struct UpdateMirror {
    pub phase: UpdatePhase,
    pub version: Option<String>,
    pub staging: Option<String>,
    pub progress: Option<f32>,
    pub downloaded: Option<u64>,
    pub total: Option<u64>,
    pub error: Option<String>,
}

pub fn mirror_of(snapshot: &Snapshot) -> UpdateMirror {
    let (phase, version, error) = match &snapshot.state {
        View::Downloading(v) => (UpdatePhase::Downloading, Some(v.clone()), None),
        View::Installed(v) => (UpdatePhase::Installed, Some(v.clone()), None),
        View::Ready(v) => (UpdatePhase::Ready, Some(v.clone()), None),
        View::DownloadRequired(v) => (UpdatePhase::DownloadRequired, Some(v.clone()), None),
        View::Installing(v) => (UpdatePhase::Installing, Some(v.clone()), None),
        View::Error(e) => (UpdatePhase::Error, None, Some(e.clone())),
        other => (phase_of(other), None, None),
    };
    let staging = snapshot.progress.as_ref();
    let downloads = staging.filter(|p| p.step.downloads());
    UpdateMirror {
        phase,
        version,
        staging: snapshot.staging.clone(),
        progress: snapshot.progress.and_then(|p| p.fraction()).map(|f| f as f32),
        downloaded: downloads.map(|p| p.downloaded),
        total: downloads.map(|p| p.total),
        error,
    }
}

/// Inputs [`build_updater_config`] needs from the running app.
pub struct UpdaterInputs<'a> {
    /// App data root (`%APPDATA%\Zapret GUI`); the updater's staging directory
    /// and receipts live under it.
    pub data_root: &'a Path,
    /// Periodic background checks enabled (wired from the settings UI).
    pub auto_check: bool,
    /// Quitting while a verified update is staged installs it on the way out.
    pub install_on_quit: bool,
}

/// Assembles zapret-gui's [`UpdaterConfig`]. Identity fields match the
/// win-install `ProductSpec` and the manifest `app`/`channel`; trust stays
/// disabled until T-039 (signing PFX) lands.
pub fn build_updater_config(inputs: &UpdaterInputs<'_>) -> UpdaterConfig {
    let mut cfg = UpdaterConfig::new("Zapret GUI", env!("CARGO_PKG_VERSION"))
        .with_channels(BuildChannel::Stable, "stable")
        .with_helper_prefix("zapret-gui-update-helper-")
        .with_updates_dir(inputs.data_root.join("updates"));

    cfg.app_slug = APP_SLUG.to_owned();
    cfg.bundle_id = APP_ID.to_owned();
    cfg.initial_delay = INITIAL_DELAY;
    cfg.check_interval = CHECK_INTERVAL;
    cfg.auto_check = inputs.auto_check;
    cfg.install_on_quit = inputs.install_on_quit;
    cfg.gui_exe_names = vec![GUI_EXE.to_owned()];
    cfg.trust = TrustPolicy {
        ed25519_public_keys: Vec::new(),
        // T-039: flip to `WhenPresent` once CI signs manifests, then `Required`
        // after the key rollout; enable `enforce_monotonic_sequence` together.
        signature_mode: SignatureMode::Disabled,
        enforce_monotonic_sequence: false,
        mac_team: MacTeamPolicy::Disabled,
        // T-039: `AnyOf([publisher CN])` once the PFX signs the binaries.
        windows_publisher: WindowsPublisherPolicy::Disabled,
    };
    cfg
}

/// Builds the release feed. Debug builds honour [`FEED_ENV`] (loopback or any
/// URL the transport policy allows) for manual E2E against a local "release";
/// release builds always use the GitHub CDN feed.
pub fn build_feed() -> Arc<dyn Feed> {
    match feed_override_url() {
        Some(url) => {
            log::info!("updater: feed overridden via {FEED_ENV} -> {url}");
            Arc::new(StaticJsonFeed::new(url).with_id("zapret-gui-feed"))
        }
        None => Arc::new(GitHubReleasesFeed::latest_download(FEED_OWNER, FEED_REPO)),
    }
}

/// The [`FEED_ENV`] override URL, debug builds only (`None` in release —
/// release always tracks GitHub).
pub fn feed_override_url() -> Option<String> {
    #[cfg(debug_assertions)]
    {
        std::env::var(FEED_ENV)
            .ok()
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

/// `true` when the debug feed override points at loopback HTTP — the flag that
/// lets dev copies run the full in-app restart loop in tests
/// (OpenCode `force_owned` pattern).
pub fn feed_is_loopback() -> bool {
    feed_override_url().is_some_and(|u| rune_update::feed::is_loopback_http(&u))
}

/// The win-install [`rune_update::win_install::ProductSpec`] shared by the
/// CLI interception in `src/install.rs` and the updater's ownership checks.
/// `exe_dir` anchors the protected data dirs (never install/stage targets); the
/// data dir itself is resolved by [`crate::install::data_dir`] (`%APPDATA%`),
/// which is the same value `install::product_spec` protects.
pub fn product_spec(_exe_dir: &Path) -> rune_update::win_install::ProductSpec {
    let mut spec = rune_update::win_install::ProductSpec::new(
        "Zapret GUI",
        APP_ID,
        format!("{GUI_EXE}.exe"),
        env!("CARGO_PKG_VERSION"),
    )
    .with_folder(crate::install::FOLDER)
    .with_homepage(format!("https://github.com/{FEED_OWNER}/{FEED_REPO}"));
    if let Some(dir) = crate::install::data_dir() {
        spec = spec.with_protected_data_dirs(vec![dir]);
    }
    spec
}

/// Everything [`make_platform`] needs beyond the running exe.
pub struct PlatformInputs<'a> {
    pub config: &'a UpdaterConfig,
    pub feed: Arc<dyn Feed>,
    /// Shared with the service — `None` lets the platform create its
    /// `FileUpdateStore` under `updates_dir`.
    pub store: Option<Arc<dyn rune_update::store::UpdateStore>>,
    pub hooks: Option<Arc<dyn UpdateHooks>>,
    /// Debug-only loopback override: treat any copy as an owned install so the
    /// full in-app restart loop is testable without `install.json`.
    pub force_owned: bool,
}

/// Builds the Windows updater backend for the current exe. `None` when the
/// running install declines self-update (policy, platform).
pub fn make_platform(exe: &Path, inputs: PlatformInputs<'_>) -> Option<Arc<dyn Platform>> {
    let exe_dir = exe.parent()?.to_path_buf();
    let options = WindowsOptions {
        // Ownership checks read `install.json` / the Uninstall entry.
        product: Some(product_spec(&exe_dir)),
        force_owned: inputs.force_owned,
        ..WindowsOptions::default()
    };
    WindowsPlatform::build(
        exe,
        inputs.config.clone(),
        inputs.feed,
        default_transport(),
        inputs.store,
        inputs.hooks,
        options,
    )
    .map(|p| p as Arc<dyn Platform>)
}

/// The `net`-feature HTTP transport (ureq + OS-native TLS).
fn default_transport() -> Arc<dyn Transport> {
    Arc::new(UreqTransport::new())
}

/// Target platform the feed is queried for (x86_64 Windows bundle).
pub fn target_platform() -> TargetPlatform {
    TargetPlatform {
        os: TargetOs::Windows,
        arch: TargetArch::current().unwrap_or(TargetArch::X86_64),
        install: rune_update::model::InstallKind::WindowsBundle,
    }
}

/// zapret-gui's [`UpdateHooks`]: single-instance profile lease + optional i18n
/// error formatting (the UI injects a formatter bound to its localization).
#[derive(Clone)]
pub struct ZapretHooks {
    format_error: Option<ErrorFormatter>,
}

/// Localized error formatter injected into [`ZapretHooks`].
type ErrorFormatter = Arc<dyn Fn(&str) -> String + Send + Sync>;

impl ZapretHooks {
    pub fn new() -> Self {
        Self { format_error: None }
    }

    /// Injects the UI's localized error formatter.
    pub fn with_error_formatter(
        mut self,
        f: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> Self {
        self.format_error = Some(Arc::new(f));
        self
    }
}

impl Default for ZapretHooks {
    fn default() -> Self {
        Self::new()
    }
}

impl UpdateHooks for ZapretHooks {
    /// zapret-gui enforces single instance with a named mutex before the
    /// updater starts — this process always holds the profile.
    fn holds_profile(&self) -> ProfileLease {
        ProfileLease::Held
    }

    fn format_error(&self, err: &str) -> String {
        match &self.format_error {
            Some(f) => f(err),
            None => format!("Update failed: {err}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune_update::feed::{CheckCtx, FeedOutcome, ManifestCache};
    use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};
    use std::io::Read;
    use tempfile::TempDir;

    /// In-memory loopback transport serving one canned manifest (kept local so
    /// infra tests never touch the network).
    struct LoopbackTransport {
        body: String,
        status: u16,
    }

    impl Transport for LoopbackTransport {
        fn get(&self, _req: &HttpRequest) -> Result<HttpResponse, TransportError> {
            Ok(HttpResponse {
                status: self.status,
                headers: vec![("content-type".into(), "application/json".into())],
                body: Box::new(std::io::Cursor::new(self.body.clone().into_bytes())),
            })
        }
    }

    fn ctx<'a>(
        transport: &'a dyn Transport,
        current: &'a str,
        cache: Option<&'a ManifestCache>,
    ) -> CheckCtx<'a> {
        CheckCtx {
            transport,
            platform: target_platform(),
            current_version: current,
            installed_sha256: None,
            build_channel: BuildChannel::Stable,
            feed_channel: "stable",
            rollout_bucket: 0,
            preferred_targets: &[],
            cache,
        }
    }

    /// The exact manifest shape `scripts/make-manifest.ps1` publishes.
    const MANIFEST: &str = r#"{
        "schema": 1,
        "app": "zapret-gui",
        "artifact": "zapret-gui",
        "channel": "stable",
        "sequence": 42,
        "release": {
            "version": "0.3.0",
            "notes": "Test release",
            "targets": {
                "windows-x86_64": {
                    "url": "https://github.com/skllfi2/zapret-gui/releases/download/v0.3.0/zapret-gui.exe",
                    "size": 1234,
                    "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
                },
                "windows-x64-setup": {
                    "url": "https://github.com/skllfi2/zapret-gui/releases/download/v0.3.0/zapret-gui-windows-x86_64-setup.exe",
                    "size": 5678,
                    "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
                }
            }
        }
    }"#;

    fn check(body: &str, current: &str) -> FeedOutcome {
        let transport = LoopbackTransport {
            body: body.to_owned(),
            status: 200,
        };
        let feed = StaticJsonFeed::new("https://example.invalid/latest.json");
        feed.check(&ctx(&transport, current, None)).unwrap()
    }

    #[test]
    fn config_passes_validation() {
        let dir = TempDir::new().unwrap();
        let cfg = build_updater_config(&UpdaterInputs {
            data_root: dir.path(),
            auto_check: true,
            install_on_quit: true,
        });
        cfg.validate().unwrap();
        assert_eq!(cfg.app_slug, APP_SLUG);
        assert_eq!(cfg.bundle_id, APP_ID);
        assert_eq!(cfg.feed_channel, "stable");
        assert_eq!(cfg.build_channel, BuildChannel::Stable);
        assert_eq!(cfg.gui_exe_names, vec![GUI_EXE.to_owned()]);
        assert_eq!(
            cfg.updates_dir.as_deref(),
            Some(dir.path().join("updates").as_path())
        );
        assert!(cfg.install_on_quit);
        assert!(cfg.auto_check);
        assert_eq!(cfg.initial_delay, INITIAL_DELAY);
        assert!(matches!(cfg.trust.signature_mode, SignatureMode::Disabled));
        assert!(matches!(
            cfg.trust.windows_publisher,
            WindowsPublisherPolicy::Disabled
        ));
    }

    #[test]
    fn phase_mapping_covers_every_view() {
        assert_eq!(phase_of(&View::Starting), UpdatePhase::Starting);
        assert_eq!(phase_of(&View::Disabled), UpdatePhase::Disabled);
        assert_eq!(phase_of(&View::Idle), UpdatePhase::Idle);
        assert_eq!(phase_of(&View::Checking), UpdatePhase::Checking);
        assert_eq!(
            phase_of(&View::Downloading("1.0".into())),
            UpdatePhase::Downloading
        );
        assert_eq!(phase_of(&View::UpToDate), UpdatePhase::UpToDate);
        assert_eq!(
            phase_of(&View::Installed("1.0".into())),
            UpdatePhase::Installed
        );
        assert_eq!(
            phase_of(&View::Ready("1.0".into())),
            UpdatePhase::Ready
        );
        assert_eq!(
            phase_of(&View::DownloadRequired("1.0".into())),
            UpdatePhase::DownloadRequired
        );
        assert_eq!(
            phase_of(&View::Installing("1.0".into())),
            UpdatePhase::Installing
        );
        assert_eq!(phase_of(&View::Error("boom".into())), UpdatePhase::Error);
    }

    #[test]
    fn mirror_extracts_version_and_error() {
        let snap = Snapshot {
            state: View::Ready("0.3.0".into()),
            progress: None,
            staging: Some("0.3.0".into()),
            version: "0.2.0".into(),
            channel: "stable".into(),
            quiet_until: None,
        };
        let m = mirror_of(&snap);
        assert_eq!(m.phase, UpdatePhase::Ready);
        assert_eq!(m.version.as_deref(), Some("0.3.0"));
        assert_eq!(m.staging.as_deref(), Some("0.3.0"));

        let snap = Snapshot {
            state: View::Error("net down".into()),
            ..snap
        };
        let m = mirror_of(&snap);
        assert_eq!(m.phase, UpdatePhase::Error);
        assert_eq!(m.error.as_deref(), Some("net down"));
    }

    #[test]
    fn manifest_selects_bare_exe_target() {
        match check(MANIFEST, "0.2.0") {
            FeedOutcome::Available(cand) => {
                assert_eq!(cand.offer.version, "0.3.0");
                assert_eq!(cand.target_key, TARGET_KEY_EXE);
                let payload = cand.offer.payload.as_ref().unwrap();
                assert!(payload.url.ends_with("zapret-gui.exe"));
                assert_eq!(payload.size, 1234);
                assert_eq!(payload.checksum.to_hex(), "a".repeat(64));
            }
            other => panic!("expected Available, got {other:?}"),
        }
    }

    #[test]
    fn manifest_same_version_is_up_to_date() {
        assert_eq!(check(MANIFEST, "0.3.0"), FeedOutcome::UpToDate);
    }

    #[test]
    fn manifest_older_version_is_up_to_date() {
        let older = MANIFEST.replace("\"0.3.0\"", "\"0.2.5\"");
        assert_eq!(check(&older, "0.3.0"), FeedOutcome::UpToDate);
    }

    #[test]
    fn manifest_without_targets_is_no_target() {
        let bare = r#"{"schema":1,"app":"zapret-gui","artifact":"zapret-gui","channel":"stable","sequence":1,"release":{"version":"0.3.0","targets":{}}}"#;
        assert_eq!(check(bare, "0.2.0"), FeedOutcome::NoTarget);
    }

    #[test]
    fn manifest_wrong_schema_is_rejected() {
        let bad = MANIFEST.replace("\"schema\": 1", "\"schema\": 2");
        let transport = LoopbackTransport {
            body: bad,
            status: 200,
        };
        let feed = StaticJsonFeed::new("https://example.invalid/latest.json");
        assert!(feed.check(&ctx(&transport, "0.2.0", None)).is_err());
    }

    #[test]
    fn setup_url_resolves_with_arch_alias() {
        let transport = LoopbackTransport {
            body: MANIFEST.to_owned(),
            status: 200,
        };
        let feed = StaticJsonFeed::new("https://example.invalid/latest.json");
        let c = ctx(&transport, "0.2.0", None);
        let url = feed.external_artifact_url(&c, "windows-x64-setup");
        assert!(url.unwrap().ends_with("-setup.exe"));
        let url = feed.external_artifact_url(&c, "windows-x86_64-setup");
        assert!(url.unwrap().ends_with("-setup.exe"));
    }

    #[test]
    fn github_feed_points_at_latest_download_asset() {
        let feed = GitHubReleasesFeed::latest_download(FEED_OWNER, FEED_REPO);
        assert_eq!(
            feed.latest_download_url().as_deref(),
            Some(&*format!(
                "https://github.com/{FEED_OWNER}/{FEED_REPO}/releases/latest/download/latest.json"
            ))
        );
    }

    #[test]
    fn product_spec_matches_receipt_contract() {
        let dir = TempDir::new().unwrap();
        let spec = product_spec(dir.path());
        assert_eq!(spec.name, "Zapret GUI");
        assert_eq!(spec.app_id, APP_ID);
        assert_eq!(spec.exe, "zapret-gui.exe");
        assert_eq!(spec.folder, crate::install::FOLDER);
        assert_eq!(spec.app, APP_SLUG);
        assert_eq!(spec.artifact, APP_SLUG);
        assert_eq!(spec.scheme, crate::install::SCHEME);
        assert_eq!(spec.feed_channel, "stable");
        assert!(!spec.protected_data_dirs.is_empty());
    }

    #[test]
    fn hooks_format_error_with_and_without_formatter() {
        let hooks = ZapretHooks::new();
        assert_eq!(hooks.format_error("x"), "Update failed: x");
        let hooks = hooks.with_error_formatter(|e| format!("RU:{e}"));
        assert_eq!(hooks.format_error("x"), "RU:x");
        assert!(matches!(hooks.holds_profile(), ProfileLease::Held));
    }

    #[test]
    fn loopback_transport_serves_body() {
        let transport = LoopbackTransport {
            body: MANIFEST.to_owned(),
            status: 200,
        };
        let mut resp = transport
            .get(&HttpRequest {
                url: "https://example.invalid/latest.json".into(),
                headers: vec![],
                timeout: None,
            })
            .unwrap();
        assert_eq!(resp.status, 200);
        let mut s = String::new();
        resp.body.by_ref().read_to_string(&mut s).unwrap();
        assert!(s.contains("\"schema\": 1"));
    }
}
