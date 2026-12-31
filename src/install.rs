//! Per-user Windows install identity and installer/uninstaller CLI dispatch
//! (`rune_update::win_install`).
//!
//! The app is its own installer target and its own uninstaller: a
//! `RNWINSETUP_V1`-overlay `setup.exe` (built with `rune bundle --format
//! win-setup`) installs into `%LOCALAPPDATA%\Programs\Zapret GUI` — closing any
//! running copy, staging the payload, swapping it in atomically, writing the
//! `install.json` receipt, and registering the Start menu shortcut, the Apps &
//! features uninstall entry and the notification identity. Apps & features
//! removal then runs `zapret-gui.exe --uninstall`, which is handled by the same
//! crate. User preferences live outside the install root (`data_dir`), so
//! reinstalls and updates never touch them.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use rune_update::win_install::cli::UninstallContext;
use rune_update::win_install::{
    InstallUiText, ProductSpec, WinInstallHostOptions, run_if_asked_with_options,
};

/// The app's executable in the install root.
pub const EXE: &str = "zapret-gui.exe";
/// Display name (Start menu shortcut, Apps & features, toast sender).
pub const NAME: &str = "Zapret GUI";
/// AppUserModelID and `HKCU\...\Uninstall\<app_id>` registry key. Must match the
/// `rune bundle` id (`[package.metadata.rune.bundle] id`): setup.exe records it in
/// its SetupMeta and `merge_onto` overwrites the host spec with it, so a mismatch
/// would make the receipt fail verification at uninstall time.
pub const APP_ID: &str = "io.github.skllfi2.zapret-gui";
/// Install folder under `%LOCALAPPDATA%\Programs\`.
pub const FOLDER: &str = "Zapret GUI";
/// URL protocol scheme registered alongside the install.
pub const SCHEME: &str = "zapret-gui";
/// Display publisher (Apps & features, PE CompanyName).
pub const PUBLISHER: &str = "ZYD Dev";
/// Project homepage (Apps & features `URLInfoAbout`).
pub const HOMEPAGE: &str = "https://github.com/skllfi2/zapret-gui";

/// The user data directory: `%APPDATA%\Zapret GUI`. Settings live here — the
/// installer owns the install root, and staged swaps replace it wholesale, so
/// preferences must never sit beside the exe.
pub fn data_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(|appdata| PathBuf::from(appdata).join(FOLDER))
}

/// The app's installation identity for `rune_update::win_install`: what
/// `setup.exe` records in its `SetupMeta`/receipt, what Apps & features shows,
/// and what `--uninstall` verifies before removing anything.
pub fn product_spec() -> ProductSpec {
    let mut spec = ProductSpec::new(NAME, APP_ID, EXE, env!("CARGO_PKG_VERSION"))
        .with_folder(FOLDER)
        .with_scheme(SCHEME)
        .with_publisher(PUBLISHER)
        .with_homepage(HOMEPAGE)
        .with_app_artifact(APP_ID, APP_ID);
    // The data dir must never be an install destination (or overlap one).
    if let Some(dir) = data_dir() {
        spec = spec.with_protected_data_dirs(vec![dir]);
    }
    spec
}

/// Intercepts the Windows installer/uninstaller invocations early in `main`,
/// before any GUI or storage initialization:
/// - a double-clicked `setup.exe` (attached `RNWINSETUP_V1` overlay),
/// - `--install-windows [--root <dir>] [--desktop-shortcut] [--no-launch] [--quiet]`,
/// - `--uninstall [--root <dir>] [--quiet] [--purge]` (Apps & features removal),
/// - the internal detached `--uninstall-cleanup` helper.
///
/// Normal launches return immediately without touching the filesystem or the
/// registry. Off Windows this is a no-op.
pub fn run_cli_if_asked() {
    #[cfg(windows)]
    {
        // before_remove: при --purge удаляем пользовательские данные (data_root,
        // в котором для ZYD совмещён каталог конфигурации с настройками) в
        // дополнение к корню установки. Выполняется в отдельном хелпере
        // --uninstall-cleanup после проверки владения и остановки копий под
        // root; ошибки там никогда не блокируют деинсталляцию.
        let before_remove: rune_update::win_install::cli::BeforeRemoveFn = Arc::new(
            move |ctx: &UninstallContext<'_>| {
                if ctx.purge {
                    if let Some(dir) = data_dir() {
                        let _ = std::fs::remove_dir_all(&dir);
                    }
                }
                Ok(())
            },
        );
        // Локализованный UI-текст инсталлятора/деинсталлятора (F2). ZYD пока
        // без системы языков, поэтому английский по умолчанию; Russian может
        // быть добавлен при вводе i18n, как в AppWatch (installer_ui_text).
        let ui_text = InstallUiText::default();

        run_if_asked_with_options(
            || Some(product_spec()),
            || data_dir().filter(|d| d.is_dir()),
            WinInstallHostOptions::new()
                .with_ui_text(ui_text)
                .with_before_remove(before_remove)
                .with_before_remove_timeout(Duration::from_secs(15)),
        );
    }
    #[cfg(not(windows))]
    {
        // No per-user Windows installer off Windows.
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn product_spec_carries_the_app_identity() {
        let spec = product_spec();
        assert_eq!(spec.name, NAME);
        assert_eq!(spec.app_id, APP_ID);
        assert_eq!(spec.exe, EXE);
        assert_eq!(spec.folder, FOLDER);
        assert_eq!(spec.publisher, PUBLISHER);
        assert_eq!(spec.homepage, HOMEPAGE);
        assert_eq!(spec.version, env!("CARGO_PKG_VERSION"));
        assert!(spec.effective_schemes().contains(&SCHEME.to_string()));
        // The data dir is protected from install-location validation when set.
        if let Some(dir) = data_dir() {
            assert!(spec.protected_data_dirs.contains(&dir));
        }
    }

    #[test]
    fn data_dir_sits_in_appdata_outside_any_install_root() {
        if let Some(dir) = data_dir() {
            assert!(dir.ends_with(FOLDER));
            assert!(dir.starts_with(std::env::var_os("APPDATA").unwrap()));
        }
    }
}
