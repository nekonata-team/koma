pub mod contract;
mod desktop_session;
mod desktop_snapshot;
pub mod desktop_types;
pub mod ghostty_config;
#[cfg(not(test))]
mod napi;
mod palette;
pub mod platform;
pub mod profile_lifecycle;
pub mod terminal;
mod terminal_frame;
pub mod terminal_lifecycle;
pub mod terminal_types;
