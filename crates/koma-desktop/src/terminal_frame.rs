//! Terminal snapshot conversion for the Canvas renderer, independent of N-API.

use koma_terminal::{
    CursorShape, CursorSnapshot, ImageLayer, KittyImageFormat, KittyImagePlacement, RenderSnapshot,
    Rgba,
};

use crate::terminal_types::{
    TerminalBackground, TerminalCursor, TerminalDecoration, TerminalFrame, TerminalGlyph,
    TerminalImage, TerminalImageLayer, TerminalImagePlacement, TerminalUnderline,
};

fn canvas_cursor(cursor: Option<CursorSnapshot>) -> Option<TerminalCursor> {
    cursor.map(|cursor| TerminalCursor {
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
    })
}

fn sort_image_placements(placements: &mut [KittyImagePlacement]) {
    placements.sort_by_key(|placement| placement.z);
}

fn css(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color.r, color.g, color.b, color.a
    )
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

fn image_key(image_id: u32, generation: u64) -> String {
    format!("{image_id}:{generation}")
}

impl TerminalFrame {
    pub fn from_snapshot(frame: RenderSnapshot, zoom_factor: f64) -> Self {
        let mut image_placements = frame.image_placements;
        sort_image_placements(&mut image_placements);
        Self {
            cols: frame.cols,
            rows: frame.rows,
            zoom_factor,
            kitty_report_all: frame.kitty_report_all,
            background: css(frame.default_bg),
            backgrounds: frame
                .bg_runs
                .into_iter()
                .map(|run| TerminalBackground {
                    row: run.row as u32,
                    start_col: run.start_col as u32,
                    end_col: run.end_col as u32,
                    color: css(run.color),
                })
                .collect(),
            glyphs: frame
                .glyphs
                .into_iter()
                .map(|glyph| TerminalGlyph {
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
                .map(|decoration| TerminalDecoration {
                    row: decoration.row as u32,
                    col: decoration.col as u32,
                    columns: u32::from(decoration.columns),
                    color: css(decoration.color),
                    underline: match decoration.underline {
                        koma_terminal::UnderlineKind::None => TerminalUnderline::None,
                        koma_terminal::UnderlineKind::Single => TerminalUnderline::Single,
                        koma_terminal::UnderlineKind::Double => TerminalUnderline::Double,
                        koma_terminal::UnderlineKind::Curly => TerminalUnderline::Curly,
                        koma_terminal::UnderlineKind::Dotted => TerminalUnderline::Dotted,
                        koma_terminal::UnderlineKind::Dashed => TerminalUnderline::Dashed,
                    },
                    strikethrough: decoration.strikethrough,
                    overline: decoration.overline,
                })
                .collect(),
            cursor: canvas_cursor(frame.cursor),
            images: frame
                .images
                .into_iter()
                .map(|img| TerminalImage {
                    key: image_key(img.image_id, img.generation),
                    width: img.width,
                    height: img.height,
                    rgba: to_rgba_bytes(img.format, img.pixels),
                })
                .collect(),
            image_placements: image_placements
                .into_iter()
                .map(|pl| TerminalImagePlacement {
                    key: image_key(pl.image_id, pl.generation),
                    layer: match pl.layer {
                        ImageLayer::BelowBg => TerminalImageLayer::BelowBg,
                        ImageLayer::BelowText => TerminalImageLayer::BelowText,
                        ImageLayer::AboveText => TerminalImageLayer::AboveText,
                    },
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
    use koma_terminal::ImageLayer;

    #[test]
    fn preserves_hidden_cursor_position_for_ime() {
        let cursor = canvas_cursor(Some(CursorSnapshot {
            col: 12,
            row: 19,
            shape: CursorShape::Block,
            visible: false,
            wide_tail: false,
            on_wide: false,
            color: Rgba::new(200, 200, 200, 230),
        }))
        .expect("hidden cursor should keep its coordinates");
        assert_eq!((cursor.col, cursor.row, cursor.columns), (12, 19, 1));
        assert!(!cursor.visible);
        assert_eq!(cursor.shape, "block");
        assert_eq!(cursor.color, "#c8c8c8e6");
    }

    #[test]
    fn sorts_image_placements_by_z_ascending() {
        let placement = |image_id, z| KittyImagePlacement {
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
        let mut placements = [placement(3, 5), placement(1, -2), placement(2, 0)];
        sort_image_placements(&mut placements);
        assert_eq!(placements.map(|p| p.image_id), [1, 2, 3]);
    }

    #[test]
    fn converts_kitty_image_pixels_to_canvas_rgba() {
        for (format, pixels, expected) in [
            (KittyImageFormat::Rgba, &[5, 6, 7, 8][..], [5, 6, 7, 8]),
            (KittyImageFormat::Rgb, &[5, 6, 7][..], [5, 6, 7, 255]),
            (KittyImageFormat::GrayAlpha, &[5, 8][..], [5, 5, 5, 8]),
            (KittyImageFormat::Gray, &[5][..], [5, 5, 5, 255]),
        ] {
            assert_eq!(to_rgba_bytes(format, pixels.to_vec()), expected);
        }
    }
}
