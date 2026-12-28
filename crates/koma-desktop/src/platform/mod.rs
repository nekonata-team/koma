//! Desktop surface geometry shared with the Electron bridge.

pub mod alt_scroll;

pub use crate::terminal_types::{OverlayState, SurfaceBounds};

pub fn platform_name() -> &'static str {
    std::env::consts::OS
}
