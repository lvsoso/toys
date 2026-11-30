//! Desktop integration. All native objects are owned and used on the UI thread.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlatformEvent {
    Toggle(u32),
    Open,
    Settings,
    Quit,
}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "macos")]
pub use macos::{Desktop, PanelWindow, accessory_mode, activate_existing, interface_locale};
