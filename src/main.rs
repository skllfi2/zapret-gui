mod app;
mod config;
mod diagnostics;
mod ui;
mod zapret;

use app::AppState;

fn main() {
    env_logger::init();

    let state = AppState::new();
    
    // Rune application entry point
    // This will be expanded with proper window setup
    println!("Zapret GUI starting...");
    println!("State initialized: {:?}", state);
}
