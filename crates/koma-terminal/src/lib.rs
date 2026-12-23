//! UI-independent terminal session, PTY, input encoding, link detection, and render snapshots
//! backed by `libghostty-vt` (Kitty Keyboard + Kitty Graphics).

#[cfg(feature = "bench")]
pub mod bench;
pub mod input;
pub mod links;
pub mod pty;
pub mod session;
pub mod snapshot;

pub use libghostty_vt;

use std::path::PathBuf;
use std::sync::Once;

use libghostty_vt::color::Rgb as VtRgb;

pub use crate::input::{
    encode_key, encode_mouse, is_special_key, map_keycode, map_mods, parse_key_chord, KeyAction,
    KeyCode, KeyModifiers, MouseAction, MouseButton, MouseInput,
};
pub use crate::pty::{Pty, WakeCallback};
pub use crate::session::{apply_colors_to_terminal, DrainResult, GhosttySession, SessionGrid};
pub use crate::snapshot::{
    BgRun, CellDecoration, CursorShape, CursorSnapshot, GlyphCell, ImageLayer, KittyImageData,
    KittyImageFormat, KittyImagePlacement, RenderSnapshot, Rgba, UnderlineKind,
};

static INIT_PNG: Once = Once::new();

pub fn init_png_decoder() {
    INIT_PNG.call_once(|| {
        let _ = libghostty_vt::sys::PNG_DECODER
            .install_with(|| Box::leak(Box::new(libghostty_vt::sys::RustPngDecoder::new())));
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    pub(crate) fn to_vt(self) -> VtRgb {
        VtRgb {
            r: self.r,
            g: self.g,
            b: self.b,
        }
    }
}

impl From<[u8; 3]> for Rgb {
    fn from([r, g, b]: [u8; 3]) -> Self {
        Self { r, g, b }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TerminalColors {
    pub foreground: Option<Rgb>,
    pub background: Option<Rgb>,
    pub cursor: Option<Rgb>,
    pub palette: Vec<(u8, Rgb)>,
    pub background_opacity: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermProgramStatusState {
    Idle,
    Working,
    Blocked,
    Done,
    Error,
    Clear,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TermProgramStatusKind {
    #[default]
    None,
    Permission,
    Question,
    Auth,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TermProgramStatusEvent {
    pub state: TermProgramStatusState,
    pub kind: TermProgramStatusKind,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum KomaTermAction {
    TitleChanged(String),
    PwdChanged(String),
    Bell,
    Notification {
        title: String,
        body: String,
    },
    ProgramStatus(TermProgramStatusEvent),
    PromptStarted,
    ClipboardWrite(String),
    OpenLink(String),
    Exited,
    FileDropped {
        path: PathBuf,
    },
    PromptSubmitted,
    #[default]
    None,
}
