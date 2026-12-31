use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // Copy zapret binaries and scripts next to the executable: the app's
    // zapret_root() is the exe's directory. OUT_DIR's layout varies between
    // cargo releases (build/<pkg>-<hash>/out vs build/<pkg>/<hash>/out since
    // cargo 1.101), so a fixed number of parent() hops lands in the wrong
    // place on one of them — walk up to the profile directory (debug/release)
    // and take its parent as the target dir.
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let target_dir = profile_target_dir(Path::new(&out_dir));

    let zapret_dir = Path::new("zapret");
    
    // Copy bin/ directory
    let bin_src = zapret_dir.join("bin");
    let bin_dst = target_dir.join("bin");
    
    if bin_src.exists() {
        fs::create_dir_all(&bin_dst).ok();
        
        if let Ok(entries) = fs::read_dir(&bin_src) {
            for entry in entries.flatten() {
                if let Some(file_name) = entry.file_name().to_str() {
                    let src = entry.path();
                    let dst = bin_dst.join(file_name);
                    
                    if src.is_file() {
                        // Silent on success; warn only on a real copy failure
                        // (the old code warned per copied file and swallowed
                        // errors with .ok(), so a missing winws2.exe was silent).
                        if let Err(e) = fs::copy(&src, &dst) {
                            println!("cargo:warning=Failed to copy bin/{}: {}", file_name, e);
                        }
                    }
                }
            }
        }
    }

    // Copy lua/ directory
    let lua_src = zapret_dir.join("lua");
    let lua_dst = target_dir.join("lua");
    
    if lua_src.exists() {
        fs::create_dir_all(&lua_dst).ok();
        
        if let Ok(entries) = fs::read_dir(&lua_src) {
            for entry in entries.flatten() {
                if let Some(file_name) = entry.file_name().to_str() {
                    let src = entry.path();
                    let dst = lua_dst.join(file_name);
                    
                    if src.is_file() {
                        if let Err(e) = fs::copy(&src, &dst) {
                            println!("cargo:warning=Failed to copy lua/{}: {}", file_name, e);
                        }
                    }
                }
            }
        }
    }

    // Copy lists/ and utils/ (preserve what's already in place: the app edits
    // lists and persists the YouTube WS mode there, so only missing files copy)
    copy_missing_tree(&zapret_dir.join("lists"), &target_dir.join("lists"));
    copy_missing_tree(&zapret_dir.join("utils"), &target_dir.join("utils"));

    // Seed version.txt with the bundled zapret release (zapret/version.txt records
    // which flowseal release the bin/lua in zapret/ came from). Copy-if-missing:
    // the binary updater rewrites the staged copy on install, and that newer value
    // must survive rebuilds.
    let version_src = zapret_dir.join("version.txt");
    let version_dst = target_dir.join("version.txt");
    if version_src.is_file() && !version_dst.exists() {
        if let Err(e) = fs::copy(&version_src, &version_dst) {
            println!("cargo:warning=Failed to seed version.txt: {}", e);
        }
    }

    // Copy every *.bat next to the exe: the strategy picker skips service*.bat
    // when enumerating (strategy.rs), but service.bat itself is runtime — the
    // strategy bats `call service.bat` for status/updates/game-filter/YT-WS/
    // user-lists loading, and the test suite runs the bats via `cmd /c`.
    if let Ok(entries) = fs::read_dir(zapret_dir) {
        for entry in entries.flatten() {
            let src = entry.path();
            if let Some(name) = src.file_name().and_then(|n| n.to_str()) {
                let lower = name.to_lowercase();
                if src.is_file() && lower.ends_with(".bat") {
                    if let Err(e) = fs::copy(&src, target_dir.join(name)) {
                        println!("cargo:warning=Failed to copy {}: {}", name, e);
                    }
                }
            }
        }
    }

    // Embed the app icon into the exe: Rune does not load the executable's icon
    // by itself (see its app_icon docs), so without a resource the window falls
    // back to the default Windows icon in the taskbar, Alt-Tab and Explorer.
    // Warn, not fail: a machine without the SDK's rc.exe still builds — the
    // icon just stays the default one.
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/zapret-gui.ico");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Failed to embed app icon: {e}");
        }
    }

    println!("cargo:rerun-if-changed=zapret/");
    println!("cargo:rerun-if-changed=assets/zapret-gui.ico");
}

/// The profile directory (`target/debug`, `target/release`, …) the build
/// script's OUT_DIR lives under — the directory the executable lands in.
/// Walks up from OUT_DIR to the first `debug`/`release` segment — immune to
/// cargo's build-dir layout changes (`build/<pkg>-<hash>/out` vs
/// `build/<pkg>/<hash>/out`). Falls back to `<manifest>/target/<PROFILE>` for
/// custom `--profile` names (cargo sets PROFILE for build scripts).
fn profile_target_dir(out_dir: &Path) -> PathBuf {
    let mut cur = Some(out_dir);
    while let Some(dir) = cur {
        let named = dir.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if named == "debug" || named == "release" {
            return dir.to_path_buf();
        }
        cur = dir.parent();
    }
    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());
    Path::new(&std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR is set by cargo"))
        .join("target")
        .join(profile)
}

/// Recursively copy files from `src` to `dst`, skipping anything already in `dst`.
fn copy_missing_tree(src: &Path, dst: &Path) {
    let Ok(entries) = fs::read_dir(src) else { return };
    // The tree's own root: top-level files copy into it, so it must exist
    // (subdirectories get their own create_dir_all below).
    fs::create_dir_all(dst).ok();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let target = dst.join(&name);
        if path.is_dir() {
            fs::create_dir_all(&target).ok();
            copy_missing_tree(&path, &target);
        } else if path.is_file() && !target.exists() {
            if let Err(e) = fs::copy(&path, &target) {
                println!("cargo:warning=Failed to copy {}: {}", target.display(), e);
            }
        }
    }
}
