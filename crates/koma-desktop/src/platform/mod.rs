//! Desktop surface geometry shared with the Electron bridge.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dpi_scale: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct OverlayState {
    pub visible: bool,
    pub focused: bool,
    pub z_order: i32,
}

pub fn platform_name() -> &'static str {
    std::env::consts::OS
}
