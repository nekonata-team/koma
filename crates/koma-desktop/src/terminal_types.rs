//! Terminal inputs and Canvas snapshots shared with Electron.
use crate::desktop_types::{DesktopProgramStatusKind, DesktopProgramStatusStateInput};
use serde::{Deserialize, Serialize};
use ts_rs::TS;

#[derive(Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MouseAction {
    Press,
    Release,
    Motion,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Four,
    Five,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct SurfaceBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dpi_scale: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct OverlayState {
    pub visible: bool,
    pub focused: bool,
    pub z_order: i32,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalEnvVar {
    pub key: String,
    pub value: String,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSpawnOptions {
    pub koma_id: String,
    pub cols: u16,
    pub rows: u16,
    pub cell_px_w: u32,
    pub cell_px_h: u32,
    pub bounds: SurfaceBounds,
    #[ts(optional)]
    pub cwd: Option<String>,
    #[ts(optional)]
    pub shell: Option<String>,
    #[ts(optional)]
    pub command: Option<String>,
    #[ts(optional)]
    pub extra_env: Option<Vec<TerminalEnvVar>>,
    #[ts(optional)]
    pub dark: Option<bool>,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct KeyModifiers {
    pub shift: bool,
    pub control: bool,
    pub alt: bool,
    pub logo: bool,
}

#[derive(Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalMouseInput {
    pub x: f64,
    pub y: f64,
    pub width_px: u32,
    pub height_px: u32,
    pub cell_width_px: u32,
    pub cell_height_px: u32,
    pub action: MouseAction,
    #[ts(optional)]
    pub button: Option<MouseButton>,
    pub mods: KeyModifiers,
    pub any_button_pressed: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalNotification {
    pub title: String,
    pub body: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalProgramStatus {
    pub state: DesktopProgramStatusStateInput,
    pub kind: DesktopProgramStatusKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[derive(Default, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalPollResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub frame: Option<TerminalFrame>,
    pub exited: bool,
    pub bell: bool,
    pub prompt_started: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub title_changed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub pwd_changed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub clipboard_write: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub open_link: Option<String>,
    pub notifications: Vec<TerminalNotification>,
    pub program_statuses: Vec<TerminalProgramStatus>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalFrame {
    pub cols: u16,
    pub rows: u16,
    pub background: String,
    pub backgrounds: Vec<TerminalBackground>,
    pub glyphs: Vec<TerminalGlyph>,
    pub decorations: Vec<TerminalDecoration>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cursor: Option<TerminalCursor>,
    pub images: Vec<TerminalImage>,
    pub image_placements: Vec<TerminalImagePlacement>,
    pub zoom_factor: f64,
    pub kitty_report_all: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalImage {
    pub key: String,
    pub width: u32,
    pub height: u32,
    #[serde(with = "rgba_bytes")]
    #[ts(type = "Uint8Array")]
    pub rgba: Vec<u8>,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalImagePlacement {
    pub key: String,
    pub layer: TerminalImageLayer,
    pub col: f64,
    pub row: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub width: f64,
    pub height: f64,
    pub uv_x: f64,
    pub uv_y: f64,
    pub uv_w: f64,
    pub uv_h: f64,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalBackground {
    pub row: u32,
    pub start_col: u32,
    pub end_col: u32,
    pub color: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalGlyph {
    pub row: u32,
    pub col: u32,
    pub text: String,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalDecoration {
    pub row: u32,
    pub col: u32,
    pub columns: u32,
    pub color: String,
    pub underline: TerminalUnderline,
    pub strikethrough: bool,
    pub overline: bool,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TerminalCursor {
    pub row: u32,
    pub col: u32,
    pub columns: u32,
    pub visible: bool,
    pub shape: String,
    pub color: String,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum TerminalImageLayer {
    BelowBg,
    BelowText,
    AboveText,
}

#[derive(Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum TerminalUnderline {
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

// napi-rs maps bytes to a Buffer (Uint8Array), whereas Vec<u8> becomes number[].
mod rgba_bytes {
    pub fn serialize<S: serde::Serializer>(bytes: &[u8], serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bytes(bytes)
    }
}
