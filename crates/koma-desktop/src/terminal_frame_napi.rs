//! Canvas frame data exported by the desktop terminal poll.

use koma_terminal::{ImageLayer, RenderSnapshot};
use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;

use crate::terminal_frame::{canvas_cursor, css, sort_image_placements, to_rgba_bytes};

#[napi(object)]
pub struct JsTerminalFrame {
    pub background: String,
    pub backgrounds: Vec<JsTerminalBackground>,
    pub glyphs: Vec<JsTerminalGlyph>,
    pub decorations: Vec<JsTerminalDecoration>,
    pub cursor: Option<JsTerminalCursor>,
    pub images: Vec<JsTerminalImage>,
    pub image_placements: Vec<JsTerminalImagePlacement>,
    pub zoom_factor: f64,
    pub kitty_report_all: bool,
}

#[napi(object)]
pub struct JsTerminalImage {
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Uint8Array,
}

#[napi(object)]
pub struct JsTerminalImagePlacement {
    pub key: String,
    #[napi(ts_type = "'below-bg' | 'below-text' | 'above-text'")]
    pub layer: String,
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

#[napi(object)]
pub struct JsTerminalBackground {
    pub row: u32,
    pub start_col: u32,
    pub end_col: u32,
    pub color: String,
}

#[napi(object)]
pub struct JsTerminalGlyph {
    pub row: u32,
    pub col: u32,
    pub text: String,
    pub color: String,
    pub bold: bool,
    pub italic: bool,
}

#[napi(object)]
pub struct JsTerminalDecoration {
    pub row: u32,
    pub col: u32,
    pub columns: u32,
    pub color: String,
    #[napi(ts_type = "'none' | 'single' | 'double' | 'curly' | 'dotted' | 'dashed'")]
    pub underline: String,
    pub strikethrough: bool,
    pub overline: bool,
}

#[napi(object)]
pub struct JsTerminalCursor {
    pub row: u32,
    pub col: u32,
    pub columns: u32,
    pub visible: bool,
    pub shape: String,
    pub color: String,
}

fn image_key(image_id: u32, generation: u64) -> String {
    format!("{image_id}:{generation}")
}

impl JsTerminalFrame {
    pub fn from_snapshot(frame: RenderSnapshot, zoom_factor: f64) -> Self {
        let mut image_placements = frame.image_placements;
        sort_image_placements(&mut image_placements);
        Self {
            zoom_factor,
            kitty_report_all: frame.kitty_report_all,
            background: css(frame.default_bg),
            backgrounds: frame
                .bg_runs
                .into_iter()
                .map(|run| JsTerminalBackground {
                    row: run.row as u32,
                    start_col: run.start_col as u32,
                    end_col: run.end_col as u32,
                    color: css(run.color),
                })
                .collect(),
            glyphs: frame
                .glyphs
                .into_iter()
                .map(|glyph| JsTerminalGlyph {
                    row: glyph.row as u32,
                    col: glyph.col as u32,
                    text: glyph.text,
                    color: css(glyph.fg),
                    bold: glyph.bold,
                    italic: glyph.italic,
                })
                .collect(),
            decorations: frame
                .decorations
                .into_iter()
                .map(|decoration| JsTerminalDecoration {
                    row: decoration.row as u32,
                    col: decoration.col as u32,
                    columns: u32::from(decoration.columns),
                    color: css(decoration.color),
                    underline: match decoration.underline {
                        koma_terminal::UnderlineKind::None => "none",
                        koma_terminal::UnderlineKind::Single => "single",
                        koma_terminal::UnderlineKind::Double => "double",
                        koma_terminal::UnderlineKind::Curly => "curly",
                        koma_terminal::UnderlineKind::Dotted => "dotted",
                        koma_terminal::UnderlineKind::Dashed => "dashed",
                    }
                    .to_owned(),
                    strikethrough: decoration.strikethrough,
                    overline: decoration.overline,
                })
                .collect(),
            cursor: canvas_cursor(frame.cursor).map(|cursor| JsTerminalCursor {
                row: cursor.row,
                col: cursor.col,
                columns: cursor.columns,
                visible: cursor.visible,
                shape: cursor.shape,
                color: cursor.color,
            }),
            images: frame
                .images
                .into_iter()
                .map(|img| JsTerminalImage {
                    key: image_key(img.image_id, img.generation),
                    width: img.width,
                    height: img.height,
                    rgba: Uint8Array::new(to_rgba_bytes(img.format, img.pixels)),
                })
                .collect(),
            image_placements: image_placements
                .into_iter()
                .map(|pl| JsTerminalImagePlacement {
                    key: image_key(pl.image_id, pl.generation),
                    layer: match pl.layer {
                        ImageLayer::BelowBg => "below-bg",
                        ImageLayer::BelowText => "below-text",
                        ImageLayer::AboveText => "above-text",
                    }
                    .to_owned(),
                    col: pl.col,
                    row: pl.row,
                    offset_x: pl.offset_x,
                    offset_y: pl.offset_y,
                    width: pl.width,
                    height: pl.height,
                    uv_x: f64::from(pl.uv_rect[0]),
                    uv_y: f64::from(pl.uv_rect[1]),
                    uv_w: f64::from((pl.uv_rect[2] - pl.uv_rect[0]).max(0.0)),
                    uv_h: f64::from((pl.uv_rect[3] - pl.uv_rect[1]).max(0.0)),
                })
                .collect(),
        }
    }
}
