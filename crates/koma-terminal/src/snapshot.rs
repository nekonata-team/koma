//! UI-independent terminal render snapshot (cells, decorations, cursor, Kitty images).

use std::collections::HashSet;

use libghostty_vt::color::Rgb as VtRgb;
use libghostty_vt::kitty::graphics::ImageFormat;
use libghostty_vt::render::{ImageLayer as VtImageLayer, ImageProtocol};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::{StyleColor, Underline};
use libghostty_vt::terminal::CursorStyle as VtCursorShape;

use crate::session::GhosttySession;
use crate::Rgb;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(c: Rgb) -> Self {
        Self {
            r: c.r,
            g: c.g,
            b: c.b,
            a: 255,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnderlineKind {
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Block,
    Bar,
    Underline,
    HollowBlock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorSnapshot {
    pub col: u16,
    pub row: u16,
    pub shape: CursorShape,
    pub visible: bool,
    pub wide_tail: bool,
    pub on_wide: bool,
    pub color: Rgba,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BgRun {
    pub row: usize,
    pub start_col: usize,
    pub end_col: usize,
    pub color: Rgba,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GlyphCell {
    pub col: usize,
    pub row: usize,
    pub text: String,
    pub fg: Rgba,
    pub bold: bool,
    pub italic: bool,
    pub columns: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CellDecoration {
    pub col: usize,
    pub row: usize,
    pub columns: u8,
    pub color: Rgba,
    pub underline: UnderlineKind,
    pub strikethrough: bool,
    pub overline: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageLayer {
    BelowBg,
    BelowText,
    AboveText,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KittyImageFormat {
    Rgba,
    Rgb,
    GrayAlpha,
    Gray,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KittyImagePlacement {
    pub image_id: u32,
    pub generation: u64,
    pub layer: ImageLayer,
    pub z: i32,
    pub col: f64,
    pub row: f64,
    pub offset_x: f64,
    pub offset_y: f64,
    pub width: f64,
    pub height: f64,
    pub uv_rect: [f32; 4],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KittyImageData {
    pub image_id: u32,
    pub generation: u64,
    pub width: u32,
    pub height: u32,
    pub format: KittyImageFormat,
    pub pixels: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RenderSnapshot {
    pub cols: u16,
    pub rows: u16,
    pub dpi_factor: f64,
    pub default_fg: Rgba,
    pub default_bg: Rgba,
    pub cursor: Option<CursorSnapshot>,
    pub bg_runs: Vec<BgRun>,
    pub glyphs: Vec<GlyphCell>,
    pub decorations: Vec<CellDecoration>,
    pub image_placements: Vec<KittyImagePlacement>,
    pub images: Vec<KittyImageData>,
    pub active_image_keys: HashSet<(u32, u64)>,
    pub kitty_report_all: bool,
    pub exited: bool,
}

impl GhosttySession {
    /// Extracts a UI-independent render snapshot of the visible viewport,
    /// including cells, graphemes (CJK/emoji), text decorations, cursor, and Kitty images.
    /// `known_images` may contain `(image_id, generation)` pairs already uploaded by the host;
    /// only missing image payloads are copied into `RenderSnapshot::images`.
    pub fn render_snapshot(
        &mut self,
        dpi_factor: f64,
        has_focus: bool,
        known_images: &HashSet<(u32, u64)>,
    ) -> Result<RenderSnapshot, String> {
        let dpi = dpi_factor.max(1.0);
        let snapshot = self
            .render_state
            .update(&self.terminal)
            .map_err(|e| format!("RenderState::update: {e}"))?;

        let colors = snapshot.colors().ok();
        let def_bg_rgb = colors.as_ref().map(|c| c.background).unwrap_or(VtRgb {
            r: 0x1a,
            g: 0x1b,
            b: 0x26,
        });
        let def_fg_rgb = colors.as_ref().map(|c| c.foreground).unwrap_or(VtRgb {
            r: 0xa9,
            g: 0xb1,
            b: 0xd6,
        });
        let palette_ref = colors.as_ref().map(|c| &c.palette);
        let def_bg = Rgba::new(def_bg_rgb.r, def_bg_rgb.g, def_bg_rgb.b, 255);
        let def_fg = Rgba::new(def_fg_rgb.r, def_fg_rgb.g, def_fg_rgb.b, 255);

        let vt_cursor = snapshot.cursor().ok();
        let cursor_color = snapshot
            .cursor_color()
            .ok()
            .flatten()
            .map(|c| Rgba::new(c.r, c.g, c.b, 230))
            .unwrap_or_else(|| Rgba::new(def_fg.r, def_fg.g, def_fg.b, 230));

        let mut cursor_on_wide = false;
        let mut bg_runs = Vec::new();
        let mut glyphs = Vec::new();
        let mut decorations = Vec::new();
        let mut grapheme_buf = String::new();

        if let Ok(mut rows) = self.row_iter.update(&snapshot) {
            while let Some(row) = rows.next() {
                let vis_row = row.viewport_y().unwrap_or(0);
                if vis_row < 0 {
                    continue;
                }
                let row_idx = vis_row as usize;
                let selected = row.selection().ok().flatten();

                if let Ok(mut cells) = self.cell_iter.update(row) {
                    let mut col = 0usize;
                    let mut run: Option<(usize, usize, Rgba, bool)> = None;
                    while let Some(cell) = cells.next() {
                        let style = cell.style().unwrap_or_default();
                        let wide = cell
                            .raw_cell()
                            .ok()
                            .and_then(|c| c.wide().ok())
                            .unwrap_or(CellWide::Narrow);

                        if wide == CellWide::Wide
                            && vt_cursor.and_then(|c| c.viewport).is_some_and(|vp| {
                                row_idx == vp.y as usize
                                    && (col == vp.x as usize
                                        || (vp.at_wide_tail && col + 1 == vp.x as usize))
                            })
                        {
                            cursor_on_wide = true;
                        }

                        let mut fg_rgb = cell.fg_color().ok().flatten().unwrap_or(def_fg_rgb);
                        let mut bg_opt = cell.bg_color().ok().flatten();
                        if style.inverse {
                            let old_fg = fg_rgb;
                            fg_rgb = bg_opt.unwrap_or(def_bg_rgb);
                            bg_opt = Some(old_fg);
                        }

                        let is_selected = selected.is_some_and(|range| {
                            (usize::from(range.start_x)..=usize::from(range.end_x)).contains(&col)
                        });
                        let bg_rgba = if is_selected {
                            Some((Rgba::new(0x29, 0x2e, 0x42, 255), true))
                        } else {
                            bg_opt.map(|c| (Rgba::new(c.r, c.g, c.b, 255), false))
                        };

                        match (&mut run, bg_rgba) {
                            (Some((_, end, color, sel)), Some((c, s)))
                                if *color == c && *sel == s && *end == col =>
                            {
                                *end = col + 1;
                            }
                            (prev, next) => {
                                if let Some((start_col, end_col, color, sel)) = prev.take() {
                                    bg_runs.push(BgRun {
                                        row: row_idx,
                                        start_col,
                                        end_col,
                                        color,
                                        selected: sel,
                                    });
                                }
                                if let Some((c, s)) = next {
                                    *prev = Some((col, col + 1, c, s));
                                }
                            }
                        }

                        let is_spacer = matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead);
                        let alpha = if style.faint { 140 } else { 255 };
                        let fg_rgba = Rgba::new(fg_rgb.r, fg_rgb.g, fg_rgb.b, alpha);
                        let columns = if wide == CellWide::Wide { 2 } else { 1 };

                        if !is_spacer && !style.invisible {
                            let underline = match style.underline {
                                Underline::None => UnderlineKind::None,
                                Underline::Double => UnderlineKind::Double,
                                Underline::Curly => UnderlineKind::Curly,
                                Underline::Dotted => UnderlineKind::Dotted,
                                Underline::Dashed => UnderlineKind::Dashed,
                                _ => UnderlineKind::Single,
                            };
                            if underline != UnderlineKind::None
                                || style.strikethrough
                                || style.overline
                            {
                                let ul_color = match style.underline_color {
                                    StyleColor::Rgb(c) => Rgba::new(c.r, c.g, c.b, alpha),
                                    StyleColor::Palette(idx) => {
                                        if let Some(pal) = palette_ref {
                                            let c = pal[usize::from(idx.0)];
                                            Rgba::new(c.r, c.g, c.b, alpha)
                                        } else {
                                            fg_rgba
                                        }
                                    }
                                    StyleColor::None => fg_rgba,
                                };
                                decorations.push(CellDecoration {
                                    col,
                                    row: row_idx,
                                    columns,
                                    color: ul_color,
                                    underline,
                                    strikethrough: style.strikethrough,
                                    overline: style.overline,
                                });
                            }

                            grapheme_buf.clear();
                            if cell.graphemes_utf8(&mut grapheme_buf).is_ok()
                                && !grapheme_buf.is_empty()
                                && grapheme_buf != " "
                                && !grapheme_buf.starts_with('\u{10EEEE}')
                            {
                                glyphs.push(GlyphCell {
                                    col,
                                    row: row_idx,
                                    text: grapheme_buf.clone(),
                                    fg: fg_rgba,
                                    bold: style.bold,
                                    italic: style.italic,
                                    columns,
                                });
                            }
                        }

                        col += 1;
                    }
                    if let Some((start_col, end_col, color, sel)) = run.take() {
                        bg_runs.push(BgRun {
                            row: row_idx,
                            start_col,
                            end_col,
                            color,
                            selected: sel,
                        });
                    }
                }
            }
        }

        let mut image_placements = Vec::new();
        let mut images = Vec::new();
        let mut active_image_keys = HashSet::new();

        if let (Ok(mut img_iter), Ok(graphics)) = (
            self.image_iter.update(&snapshot),
            self.terminal.kitty_graphics(),
        ) {
            while let Some(pl) = img_iter.next() {
                if pl.protocol().ok() != Some(ImageProtocol::Kitty) {
                    continue;
                }
                let (Ok(image_id), Ok(gen), Ok(layer), Ok(z)) =
                    (pl.image_id(), pl.image_generation(), pl.layer(), pl.z())
                else {
                    continue;
                };
                let Some(img) = graphics.image(image_id) else {
                    continue;
                };
                let (Ok(img_w), Ok(img_h)) = (img.width(), img.height()) else {
                    continue;
                };
                if img_w == 0 || img_h == 0 {
                    continue;
                }

                let key = (image_id, gen);
                if active_image_keys.insert(key) && !known_images.contains(&key) {
                    if let (Ok(fmt), Ok(Some(pixels))) = (img.format(), img.data()) {
                        let format = match fmt {
                            ImageFormat::Rgba => Some(KittyImageFormat::Rgba),
                            ImageFormat::Rgb => Some(KittyImageFormat::Rgb),
                            ImageFormat::GrayAlpha => Some(KittyImageFormat::GrayAlpha),
                            ImageFormat::Gray => Some(KittyImageFormat::Gray),
                            _ => None,
                        };
                        if let Some(format) = format {
                            images.push(KittyImageData {
                                image_id,
                                generation: gen,
                                width: img_w,
                                height: img_h,
                                format,
                                pixels: pixels.to_vec(),
                            });
                        }
                    }
                }

                let layer = match layer {
                    VtImageLayer::BelowBackground => ImageLayer::BelowBg,
                    VtImageLayer::BelowText => ImageLayer::BelowText,
                    VtImageLayer::AboveText => ImageLayer::AboveText,
                };

                let sx = pl.source_x().unwrap_or(0) as f32 / img_w as f32;
                let sy = pl.source_y().unwrap_or(0) as f32 / img_h as f32;
                let raw_sw = pl.source_width().unwrap_or(img_w);
                let raw_sh = pl.source_height().unwrap_or(img_h);
                let sw = (if raw_sw == 0 { img_w } else { raw_sw }) as f32 / img_w as f32;
                let sh = (if raw_sh == 0 { img_h } else { raw_sh }) as f32 / img_h as f32;

                image_placements.push(KittyImagePlacement {
                    image_id,
                    generation: gen,
                    layer,
                    z,
                    col: f64::from(pl.viewport_col().unwrap_or(0)),
                    row: f64::from(pl.viewport_row().unwrap_or(0)),
                    offset_x: f64::from(pl.cell_offset_x().unwrap_or(0)) / dpi,
                    offset_y: f64::from(pl.cell_offset_y().unwrap_or(0)) / dpi,
                    width: f64::from(pl.pixel_width().unwrap_or(img_w)) / dpi,
                    height: f64::from(pl.pixel_height().unwrap_or(img_h)) / dpi,
                    uv_rect: [sx, sy, (sx + sw).min(1.0), (sy + sh).min(1.0)],
                });
            }
        }

        let cursor = vt_cursor.and_then(|c| {
            let vp = c.viewport?;
            let shape = if !has_focus {
                CursorShape::HollowBlock
            } else {
                match c.visual_style {
                    VtCursorShape::Bar => CursorShape::Bar,
                    VtCursorShape::Underline => CursorShape::Underline,
                    VtCursorShape::BlockHollow => CursorShape::HollowBlock,
                    _ => CursorShape::Block,
                }
            };
            Some(CursorSnapshot {
                col: vp.x,
                row: vp.y,
                shape,
                visible: c.visible,
                wide_tail: vp.at_wide_tail,
                on_wide: cursor_on_wide,
                color: cursor_color,
            })
        });

        Ok(RenderSnapshot {
            cols: self.cols,
            rows: self.rows,
            dpi_factor: dpi,
            default_fg: def_fg,
            default_bg: def_bg,
            cursor,
            bg_runs,
            glyphs,
            decorations,
            image_placements,
            images,
            active_image_keys,
            kitty_report_all: self.kitty_report_all(),
            exited: self.exited,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{SessionGrid, TerminalColors};

    #[cfg(unix)]
    #[test]
    fn snapshot_captures_japanese_emoji_decorations_and_dpi() {
        let mut session = GhosttySession::spawn(
            SessionGrid {
                cols: 40,
                rows: 6,
                cell_px_w: 16,
                cell_px_h: 32,
            },
            None,
            Some("/bin/sh"),
            Some("printf '日本語🎉\\e[1;4:3;38;2;255;128;0m装飾\\e[0m\\r'"),
            &[],
            &TerminalColors::default(),
            None,
        )
        .unwrap();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut snap = None;
        while std::time::Instant::now() < deadline {
            let _ = session.drain();
            let s = session.render_snapshot(2.0, true, &HashSet::new()).unwrap();
            if s.glyphs.iter().any(|g| g.text == "飾") {
                snap = Some(s);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let snap = snap.expect("expected Japanese/emoji/decorated glyphs in snapshot");
        assert_eq!(snap.dpi_factor, 2.0);
        assert!(snap.cursor.is_some_and(|cursor| cursor.on_wide));
        assert!(snap.glyphs.iter().any(|g| g.text == "日" && g.columns == 2));
        assert!(snap.glyphs.iter().any(|g| g.text == "🎉" && g.columns == 2));
        assert!(snap
            .glyphs
            .iter()
            .any(|g| { g.text == "飾" && g.bold && g.fg == Rgba::new(255, 128, 0, 255) }));
        assert!(snap
            .decorations
            .iter()
            .any(|d| d.underline == UnderlineKind::Curly));
    }

    #[cfg(unix)]
    #[test]
    fn snapshot_captures_kitty_graphics_and_scales_by_dpi() {
        // 1x1 red RGBA pixel: base64("AAAA")? No, red = [255, 0, 0, 255] = "/wAA/w=="
        let mut session = GhosttySession::spawn(
            SessionGrid {
                cols: 20,
                rows: 6,
                cell_px_w: 10,
                cell_px_h: 20,
            },
            None,
            Some("/bin/sh"),
            Some("printf '\\e_Ga=T,f=32,s=1,v=1,c=2,r=1;/wAA/w==\\e\\\\'"),
            &[],
            &TerminalColors::default(),
            None,
        )
        .unwrap();

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut known = HashSet::new();
        let mut found = None;
        while std::time::Instant::now() < deadline {
            let _ = session.drain();
            let s = session.render_snapshot(2.0, true, &known).unwrap();
            if !s.image_placements.is_empty() {
                found = Some(s);
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }

        let snap = found.expect("expected Kitty image placement");
        assert_eq!(snap.images.len(), 1);
        assert_eq!(snap.images[0].width, 1);
        assert_eq!(snap.images[0].height, 1);
        assert_eq!(snap.images[0].pixels, vec![255, 0, 0, 255]);
        let pl = &snap.image_placements[0];
        let w_at_2x = pl.width;
        known.extend(snap.active_image_keys.iter().copied());

        // Second snapshot with known_images does not re-copy pixel buffer,
        // and changing DPI to 1.0 doubles the logical pixel width.
        let snap_1x = session.render_snapshot(1.0, true, &known).unwrap();
        assert!(snap_1x.images.is_empty());
        assert_eq!(snap_1x.image_placements.len(), 1);
        assert!((snap_1x.image_placements[0].width - w_at_2x * 2.0).abs() < 0.01);
    }
}
