//! Canvas frame data exported by the desktop terminal poll.

use koma_terminal::{CursorShape, ImageLayer, KittyImageFormat, RenderSnapshot, Rgba};
use napi::bindgen_prelude::Uint8Array;
use napi_derive::napi;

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

fn css(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color.r, color.g, color.b, color.a
    )
}

fn image_key(image_id: u32, generation: u64) -> String {
    format!("{image_id}:{generation}")
}

fn to_rgba_bytes(format: KittyImageFormat, pixels: Vec<u8>) -> Vec<u8> {
    match format {
        KittyImageFormat::Rgba => pixels,
        KittyImageFormat::Rgb => {
            let mut out = Vec::with_capacity((pixels.len() / 3) * 4);
            for chunk in pixels.chunks_exact(3) {
                out.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
            out
        }
        KittyImageFormat::GrayAlpha => {
            let mut out = Vec::with_capacity((pixels.len() / 2) * 4);
            for chunk in pixels.chunks_exact(2) {
                out.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
            out
        }
        KittyImageFormat::Gray => {
            let mut out = Vec::with_capacity(pixels.len() * 4);
            for gray in pixels {
                out.extend_from_slice(&[gray, gray, gray, 255]);
            }
            out
        }
    }
}

impl JsTerminalFrame {
    pub fn from_snapshot(frame: RenderSnapshot, zoom_factor: f64) -> Self {
        let mut image_placements = frame.image_placements;
        image_placements.sort_by_key(|pl| pl.z);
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
            cursor: frame.cursor.map(|cursor| JsTerminalCursor {
                row: u32::from(cursor.row),
                col: u32::from(cursor.col).saturating_sub(u32::from(cursor.wide_tail)),
                columns: if cursor.on_wide { 2 } else { 1 },
                visible: cursor.visible,
                shape: match cursor.shape {
                    CursorShape::Block => "block",
                    CursorShape::Bar => "bar",
                    CursorShape::Underline => "underline",
                    CursorShape::HollowBlock => "hollow",
                }
                .to_owned(),
                color: css(cursor.color),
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

#[cfg(test)]
mod tests {
    use super::*;
    use koma_terminal::{CursorSnapshot, KittyImagePlacement};

    #[test]
    fn preserves_hidden_cursor_position_for_ime() {
        let snap = RenderSnapshot {
            cols: 80,
            rows: 24,
            dpi_factor: 1.0,
            default_fg: Rgba::new(255, 255, 255, 255),
            default_bg: Rgba::new(0, 0, 0, 255),
            bg_runs: Vec::new(),
            glyphs: Vec::new(),
            decorations: Vec::new(),
            cursor: Some(CursorSnapshot {
                col: 12,
                row: 19,
                shape: CursorShape::Block,
                visible: false,
                wide_tail: false,
                on_wide: false,
                color: Rgba::new(200, 200, 200, 230),
            }),
            images: Vec::new(),
            image_placements: Vec::new(),
            active_image_keys: std::collections::HashSet::new(),
            kitty_report_all: false,
            exited: false,
        };
        let frame = JsTerminalFrame::from_snapshot(snap, 1.0);
        let cursor = frame
            .cursor
            .expect("hidden cursor should keep its coordinates");
        assert_eq!(cursor.col, 12);
        assert_eq!(cursor.row, 19);
        assert!(!cursor.visible);
    }

    #[test]
    fn sorts_image_placements_by_z_ascending() {
        let placement = |image_id: u32, z: i32| KittyImagePlacement {
            image_id,
            generation: 1,
            layer: ImageLayer::BelowText,
            z,
            col: 0.0,
            row: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
            width: 10.0,
            height: 10.0,
            uv_rect: [0.0, 0.0, 1.0, 1.0],
        };
        let snap = RenderSnapshot {
            cols: 80,
            rows: 24,
            dpi_factor: 1.0,
            default_fg: Rgba::new(255, 255, 255, 255),
            default_bg: Rgba::new(0, 0, 0, 255),
            bg_runs: Vec::new(),
            glyphs: Vec::new(),
            decorations: Vec::new(),
            cursor: None,
            images: Vec::new(),
            image_placements: vec![placement(3, 5), placement(1, -2), placement(2, 0)],
            active_image_keys: std::collections::HashSet::new(),
            kitty_report_all: false,
            exited: false,
        };
        let frame = JsTerminalFrame::from_snapshot(snap, 1.0);
        let keys: Vec<&str> = frame
            .image_placements
            .iter()
            .map(|p| p.key.as_str())
            .collect();
        assert_eq!(keys, vec!["1:1", "2:1", "3:1"]);
    }
}
