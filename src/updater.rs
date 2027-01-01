//! Update system for zapret binaries — archive-based with SHA256 verification.
//!
//! The upstream zapret-discord-youtube distributes its binaries inside release
//! archives (.zip/.tar.gz/.rar), not as standalone files. GitHub's Releases API
//! provides a canonical `sha256:<digest>` for every asset, which we use as the
//! checksum source to verify the downloaded archive before extraction.
//!
//! Flow: fetch latest release → compare with installed version (version.txt) →
//! download .zip → verify SHA256 → extract → install bin/ + lua/ → bump version.

use std::path::{Path, PathBuf};
use std::fs;
use std::io::BufReader;
use std::sync::OnceLock;
use serde::{Deserialize, Serialize};
use sha2::{Sha256, Digest};

const GITHUB_API_LATEST: &str =
    "https://api.github.com/repos/Flowseal/zapret-discord-youtube/releases/latest";

/// How long any GitHub/update HTTP call may take before it is abandoned. A
/// slow or unreachable endpoint must not hang a check (or the UI thread it
/// runs on) indefinitely.
const HTTP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// A blocking HTTP client with the shared timeout and user agent — every
/// update/network call goes through this so none can hang forever.
pub fn http_client() -> reqwest::blocking::Client {
    reqwest::blocking::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .user_agent("Zapret-GUI")
        .build()
        .unwrap_or_default()
}

/// A GitHub release asset with its canonical SHA256 digest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub download_url: String,
    pub size: u64,
    /// GitHub-provided digest, e.g. `"sha256:d684dd56..."`.
    pub digest: String,
}

impl ReleaseAsset {
    /// SHA256 hex without the `sha256:` prefix.
    pub fn sha256_hex(&self) -> Option<&str> {
        self.digest.strip_prefix("sha256:")
    }
}

/// Parsed GitHub release information.
#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub assets: Vec<ReleaseAsset>,
}

impl ReleaseInfo {
    /// The .zip asset (preferred — easiest to extract on Windows without extra deps).
    pub fn zip_asset(&self) -> Option<&ReleaseAsset> {
        self.assets.iter().find(|a| a.name.ends_with(".zip"))
    }
}

/// Information about a zapret bundle update.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BinaryUpdateInfo {
    /// Asset name, e.g. `zapret-discord-youtube-2.1.0.zip`.
    pub name: String,
    pub current_version: String,
    pub available_version: String,
    pub download_url: String,
    /// SHA256 hex of the archive (from GitHub digest).
    pub checksum: String,
    pub size_bytes: u64,
}

/// Status of the update check.
#[derive(Debug, Clone, PartialEq)]
pub enum UpdateCheckStatus {
    Idle,
    Checking,
    UpToDate,
    UpdateAvailable(Vec<BinaryUpdateInfo>),
    Error(String),
}

impl Default for UpdateCheckStatus {
    fn default() -> Self {
        UpdateCheckStatus::Idle
    }
}

/// A downloaded + verified + extracted zapret update awaiting installation.
/// Produced by [`BinaryUpdater::stage_update`] on a worker thread and consumed
/// by [`BinaryUpdater::install_staged`] on the UI thread once the service is
/// stopped — so the slow download runs while zapret keeps serving, and the
/// service stop covers only the brief install. `Send` so it crosses the apply
/// channel.
pub struct StagedUpdate {
    /// Temp dir holding the downloaded zip and its `extracted/` subtree.
    pub temp_dir: PathBuf,
    /// The zapret version the staged files carry (bumps `version.txt` on install).
    pub version: String,
}

impl StagedUpdate {
    /// The directory the update's `bin/` + `lua/` were extracted into.
    pub fn extract_dir(&self) -> PathBuf {
        self.temp_dir.join("extracted")
    }
}

/// Archive-based zapret updater with version tracking and SHA256 verification.
///
/// `zapret_dir` is the runtime zapret root: the folder containing `bin/` and
/// `lua/` (next to the executable). The installed version is tracked in
/// `<zapret_dir>/version.txt`.
#[derive(Debug)]
pub struct BinaryUpdater {
    zapret_dir: PathBuf,
    version_file: PathBuf,
}

impl BinaryUpdater {
    pub fn new(zapret_dir: PathBuf) -> Self {
        let version_file = zapret_dir.join("version.txt");
        Self { zapret_dir, version_file }
    }

    /// Currently installed version (from version.txt), if any.
    pub fn current_version(&self) -> Option<String> {
        fs::read_to_string(&self.version_file)
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    /// Scan current binaries (presence-based; version comes from version.txt).
    pub fn scan_current_binaries(&mut self) -> Result<Vec<(String, String)>, String> {
        let version = self.current_version().unwrap_or_else(|| "unknown".to_string());
        let mut out = Vec::new();
        if self.zapret_dir.join("bin").join("winws2.exe").exists() {
            out.push(("winws2.exe".to_string(), version.clone()));
        }
        if self.zapret_dir.join("bin").join("WinDivert.dll").exists() {
            out.push(("WinDivert.dll".to_string(), version));
        }
        Ok(out)
    }

    /// Fetch the latest release from GitHub (assets include SHA256 digests).
    pub fn fetch_latest_release(&self) -> Result<ReleaseInfo, String> {
        let response = http_client()
            .get(GITHUB_API_LATEST)
            .send()
            .map_err(|e| format!("Failed to query GitHub API: {}", e))?;

        if !response.status().is_success() {
            return Err(format!("GitHub API returned status: {}", response.status()));
        }

        let release: serde_json::Value = response
            .json()
            .map_err(|e| format!("Failed to parse GitHub response: {}", e))?;

        let version = release["tag_name"]
            .as_str()
            .ok_or("Missing tag_name in release")?
            .to_string();

        let assets = release["assets"]
            .as_array()
            .ok_or("Missing assets in release")?;

        let mut parsed = Vec::new();
        for a in assets {
            parsed.push(ReleaseAsset {
                name: a["name"].as_str().unwrap_or("").to_string(),
                download_url: a["browser_download_url"].as_str().unwrap_or("").to_string(),
                size: a["size"].as_u64().unwrap_or(0),
                digest: a["digest"].as_str().unwrap_or("").to_string(),
            });
        }

        Ok(ReleaseInfo { version, assets: parsed })
    }

    /// Check for updates: compare installed version with the latest release.
    /// Returns a single bundle update (the .zip) when a newer version exists.
    pub fn check_for_updates(&self) -> Result<Vec<BinaryUpdateInfo>, String> {
        let release = self.fetch_latest_release()?;
        let current = self.current_version().unwrap_or_default();

        if current == release.version {
            return Ok(Vec::new()); // already up to date
        }

        let zip = release
            .zip_asset()
            .ok_or("No .zip asset in the latest release")?;

        Ok(vec![BinaryUpdateInfo {
            name: zip.name.clone(),
            current_version: if current.is_empty() { "неизвестно".to_string() } else { current },
            available_version: release.version.clone(),
            download_url: zip.download_url.clone(),
            checksum: zip.sha256_hex().unwrap_or("").to_string(),
            size_bytes: zip.size,
        }])
    }

    /// Download + verify SHA256 + extract + install the zapret bundle.
    ///
    /// NOTE: the caller is responsible for stopping the zapret service before
    /// calling this (replacing winws2.exe / WinDivert64.sys while in use is unsafe)
    /// and restarting it afterwards.
    /// Download + verify + extract an update WITHOUT installing it. This is the
    /// slow part (~100 MB over the network) and runs off the UI thread while the
    /// zapret service keeps running — so the brief service stop is only the
    /// install, not the download (see `AppState::begin_binary_update`). Returns
    /// the staged files for [`install_staged`](Self::install_staged). On any
    /// failure the temp dir is removed (#7: no orphaned downloads on a failed
    /// stage).
    pub fn stage_update(&self, update: &BinaryUpdateInfo) -> Result<StagedUpdate, String> {
        // 1. Download the archive to a temp dir
        let temp_dir = Self::update_temp_dir();
        fs::create_dir_all(&temp_dir)
            .map_err(|e| format!("Failed to create temp dir: {}", e))?;

        let zip_path = temp_dir.join(&update.name);
        if let Err(e) = self.download_to(&update.download_url, &zip_path) {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(e);
        }

        // 2. Verify SHA256 against the GitHub-provided digest
        if !update.checksum.is_empty() {
            if let Err(e) = self.verify_checksum(&zip_path, &update.checksum) {
                let _ = fs::remove_dir_all(&temp_dir);
                return Err(format!("SHA256 verification failed: {}", e));
            }
        }

        // 3. Extract the archive
        let extract_dir = temp_dir.join("extracted");
        if let Err(e) = self.extract_zip(&zip_path, &extract_dir) {
            let _ = fs::remove_dir_all(&temp_dir);
            return Err(e);
        }

        Ok(StagedUpdate {
            temp_dir,
            version: update.available_version.clone(),
        })
    }

    /// Install staged files (bin/ + lua/, version bump) and remove the temp dir.
    /// This is the brief part that needs the zapret service stopped.
    pub fn install_staged(&self, staged: &StagedUpdate) -> Result<(), String> {
        let result = self
            .install_from_extracted(&staged.extract_dir(), &staged.version)
            .map_err(|e| {
                // Install failed: drop the staged temp dir (#7) — a retry
                // re-downloads rather than reusing a half-installed tree.
                let _ = fs::remove_dir_all(&staged.temp_dir);
                e
            })?;
        let _ = fs::remove_dir_all(&staged.temp_dir);
        Ok(result)
    }

    /// Synchronous convenience: stage then install in one call. The async apply
    /// path calls [`stage_update`](Self::stage_update) on a worker thread and
    /// [`install_staged`](Self::install_staged) on the UI thread instead.
    pub fn apply_update(&self, update: &BinaryUpdateInfo) -> Result<(), String> {
        let staged = self.stage_update(update)?;
        self.install_staged(&staged)
    }

    /// Download a URL to a local path.
    fn download_to(&self, url: &str, dest: &Path) -> Result<(), String> {
        // Single streaming download path (#8); the method form just names it.
        download_file(url, dest)
    }

    /// The download/staging directory: unpredictable (pid + clock nanos + a
    /// process counter) so nothing in shared temp can pre-create it, symlink
    /// into it, or have its old contents removed under us — the name is no
    /// longer guessable from the pid alone.
    fn update_temp_dir() -> PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        static BOOT_NANOS: OnceLock<u128> = OnceLock::new();
        let nanos = BOOT_NANOS.get_or_init(|| {
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        });
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!("zapret_update_{}_{}_{})", std::process::id(), nanos, n))
    }

    /// zip-slip guard: reject `..` segments, absolute paths and drive letters.
    fn is_safe_zip_entry(name: &str) -> bool {
        !(name.contains("..")
            || name.starts_with('/')
            || name.starts_with('\\')
            || name.chars().nth(1) == Some(':'))
    }

    /// Safe zip extraction — rejects path-traversal entries (`..`, absolute).
    fn extract_zip(&self, zip_path: &Path, dest: &Path) -> Result<(), String> {
        use zip::ZipArchive;

        let file = fs::File::open(zip_path)
            .map_err(|e| format!("Failed to open zip: {}", e))?;
        let mut archive = ZipArchive::new(BufReader::new(file))
            .map_err(|e| format!("Failed to read zip: {}", e))?;

        fs::create_dir_all(dest)
            .map_err(|e| format!("Failed to create extract dir: {}", e))?;

        for i in 0..archive.len() {
            let mut entry = archive
                .by_index(i)
                .map_err(|e| format!("Failed to read zip entry: {}", e))?;

            let name = entry.name().to_string();
            // Reject unsafe paths (zip-slip protection)
            if !Self::is_safe_zip_entry(&name) {
                continue;
            }

            let outpath = dest.join(&name);
            if entry.is_dir() {
                fs::create_dir_all(&outpath)
                    .map_err(|e| format!("Failed to create dir: {}", e))?;
            } else {
                if let Some(parent) = outpath.parent() {
                    fs::create_dir_all(parent)
                        .map_err(|e| format!("Failed to create parent dir: {}", e))?;
                }
                let mut outfile = fs::File::create(&outpath)
                    .map_err(|e| format!("Failed to create file: {}", e))?;
                std::io::copy(&mut entry, &mut outfile)
                    .map_err(|e| format!("Failed to extract {}: {}", name, e))?;
            }
        }

        Ok(())
    }

    /// Locate the extracted root folder and copy bin/ + lua/ into zapret_dir.
    fn install_from_extracted(&self, extract_dir: &Path, new_version: &str) -> Result<(), String> {
        // The archive typically has a single top-level folder; use it as root.
        let root = find_single_child(extract_dir).unwrap_or_else(|| extract_dir.to_path_buf());

        // Copy bin/ contents (winws2.exe, WinDivert.dll, WinDivert64.sys, ...)
        let src_bin = root.join("bin");
        if src_bin.exists() {
            let dst_bin = self.zapret_dir.join("bin");
            fs::create_dir_all(&dst_bin)
                .map_err(|e| format!("Failed to create bin dir: {}", e))?;
            copy_dir_contents(&src_bin, &dst_bin)?;
        }

        // Copy lua/ contents (strategy scripts)
        let src_lua = root.join("lua");
        if src_lua.exists() {
            let dst_lua = self.zapret_dir.join("lua");
            fs::create_dir_all(&dst_lua)
                .map_err(|e| format!("Failed to create lua dir: {}", e))?;
            copy_dir_contents(&src_lua, &dst_lua)?;
        }

        // Bump the tracked version
        fs::write(&self.version_file, new_version)
            .map_err(|e| format!("Failed to write version file: {}", e))?;

        Ok(())
    }

    /// Verify a file's SHA256 against an expected hex digest (case-insensitive).
    pub fn verify_checksum(&self, path: &Path, expected_checksum: &str) -> Result<(), String> {
        // Unified streaming verification (#8): delegate to the free function,
        // which hashes in 64 KiB chunks instead of buffering the whole file into
        // RAM. The old inline version read the entire archive before hashing.
        verify_file_checksum(path, expected_checksum)
    }
}

/// If `dir` contains exactly one entry, return its path (the archive root folder).
fn find_single_child(dir: &Path) -> Option<PathBuf> {
    let entries = fs::read_dir(dir).ok()?;
    let mut first = None;
    let mut count = 0;
    for e in entries.flatten() {
        first = Some(e.path());
        count += 1;
        if count > 1 {
            return None;
        }
    }
    if count == 1 {
        first
    } else {
        None
    }
}

/// Recursively copy the contents of `src` into `dst` (overwriting files).
fn copy_dir_contents(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst)
        .map_err(|e| format!("Failed to create dst dir: {}", e))?;
    for entry in fs::read_dir(src).map_err(|e| format!("Failed to read dir: {}", e))? {
        let entry = entry.map_err(|e| format!("Failed to read entry: {}", e))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            fs::create_dir_all(&to)
                .map_err(|e| format!("Failed to create dir: {}", e))?;
            copy_dir_contents(&from, &to)?;
        } else {
            fs::copy(&from, &to)
                .map_err(|e| format!("Failed to copy {:?}: {}", from, e))?;
        }
    }
    Ok(())
}

// ==================== Program (GUI) self-update ====================

/// GitHub releases API URL for the zapret-gui program itself. Asset convention:
/// a `zapret-gui.exe` asset with GitHub's `sha256:` digest; version = release
/// tag. The repository exists (skllfi2/zapret-gui) but has no releases yet —
/// `releases/latest` then answers 404, which [`ProgramUpdater::check`] reports
/// as [`ProgramUpdateStatus::NoReleases`] (honest "nothing to update to yet",
/// not an error). Empty only if the project is ever moved/de-featured.
pub const PROGRAM_RELEASES_LATEST: &str =
    "https://api.github.com/repos/skllfi2/zapret-gui/releases/latest";

/// Information about a zapret-gui (this program) update. A release ships two
/// self-update assets; which one applies depends on how the running copy was
/// installed (see [`ProgramUpdater::apply`]):
/// - the bare `zapret-gui.exe` — rename-swap, for a dev/build-tree copy;
/// - the `*setup*.exe` installer — `--install-windows`, for an owned
///   (setup.exe-installed) copy under `%LOCALAPPDATA%\Programs`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgramUpdateInfo {
    /// Release tag, e.g. "1.2.0".
    pub version: String,
    /// The running program's version (CARGO_PKG_VERSION).
    pub current_version: String,
    /// Bare `zapret-gui.exe` asset (dev-build rename-swap), if the release has one.
    pub exe_url: Option<String>,
    /// SHA256 hex of that asset (from the GitHub digest).
    pub exe_checksum: Option<String>,
    pub exe_size: u64,
    /// `*setup*.exe` installer asset (owned-install update), if the release has one.
    pub setup_url: Option<String>,
    /// SHA256 hex of that asset.
    pub setup_checksum: Option<String>,
    /// Size in bytes of the setup asset (0 when the release has none).
    pub setup_size: u64,
}

/// The download size (bytes) of the asset the self-update will actually fetch
/// for a copy of the given install type — the `*setup*.exe` installer for an
/// owned (setup.exe) install, the bare `zapret-gui.exe` for a build-tree copy.
/// Falls back to the other asset when the preferred one is absent from the
/// release, so the figure a view shows matches what [`ProgramUpdater::apply`]
/// downloads (and not the other asset's size).
pub fn applicable_update_size(info: &ProgramUpdateInfo, owned: bool) -> u64 {
    if owned {
        if info.setup_url.is_some() {
            info.setup_size
        } else {
            info.exe_size
        }
    } else if info.exe_url.is_some() {
        info.exe_size
    } else {
        info.setup_size
    }
}

/// Status of a program update check.
#[derive(Debug, Clone, PartialEq, Default)]
pub enum ProgramUpdateStatus {
    #[default]
    Idle,
    /// A check is running on a background thread (the result arrives through
    /// the poll drain); the row shows "проверяется…" meanwhile.
    Checking,
    /// `PROGRAM_RELEASES_LATEST` is not set — no repository to check.
    NotConfigured,
    /// The repository exists but has no published releases yet (GitHub answers
    /// 404 on `releases/latest`). Not an error — there is simply nothing to
    /// update to until the first release ships.
    NoReleases,
    UpToDate,
    Available(ProgramUpdateInfo),
    Error(String),
}

/// Strip a leading `v`/`V` and surrounding whitespace from a release tag or
/// version string, so the `v0.1.1` tag form and the bare `0.1.1` cargo version
/// compare equal. GitHub releases are commonly tagged `vX.Y.Z` while
/// `CARGO_PKG_VERSION` carries no prefix.
fn normalize_version(v: &str) -> String {
    v.trim().trim_start_matches(['v', 'V']).to_string()
}

/// Whether dotted version string `a` is strictly newer than `b`, comparing
/// segment by segment with numeric ordering where both parse as integers
/// (`0.1.10` > `0.1.2`), string ordering otherwise, and short versions padded
/// with `0` (`1.2` == `1.2.0`). A leading `v` is ignored on both sides.
fn version_newer(a: &str, b: &str) -> bool {
    let na = normalize_version(a);
    let nb = normalize_version(b);
    let mut as_: Vec<&str> = na.split('.').collect();
    let mut bs: Vec<&str> = nb.split('.').collect();
    let n = as_.len().max(bs.len());
    as_.resize(n, "0");
    bs.resize(n, "0");
    for (x, y) in as_.iter().zip(bs.iter()) {
        let ord = match (x.parse::<u64>().ok(), y.parse::<u64>().ok()) {
            (Some(p), Some(q)) => p.cmp(&q),
            _ => x.cmp(y),
        };
        if ord != std::cmp::Ordering::Equal {
            return ord == std::cmp::Ordering::Greater;
        }
    }
    false
}

/// Classify a GitHub `releases/latest` response into a [`ProgramUpdateStatus`].
/// Pure (status code + parsed JSON + the running version) so the whole verdict
/// logic — 404 → no releases, equal/older tag → up to date, strictly newer tag
/// with a `zapret-gui.exe` or `*setup*.exe` asset → available — is unit-testable
/// without a network.
pub fn classify_program_release(
    status: u16,
    release: &serde_json::Value,
    current_version: &str,
) -> Result<ProgramUpdateStatus, String> {
    if status == 404 {
        return Ok(ProgramUpdateStatus::NoReleases);
    }
    if !(200..300).contains(&status) {
        return Err(format!("GitHub API returned status: {}", status));
    }
    // Normalize the tag (strip a leading `v`) so `v0.1.1` and `0.1.1` match, and
    // only treat a *strictly newer* version as an update — an equal or older tag
    // (e.g. the running version re-tagged, or a rollback) leaves the program be.
    let version = normalize_version(
        release["tag_name"]
            .as_str()
            .ok_or("Missing tag_name in release")?,
    );
    if !version_newer(&version, current_version) {
        return Ok(ProgramUpdateStatus::UpToDate);
    }
    let assets = release["assets"]
        .as_array()
        .ok_or("Missing assets in release")?;
    // The bare exe (dev rename-swap) and the installer (owned-install update);
    // a release ships both, but either alone is still usable for its copy type.
    let name_of = |a: &serde_json::Value| a["name"].as_str().unwrap_or("").to_ascii_lowercase();
    let exe_asset = assets
        .iter()
        .find(|a| name_of(a) == "zapret-gui.exe");
    let setup_asset = assets
        .iter()
        .find(|a| name_of(a).ends_with(".exe") && name_of(a).contains("setup"));
    if exe_asset.is_none() && setup_asset.is_none() {
        return Err("The release has no zapret-gui.exe or setup.exe asset".to_string());
    }
    let digest_of = |a: &serde_json::Value| {
        a["digest"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches("sha256:")
            .to_string()
    };
    let url_of = |a: &serde_json::Value| {
        a["browser_download_url"].as_str().unwrap_or("").to_string()
    };
    Ok(ProgramUpdateStatus::Available(ProgramUpdateInfo {
        version,
        current_version: current_version.to_string(),
        exe_url: exe_asset.map(url_of),
        exe_checksum: exe_asset.map(digest_of),
        exe_size: exe_asset.and_then(|a| a["size"].as_u64()).unwrap_or(0),
        setup_url: setup_asset.map(url_of),
        setup_checksum: setup_asset.map(digest_of),
        setup_size: setup_asset.and_then(|a| a["size"].as_u64()).unwrap_or(0),
    }))
}

/// The program (GUI) self-updater. Checks the configured releases repo, then
/// applies the update by the copy's install type ([`Self::apply`]): an owned
/// (setup.exe) copy hands off to the installer's `--install-windows`; a
/// build-tree copy rename-swaps the bare exe (`exe → exe.old`, new → `exe`,
/// relaunch; `.old` is cleaned up on the next start).
pub struct ProgramUpdater;

impl ProgramUpdater {
    /// The running program's version.
    pub fn current_version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    /// Check the configured releases repo for a newer GUI build. Network-bound;
    /// the response classification lives in [`classify_program_release`] (pure,
    /// unit-tested without a network).
    pub fn check(&self) -> Result<ProgramUpdateStatus, String> {
        if PROGRAM_RELEASES_LATEST.is_empty() {
            return Ok(ProgramUpdateStatus::NotConfigured);
        }
        let response = http_client()
            .get(PROGRAM_RELEASES_LATEST)
            .send()
            .map_err(|e| format!("Failed to query GitHub API: {}", e))?;

        let status = response.status().as_u16();
        // A 404 (no releases yet) carries no useful JSON; Null is fine because
        // the classifier short-circuits on the status before reading the body.
        let release: serde_json::Value = response.json().unwrap_or_default();
        classify_program_release(status, &release, &Self::current_version())
    }

    /// Apply the update, choosing the path by how the running copy was
    /// installed:
    /// - **owned install** (a `setup.exe` put an `install.json` receipt beside
    ///   the exe): download the new `*setup*.exe`, verify it, and hand off to
    ///   the installer's own `--install-windows` path — it closes this process,
    ///   does the staged swap into `%LOCALAPPDATA%\Programs`, refreshes the
    ///   receipt, and relaunches. This ends the process (the swap needs it gone).
    /// - **dev/build-tree copy**: download the bare `zapret-gui.exe`, verify it,
    ///   and rename-swap it in place; the caller relaunches.
    pub fn apply(&self, update: &ProgramUpdateInfo) -> Result<(), String> {
        let owned = is_owned_install();
        let temp = self.download_verify(update, owned)?;
        if owned {
            self.handoff_to_installer(&temp)
        } else {
            self.swap_exe(&temp)
        }
    }

    /// Download + verify the update asset for the given install type into a temp
    /// file, WITHOUT applying it. Runs off the UI thread (the slow ~50-75 MB
    /// download); returns the staged temp path for the finalize step —
    /// [`handoff_to_installer`](Self::handoff_to_installer) for an owned copy,
    /// [`swap_exe`](Self::swap_exe) for a build-tree copy. On any failure the
    /// temp file is removed (#7: no orphaned downloads on a failed stage).
    pub fn download_verify(
        &self,
        update: &ProgramUpdateInfo,
        owned: bool,
    ) -> Result<PathBuf, String> {
        let (url, checksum, temp_name) = if owned {
            (
                update.setup_url.as_deref().ok_or(
                    "В релизе нет setup.exe — установленное приложение так не обновить",
                )?,
                update.setup_checksum.as_deref(),
                format!("zapret_gui_setup_{}.exe", std::process::id()),
            )
        } else {
            (
                update.exe_url.as_deref().ok_or(
                    "В релизе нет zapret-gui.exe — эту копию так не обновить",
                )?,
                update.exe_checksum.as_deref(),
                format!("zapret_gui_update_{}.exe", std::process::id()),
            )
        };
        let temp = std::env::temp_dir().join(temp_name);
        if let Err(e) = download_file(url, &temp) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if let Some(sum) = checksum.filter(|s| !s.is_empty()) {
            if let Err(e) = verify_file_checksum(&temp, sum) {
                let _ = fs::remove_file(&temp);
                return Err(format!("SHA256 verification failed: {}", e));
            }
        }
        Ok(temp)
    }

    /// Owned-install finalize: hand the staged setup.exe to the installer
    /// (`--install-windows`), which closes this process and swaps the install
    /// root. Does not return on success — the process exits so the swap can
    /// proceed.
    pub fn handoff_to_installer(&self, temp: &Path) -> Result<(), String> {
        spawn_installer(temp)?;
        // The installer close-runs this process and swaps the install root; exit
        // so the swap can proceed.
        std::process::exit(0);
    }

    /// Build-tree-copy finalize: rename-swap the staged exe into place. Windows
    /// allows renaming a running exe; the old image parks as `<exe>.old` and is
    /// cleaned up on the next start. The caller relaunches.
    ///
    /// Crash window (#9): between the two renames — `exe → exe.old`, then
    /// `temp → exe` — a kill or power-loss would leave no image at the exe path
    /// (the previous build survives as `.old`, recoverable by renaming it back).
    /// The window is ~ms (two adjacent syscalls) and this is the dev/build-tree
    /// path only: a production owned install updates through the installer's own
    /// staged swap, which closes the app first. Eliminating it entirely needs
    /// `ReplaceFileW` or a separate updater process — disproportionate for a
    /// millisecond window on the dev path, so it is documented rather than fixed.
    pub fn swap_exe(&self, temp: &Path) -> Result<(), String> {
        let exe =
            std::env::current_exe().map_err(|e| format!("Failed to get program path: {}", e))?;
        let old = exe.with_file_name(format!(
            "{}.old",
            exe.file_name().unwrap_or_default().to_string_lossy()
        ));
        let _ = fs::remove_file(&old);
        fs::rename(&exe, &old).map_err(|e| {
            let _ = fs::remove_file(temp);
            format!("Failed to swap the executable (close the app and retry): {}", e)
        })?;
        if let Err(e) = fs::rename(temp, &exe) {
            let _ = fs::rename(&old, &exe); // rollback
            return Err(format!("Failed to install the update: {}", e));
        }
        Ok(())
    }

    /// Remove the replaced binary of a previous self-update, if any.
    pub fn cleanup_old_binary() {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(name) = exe.file_name() {
                let old = exe.with_file_name(format!("{}.old", name.to_string_lossy()));
                let _ = fs::remove_file(old);
            }
        }
    }
}

/// The rune-update install receipt filename, written beside the exe in an
/// owned (setup.exe-installed) copy.
const INSTALL_RECEIPT: &str = "install.json";

/// Whether a directory holds a rune-update install receipt — i.e. the copy is
/// an owned (setup.exe) install rather than a bare build-tree exe.
pub fn has_install_receipt(dir: &Path) -> bool {
    dir.join(INSTALL_RECEIPT).is_file()
}

/// Whether the running exe is an owned (setup.exe) install: a receipt sits
/// beside it. Owned installs update through the installer; build-tree copies
/// rename-swap.
pub fn is_owned_install() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .map(|dir| has_install_receipt(&dir))
        .unwrap_or(false)
}

/// Spawn the downloaded installer detached (it survives this process exiting)
/// with `--install-windows --quiet`: rune-update's owned-install update path —
/// it close-runs the current process, does the staged swap into the install
/// root, refreshes the receipt, and relaunches the new build.
#[cfg(windows)]
fn spawn_installer(setup_exe: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    Command::new(setup_exe)
        .args(["--install-windows", "--quiet"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW)
        .spawn()
        .map_err(|e| format!("Не удалось запустить установщик обновления: {}", e))?;
    Ok(())
}

#[cfg(not(windows))]
fn spawn_installer(_setup_exe: &Path) -> Result<(), String> {
    Err("Обновление установленного приложения поддерживается только на Windows".to_string())
}

/// Download a URL to a local path (module-level twin of BinaryUpdater::download_to).
fn download_file(url: &str, dest: &Path) -> Result<(), String> {
    let mut response = http_client()
        .get(url)
        .send()
        .map_err(|e| format!("Failed to download: {}", e))?;

    if !response.status().is_success() {
        return Err(format!("Download failed with status: {}", response.status()));
    }

    // Stream the body straight to disk (#8) instead of buffering the whole
    // ~100 MB response in RAM. On a mid-stream failure a partial file is left
    // behind, which the caller's temp-cleanup (#7) removes; integrity is
    // guaranteed by the SHA256 verify that follows, not by the transfer.
    let mut file =
        fs::File::create(dest).map_err(|e| format!("Failed to create {}: {}", dest.display(), e))?;
    response
        .copy_to(&mut file)
        .map_err(|e| format!("Failed to write {}: {}", dest.display(), e))?;
    Ok(())
}

/// SHA256-verify a file against a hex digest, streamed (the exe is ~100 MB).
fn verify_file_checksum(path: &Path, expected: &str) -> Result<(), String> {
    use std::io::Read;

    if !path.exists() {
        return Err(format!("File not found: {:?}", path));
    }

    let mut file =
        fs::File::open(path).map_err(|e| format!("Failed to open file: {}", e))?;

    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| format!("Failed to read file: {}", e))?;
        if n == 0 {
            break;
        }
        hasher.update(&buffer[..n]);
    }
    let calculated = format!("{:x}", hasher.finalize());

    if calculated.to_lowercase() != expected.to_lowercase() {
        return Err(format!(
            "Checksum mismatch: expected {}, got {}",
            expected, calculated
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_binary_updater_creation() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        assert!(updater.current_version().is_none());
    }

    #[test]
    fn test_current_version_reads_file() {
        let temp_dir = TempDir::new().unwrap();
        fs::write(temp_dir.path().join("version.txt"), "2.0.0\n").unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        assert_eq!(updater.current_version(), Some("2.0.0".to_string()));
    }

    #[test]
    fn test_scan_current_binaries() {
        let temp_dir = TempDir::new().unwrap();
        let mut updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        fs::create_dir_all(temp_dir.path().join("bin")).unwrap();
        fs::write(temp_dir.path().join("bin").join("winws2.exe"), b"mock").unwrap();
        fs::write(temp_dir.path().join("bin").join("WinDivert.dll"), b"mock").unwrap();
        let binaries = updater.scan_current_binaries().unwrap();
        assert_eq!(binaries.len(), 2);
    }

    #[test]
    fn test_release_asset_sha256_hex() {
        let asset = ReleaseAsset {
            name: "x.zip".to_string(),
            download_url: "http://x".to_string(),
            size: 10,
            digest: "sha256:abcdef".to_string(),
        };
        assert_eq!(asset.sha256_hex(), Some("abcdef"));
    }

    #[test]
    fn test_release_info_zip_asset() {
        let info = ReleaseInfo {
            version: "2.0.0".to_string(),
            assets: vec![
                ReleaseAsset { name: "a.rar".into(), download_url: "".into(), size: 1, digest: "".into() },
                ReleaseAsset { name: "a.zip".into(), download_url: "http://z".into(), size: 2, digest: "sha256:z".into() },
            ],
        };
        assert_eq!(info.zip_asset().map(|a| a.name.as_str()), Some("a.zip"));
    }

    #[test]
    fn test_verify_checksum_valid() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        let content = b"test data";
        let file = temp_dir.path().join("t.bin");
        fs::write(&file, content).unwrap();
        let mut hasher = Sha256::new();
        hasher.update(content);
        let expected = format!("{:x}", hasher.finalize());
        assert!(updater.verify_checksum(&file, &expected).is_ok());
    }

    #[test]
    fn test_verify_checksum_invalid() {
        let temp_dir = TempDir::new().unwrap();
        let updater = BinaryUpdater::new(temp_dir.path().to_path_buf());
        let file = temp_dir.path().join("t.bin");
        fs::write(&file, b"data").unwrap();
        let wrong = "0".repeat(64);
        let err = updater.verify_checksum(&file, &wrong).unwrap_err();
        assert!(err.contains("Checksum mismatch"));
    }

    #[test]
    fn test_find_single_child() {
        let temp_dir = TempDir::new().unwrap();
        let root = temp_dir.path().join("zapret-2.0.0");
        fs::create_dir_all(&root).unwrap();
        assert_eq!(find_single_child(temp_dir.path()), Some(root));

        // Multiple children -> None
        fs::create_dir_all(temp_dir.path().join("other")).unwrap();
        assert_eq!(find_single_child(temp_dir.path()), None);
    }

    #[test]
    fn test_copy_dir_contents() {
        let temp_dir = TempDir::new().unwrap();
        let src = temp_dir.path().join("src");
        let dst = temp_dir.path().join("dst");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"A").unwrap();
        fs::write(src.join("sub").join("b.txt"), b"B").unwrap();

        copy_dir_contents(&src, &dst).unwrap();
        assert_eq!(fs::read(dst.join("a.txt")).unwrap(), b"A");
        assert_eq!(fs::read(dst.join("sub").join("b.txt")).unwrap(), b"B");
    }

    #[test]
    fn test_install_from_extracted() {
        let temp_dir = TempDir::new().unwrap();
        let zapret_dir = temp_dir.path().join("zapret");
        fs::create_dir_all(&zapret_dir).unwrap();
        let updater = BinaryUpdater::new(zapret_dir.clone());

        // Simulate extracted archive: zapret-2.1.0/bin/winws2.exe + lua/x.lua
        let extracted = temp_dir.path().join("extracted");
        let root = extracted.join("zapret-2.1.0");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::create_dir_all(root.join("lua")).unwrap();
        fs::write(root.join("bin").join("winws2.exe"), b"new-exe").unwrap();
        fs::write(root.join("lua").join("zapret-lib.lua"), b"new-lua").unwrap();

        updater.install_from_extracted(&extracted, "2.1.0").unwrap();

        assert_eq!(fs::read(zapret_dir.join("bin").join("winws2.exe")).unwrap(), b"new-exe");
        assert_eq!(fs::read(zapret_dir.join("lua").join("zapret-lib.lua")).unwrap(), b"new-lua");
        assert_eq!(updater.current_version(), Some("2.1.0".to_string()));
    }

    #[test]
    fn update_temp_dirs_are_unique_and_unpredictable() {
        // pid + boot nanos + counter: two calls never collide, and the name is
        // no longer guessable from the pid alone (shared-temp pre-creation).
        let a = BinaryUpdater::update_temp_dir();
        let b = BinaryUpdater::update_temp_dir();
        assert_ne!(a, b);
        let name = a.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with(&format!("zapret_update_{}", std::process::id())));
        assert!(name.starts_with("zapret_update_") && name.matches('_').count() >= 3);
    }

    #[test]
    fn zip_entries_reject_traversal_and_absolute_paths() {
        // Ordinary archive entries pass…
        assert!(BinaryUpdater::is_safe_zip_entry("bin/winws2.exe"));
        assert!(BinaryUpdater::is_safe_zip_entry("lua/general.lua"));
        assert!(BinaryUpdater::is_safe_zip_entry("zapret-2.7/bin/winws2.exe"));
        // …zip-slip and absolute paths do not.
        assert!(!BinaryUpdater::is_safe_zip_entry("../evil.exe"));
        assert!(!BinaryUpdater::is_safe_zip_entry("bin/../../evil.exe"));
        assert!(!BinaryUpdater::is_safe_zip_entry(".../evil.exe"));
        assert!(!BinaryUpdater::is_safe_zip_entry("/etc/passwd"));
        assert!(!BinaryUpdater::is_safe_zip_entry("\\Windows\\System32\\evil.dll"));
        assert!(!BinaryUpdater::is_safe_zip_entry("C:\\Windows\\evil.dll"));
        assert!(!BinaryUpdater::is_safe_zip_entry("C:evil.dll"));
    }
}
