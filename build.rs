use std::fs;
use std::path::Path;

fn main() {
    // Copy zapret binaries and scripts to output directory
    let out_dir = std::env::var("OUT_DIR").unwrap();
    let target_dir = Path::new(&out_dir).parent().unwrap().parent().unwrap();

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
                        fs::copy(&src, &dst).ok();
                        println!("cargo:warning=Copied {}", file_name);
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
                        fs::copy(&src, &dst).ok();
                    }
                }
            }
        }
    }

    println!("cargo:rerun-if-changed=zapret/");
}
