//! Integration tests for the zapret-gui self-update service.
//!
//! These tests exercise the full check cycle without touching the network:
//! config assembly → feed construction → manifest check via loopback transport
//! → feed outcome. They mirror the `updater_service::tests` unit suite but run
//! from the `tests/` directory against the public API, validating that the
//! loopback feed path works end-to-end for the `DownloadRequired` fallback
//! (bare `.exe` = `PayloadFormat::Installer`, so in-app rename-swap does not
//! apply on Windows).

use rune_update::feed::{CheckCtx, Feed, FeedOutcome, StaticJsonFeed};
use rune_update::hooks::UpdateHooks;
use rune_update::model::BuildChannel;
use rune_update::transport::{HttpRequest, HttpResponse, Transport, TransportError};

use zapret_gui::updater_service::{
    build_feed, build_updater_config, feed_override_url, feed_is_loopback, product_spec,
    UpdaterInputs,
};
use zapret_gui::updater_service::{FEED_OWNER, FEED_REPO, GUI_EXE, INITIAL_DELAY, TARGET_KEY_EXE};
use zapret_gui::{install, updater_service};

/// In-memory loopback transport serving one canned manifest (schema: 1).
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

/// The exact manifest shape `scripts/make-manifest.ps1` publishes, with a
/// strictly newer version than the running build.
const MANIFEST_V031: &str = r#"{
    "schema": 1,
    "app": "zapret-gui",
    "artifact": "zapret-gui",
    "channel": "stable",
    "sequence": 101,
    "release": {
        "version": "0.3.1",
        "notes": "Integration test release",
        "targets": {
            "windows-x86_64": {
                "url": "https://github.com/skllfi2/zapret-gui/releases/download/v0.3.1/zapret-gui.exe",
                "size": 1234,
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            },
            "windows-x64-setup": {
                "url": "https://github.com/skllfi2/zapret-gui/releases/download/v0.3.1/zapret-gui-windows-x86_64-setup.exe",
                "size": 5678,
                "sha256": "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"
            }
        }
    }
}"#;

/// Manifest with the same version as the running build (0.3.0).
const MANIFEST_SAME_VERSION: &str = r#"{
    "schema": 1,
    "app": "zapret-gui",
    "artifact": "zapret-gui",
    "channel": "stable",
    "sequence": 101,
    "release": {
        "version": "0.3.0",
        "notes": "Same version",
        "targets": {
            "windows-x86_64": {
                "url": "https://github.com/skllfi2/zapret-gui/releases/download/v0.3.0/zapret-gui.exe",
                "size": 1234,
                "sha256": "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
            }
        }
    }
}"#;

fn check_ctx<'a>(transport: &'a dyn Transport, current: &'a str) -> CheckCtx<'a> {
    CheckCtx {
        transport,
        platform: zapret_gui::updater_service::target_platform(),
        current_version: current,
        installed_sha256: None,
        build_channel: BuildChannel::Stable,
        feed_channel: "stable",
        rollout_bucket: 0,
        preferred_targets: &[],
        cache: None,
    }
}

fn feed_check(transport: &LoopbackTransport, current: &str) -> FeedOutcome {
    let feed = StaticJsonFeed::new("https://example.invalid/latest.json");
    feed.check(&check_ctx(transport, current)).unwrap()
}

#[test]
fn config_passes_validation_and_matches_contract() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = build_updater_config(&UpdaterInputs {
        data_root: dir.path(),
        auto_check: true,
        install_on_quit: true,
    });
    cfg.validate().unwrap();
    assert_eq!(cfg.app_slug, "zapret-gui");
    assert_eq!(cfg.bundle_id, "io.github.skllfi2.zapret-gui");
    assert_eq!(cfg.current_version, env!("CARGO_PKG_VERSION"));
    assert_eq!(cfg.feed_channel, "stable");
    assert_eq!(cfg.initial_delay, INITIAL_DELAY);
    assert_eq!(cfg.check_interval, std::time::Duration::from_secs(6 * 60 * 60));
    assert_eq!(cfg.gui_exe_names, vec![GUI_EXE.to_owned()]);
    assert!(cfg.install_on_quit);
    assert!(cfg.auto_check);
}

#[test]
fn github_feed_url_is_zero_rate_limit_cdn() {
    let feed = rune_update::feed::GitHubReleasesFeed::latest_download(FEED_OWNER, FEED_REPO);
    let url = feed.latest_download_url().unwrap();
    assert_eq!(
        url,
        format!(
            "https://github.com/{}/{}/releases/latest/download/latest.json",
            FEED_OWNER, FEED_REPO
        )
    );
}

#[test]
fn feed_override_is_none_in_release_build() {
    // In a release build there is no feed override; debug builds may honour
    // ZAPRET_GUI_UPDATE_FEED. This test documents the release behaviour.
    assert!(!feed_is_loopback());
    assert!(feed_override_url().is_none());
}

#[test]
fn newer_manifest_yields_available_with_bare_exe_target() {
    let transport = LoopbackTransport {
        body: MANIFEST_V031.to_owned(),
        status: 200,
    };
    match feed_check(&transport, "0.3.0") {
        FeedOutcome::Available(cand) => {
            assert_eq!(cand.offer.version, "0.3.1");
            assert_eq!(cand.target_key, TARGET_KEY_EXE);
            let payload = cand.offer.payload.unwrap();
            assert!(payload.url.ends_with("zapret-gui.exe"));
            assert_eq!(payload.size, 1234);
            assert_eq!(payload.checksum.to_hex(), "a".repeat(64));
        }
        other => panic!("expected Available, got {other:?}"),
    }
}

#[test]
fn same_version_manifest_is_up_to_date() {
    let transport = LoopbackTransport {
        body: MANIFEST_SAME_VERSION.to_owned(),
        status: 200,
    };
    assert_eq!(feed_check(&transport, "0.3.0"), FeedOutcome::UpToDate);
}

#[test]
fn setup_target_resolves_external_download_url() {
    let transport = LoopbackTransport {
        body: MANIFEST_V031.to_owned(),
        status: 200,
    };
    let feed = StaticJsonFeed::new("https://example.invalid/latest.json");
    let ctx = check_ctx(&transport, "0.3.0");
    // The setup target is the external-download fallback for owned installs.
    let url = feed.external_artifact_url(&ctx, "windows-x64-setup");
    assert!(url.unwrap().ends_with("-setup.exe"));
    // The x86_64 alias also resolves.
    let url = feed.external_artifact_url(&ctx, "windows-x86_64-setup");
    assert!(url.unwrap().ends_with("-setup.exe"));
}

#[test]
fn product_spec_matches_install_receipt_contract() {
    let dir = tempfile::tempdir().unwrap();
    let spec = product_spec(dir.path());
    assert_eq!(spec.name, "Zapret GUI");
    assert_eq!(spec.app_id, "io.github.skllfi2.zapret-gui");
    assert_eq!(spec.exe, "zapret-gui.exe");
    assert_eq!(spec.folder, install::FOLDER);
    assert_eq!(spec.app, "zapret-gui");
    assert_eq!(spec.artifact, "zapret-gui");
    assert_eq!(spec.scheme, install::SCHEME);
    assert_eq!(spec.feed_channel, "stable");
    assert!(!spec.protected_data_dirs.is_empty());
}

#[test]
fn hooks_format_error_wraps_with_prefix() {
    let hooks = updater_service::ZapretHooks::new().with_error_formatter(|e| format!("zyd:{e}"));
    assert_eq!(hooks.format_error("disk full"), "zyd:disk full");
}
