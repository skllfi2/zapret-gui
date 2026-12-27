pub mod components;
pub mod logs_view;
pub mod main_view;
pub mod settings_view;
pub mod views;

pub use components::StrategyButton;
pub use logs_view::LogsView;
pub use main_view::MainView;
pub use settings_view::SettingsView;
pub use views::{
    build_diagnostics_section,
    build_logs_section,
    build_service_section,
    build_settings_section,
    build_sidebar,
    build_strategies_section,
    build_titlebar,
};
