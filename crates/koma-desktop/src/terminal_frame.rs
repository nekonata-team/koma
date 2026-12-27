//! Terminal snapshot conversion for the Canvas renderer, independent of N-API.

use koma_terminal::{CursorShape, CursorSnapshot, KittyImageFormat, KittyImagePlacement, Rgba};

pub(crate) struct CanvasCursor {
    pub row: u32,
    pub col: u32,
    pub columns: u32,
    pub visible: bool,
    pub shape: String,
    pub color: String,
}

pub(crate) fn canvas_cursor(cursor: Option<CursorSnapshot>) -> Option<CanvasCursor> {
    cursor.map(|cursor| CanvasCursor {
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

pub(crate) fn sort_image_placements(placements: &mut [KittyImagePlacement]) {
    placements.sort_by_key(|placement| placement.z);
}

pub(crate) fn css(color: Rgba) -> String {
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        color.r, color.g, color.b, color.a
    )
}

pub(crate) fn to_rgba_bytes(format: KittyImageFormat, pixels: Vec<u8>) -> Vec<u8> {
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
