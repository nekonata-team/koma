//! Koma terminal widget backed by `libghostty-vt` (Kitty Keyboard + Kitty Graphics).

#[cfg(feature = "bench")]
pub mod bench;
mod input;
mod links;
mod pty;
mod session;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Once;

use libghostty_vt::color::Rgb as VtRgb;
use libghostty_vt::effect::ClipboardMime;
use libghostty_vt::fmt::{Format as FmtFormat, Formatter};
use libghostty_vt::grid_ref::TrackedGridRef;
use libghostty_vt::key::{self, KittyKeyFlags};
use libghostty_vt::kitty::graphics::ImageFormat;
use libghostty_vt::mode::Mode;
use libghostty_vt::mouse;
use libghostty_vt::paste::{Options as PasteOptions, Source as PasteSource};
use libghostty_vt::point::{Coordinate, Point as GridPoint, Space};
use libghostty_vt::render::{ImageLayer, ImageProtocol};
use libghostty_vt::screen::CellWide;
use libghostty_vt::style::{StyleColor, Underline};
use libghostty_vt::terminal::{CursorStyle, ScrollViewport};
use libghostty_vt::unicode;
use makepad_widgets::event::ScrollPhase;
use makepad_widgets::makepad_draw::shader::draw_text::{FontFamily, PreparedGlyph};
use makepad_widgets::makepad_platform::thread::SignalToUI;
use makepad_widgets::text::geom::Point;
use makepad_widgets::*;

use crate::input::{encode_key, is_special_key, map_mods, parse_key_chord};
use crate::session::{apply_colors_to_terminal, GhosttySession};

const PAD_X: f64 = 6.0;
const PAD_Y: f64 = 4.0;
const FACE_BOLD: u8 = 1;
const FACE_ITALIC: u8 = 2;

const SELECTION_COLOR: Vec4f = Vec4f {
    x: 0x29 as f32 / 255.0,
    y: 0x2e as f32 / 255.0,
    z: 0x42 as f32 / 255.0,
    w: 1.0,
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

#[derive(Clone, Default)]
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

#[derive(Clone, Debug, Default)]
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

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    set_type_default() do #(DrawCellBg::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #x1a1b26
        pixel: fn() {
            return vec4(self.color.rgb * self.color.a, self.color.a)
        }
    }

    set_type_default() do #(DrawTermUnderline::script_shader(vm)) {
        ..mod.draw.DrawQuad
        color: #xc0caf5
        kind: 1.0
        on: fn(a: float) {
            return vec4(self.color.rgb * self.color.a * a, self.color.a * a)
        }
        pixel: fn() {
            if self.kind < 1.5 {
                return self.on(1.0)
            }
            if self.kind < 2.5 {
                if self.pos.y < 0.33 || self.pos.y > 0.66 {
                    return self.on(1.0)
                }
                return self.on(0.0)
            }
            if self.kind < 3.5 {
                let center = 0.5 + sin(self.pos.x * self.rect_size.x * 1.2) * 0.3
                if abs(self.pos.y - center) < 0.22 {
                    return self.on(1.0)
                }
                return self.on(0.0)
            }
            if self.kind < 4.5 {
                if modf(self.pos.x * self.rect_size.x, 3.0) < 1.5 {
                    return self.on(1.0)
                }
                return self.on(0.0)
            }
            if modf(self.pos.x * self.rect_size.x, 8.0) < 5.0 {
                return self.on(1.0)
            }
            return self.on(0.0)
        }
    }

    set_type_default() do #(DrawKittyImage::script_shader(vm)) {
        ..mod.draw.DrawQuad
        image: texture_2d(float)
        uv_rect: vec4(0.0, 0.0, 1.0, 1.0)
        pixel: fn() {
            let uv = vec2(
                mix(self.uv_rect.x, self.uv_rect.z, self.pos.x),
                mix(self.uv_rect.y, self.uv_rect.w, self.pos.y)
            )
            let c = self.image.sample(uv)
            return vec4(c.rgb * c.a, c.a)
        }
    }

    mod.widgets.KomaTermBase = #(KomaTerm::register_widget(vm))

    mod.widgets.KomaTerm = set_type_default() do mod.widgets.KomaTermBase {
        width: Fill
        height: Fill
        font_size: 13.0
        draw_text +: {
            text_style: theme.font_code {
                line_spacing: 1.0
            }
        }
        bold_text_style: theme.font_code {
            line_spacing: 1.0
        }
    }
}

#[derive(Script, ScriptHook)]
#[repr(C)]
struct DrawCellBg {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    color: Vec4f,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
struct DrawTermUnderline {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    color: Vec4f,
    #[live]
    kind: f32,
}

#[derive(Script, ScriptHook)]
#[repr(C)]
struct DrawKittyImage {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    uv_rect: Vec4f,
}

#[derive(Clone, Copy)]
struct CachedGlyph {
    glyph: PreparedGlyph,
    font_size_in_lpxs: f32,
    x_offset_in_lpxs: f32,
    y_offset_in_lpxs: f32,
}

struct ImagePlacementDraw {
    image_id: u32,
    generation: u64,
    layer: ImageLayer,
    z: i32,
    rect: Rect,
    uv_rect: Vec4f,
}

struct BgRun {
    rect: Rect,
    color: Vec4f,
}

struct GlyphDraw {
    col: usize,
    row: usize,
    x: f64,
    y: f64,
    ch: char,
    cluster: Option<String>,
    color: Vec4f,
    face: u8,
    columns: u8,
}

struct DecoDraw {
    x: f64,
    y: f64,
    w: f64,
    color: Vec4f,
    kind: f32,
    strike: bool,
    overline: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct DrawCacheKey {
    dpi_bits: u64,
    has_focus: bool,
    ligatures: bool,
}

#[derive(Default)]
struct DrawScratch {
    placements: Vec<ImagePlacementDraw>,
    active_keys: HashSet<(u32, u64)>,
    bg_runs: Vec<BgRun>,
    glyphs: Vec<GlyphDraw>,
    decos: Vec<DecoDraw>,
    grapheme: String,
    ligature_run: String,
}

impl DrawScratch {
    fn clear(&mut self) {
        self.placements.clear();
        self.active_keys.clear();
        self.bg_runs.clear();
        self.glyphs.clear();
        self.decos.clear();
        self.grapheme.clear();
        self.ligature_run.clear();
    }
}

#[derive(Script, ScriptHook, Widget)]
pub struct KomaTerm {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[redraw]
    #[live]
    draw_list: DrawList2d,
    #[live]
    draw_bg: DrawCellBg,
    #[live]
    draw_text: DrawText,
    #[live]
    bold_text_style: TextStyle,
    #[rust]
    italic_family: Option<FontFamily>,
    #[rust]
    bold_italic_family: Option<FontFamily>,
    #[live]
    draw_underline: DrawTermUnderline,
    #[live]
    draw_image: DrawKittyImage,
    #[live(true)]
    focus_on_first_draw: bool,
    #[live(13.0)]
    font_size: f64,
    #[area]
    #[rust]
    area: Area,
    #[rust]
    rect: Rect,
    #[rust]
    cell_w: f64,
    #[rust]
    cell_h: f64,
    #[rust]
    cell_baseline: f64,
    #[rust(1.0)]
    dpi_factor: f64,
    #[rust(1.0)]
    presentation_font_scale: f64,
    #[rust((1.0, 0.0))]
    cell_height_adjustment: (f64, f64),
    #[rust]
    system_fonts_configured: bool,
    #[rust]
    color_overrides: TerminalColors,
    #[rust]
    took_focus: bool,
    #[rust]
    ime_preedit: String,
    #[rust]
    cursor_ime_pos: Vec2d,
    #[rust]
    session: Option<GhosttySession>,
    #[rust]
    texture_cache: HashMap<(u32, u64), Texture>,
    #[rust]
    glyph_cache: HashMap<(char, u8, u8), Option<CachedGlyph>>,
    #[rust]
    run_cache: HashMap<(String, u8, Option<u8>), Option<Vec<CachedGlyph>>>,
    #[rust]
    glyph_cache_key: (u64, u64, u64, u64),
    #[rust]
    selection_anchor: Option<(TrackedGridRef, u32)>,
    #[rust]
    pressed_link: Option<String>,
    #[rust]
    last_draw_key: Option<DrawCacheKey>,
    #[rust]
    draw_scratch: DrawScratch,

    #[rust]
    pub cwd: Option<PathBuf>,
    #[rust]
    pub shell: Option<String>,
    #[rust]
    pub command: Option<String>,
    #[rust]
    pub copy_on_select: bool,
    #[rust]
    pub ligatures: bool,
    #[rust]
    pub env: Vec<(String, String)>,
}

impl KomaTerm {
    pub fn apply_system_font_families(
        &mut self,
        cx: &mut Cx,
        regular: &[String],
        bold: &[String],
        bold_weight: f32,
    ) {
        if regular.is_empty() && bold.is_empty() {
            return;
        }
        cx.with_vm(|vm| {
            let source: ScriptValue = self.source.clone().into();
            let Some(source) = source.as_object() else {
                return;
            };
            if !regular.is_empty() {
                if let Some(style) = vm
                    .value(source, id!(draw_text))
                    .as_object()
                    .and_then(|draw| vm.value(draw, id!(text_style)).as_object())
                {
                    self.draw_text.text_style.font_family =
                        system_font_family(vm, style, regular.iter(), 400.0, false);
                    self.italic_family =
                        Some(system_font_family(vm, style, regular.iter(), 400.0, true));
                }
            }
            if let Some(style) = vm.value(source, id!(bold_text_style)).as_object() {
                self.bold_text_style.font_family =
                    system_font_family(vm, style, bold.iter().chain(regular), bold_weight, false);
                self.bold_italic_family = Some(system_font_family(
                    vm,
                    style,
                    bold.iter().chain(regular),
                    bold_weight,
                    true,
                ));
                self.system_fonts_configured = true;
            }
        });
        self.glyph_cache.clear();
        self.run_cache.clear();
        self.invalidate_draw_cache();
        self.redraw_self(cx);
    }

    fn invalidate_draw_cache(&mut self) {
        self.last_draw_key = None;
    }

    fn current_draw_cache_key(&self, cx: &Cx, dpi: f64) -> DrawCacheKey {
        DrawCacheKey {
            dpi_bits: dpi.to_bits(),
            has_focus: cx.has_key_focus(self.area),
            ligatures: self.ligatures,
        }
    }

    fn redraw_self(&self, cx: &mut Cx) {
        self.draw_list.redraw(cx);
    }

    fn current_ime_pos(&self) -> Vec2d {
        if self.cursor_ime_pos.y > 0.0 {
            self.cursor_ime_pos
        } else {
            dvec2(PAD_X, PAD_Y + self.cell_h)
        }
    }

    fn show_ime(&self, cx: &mut Cx) {
        cx.show_text_ime(self.area, self.current_ime_pos());
    }

    pub fn apply_font_overrides(
        &mut self,
        font_size: Option<f64>,
        bold_weight: Option<f32>,
        height_scale: f64,
        height_pixels: f64,
    ) {
        if let Some(size) = font_size {
            self.font_size = size.clamp(6.0, 48.0);
        }
        if let Some(weight) = bold_weight {
            self.bold_text_style.font_family = self
                .bold_text_style
                .font_family
                .with_axes(&[(u32::from_be_bytes(*b"wght"), weight)]);
            if let Some(family) = self.bold_italic_family.take() {
                self.bold_italic_family =
                    Some(family.with_axes(&[(u32::from_be_bytes(*b"wght"), weight)]));
            }
        }
        self.cell_height_adjustment = (height_scale, height_pixels);
        self.glyph_cache.clear();
        self.run_cache.clear();
        self.invalidate_draw_cache();
    }

    pub fn set_color_overrides(&mut self, colors: TerminalColors) {
        self.color_overrides = colors;
        self.invalidate_draw_cache();
        if let Some(session) = self.session.as_mut() {
            apply_colors_to_terminal(&mut session.terminal, &self.color_overrides);
        }
    }

    pub fn set_presentation_font_scale(&mut self, cx: &mut Cx, scale: f64) {
        let clamped = scale.clamp(0.5, 2.0);
        if (self.presentation_font_scale - clamped).abs() < 1e-4 {
            return;
        }
        self.presentation_font_scale = clamped;
        self.glyph_cache.clear();
        self.run_cache.clear();
        self.invalidate_draw_cache();
        self.redraw_self(cx);
    }

    pub fn cell_size(&self) -> (DVec2, f64) {
        (
            dvec2(self.cell_w, self.cell_h),
            self.presentation_font_scale,
        )
    }

    pub fn ensure_started(&mut self, cx: &mut Cx) {
        if self.session.is_some() {
            return;
        }
        match GhosttySession::spawn(
            session::SessionGrid {
                cols: 80,
                rows: 24,
                cell_px_w: 16,
                cell_px_h: 32,
            },
            self.cwd.as_deref(),
            self.shell.as_deref(),
            self.command.as_deref(),
            &self.env,
            &self.color_overrides,
        ) {
            Ok(session) => {
                self.session = Some(session);
                self.redraw_self(cx);
            }
            Err(err) => eprintln!("[koma-terminal] {err}"),
        }
    }

    pub fn cancel_gestures(&mut self, cx: &mut Cx) {
        self.pressed_link = None;
        if self.selection_anchor.take().is_some() {
            self.redraw_self(cx);
        }
    }

    pub fn unload(&mut self, cx: &mut Cx) {
        self.pressed_link = None;
        self.selection_anchor = None;
        self.session = None;
        self.texture_cache.clear();
        self.invalidate_draw_cache();
        self.redraw_self(cx);
    }

    pub fn focus_area(&self) -> Area {
        self.area
    }

    pub fn take_key_focus(&mut self, cx: &mut Cx) {
        cx.set_key_focus(self.area);
    }

    pub fn has_input_focus(&self, cx: &Cx) -> bool {
        cx.has_key_focus(self.area)
    }

    pub fn run_command(&mut self, cx: &mut Cx, cmd: &str) -> Result<(), String> {
        if cmd.trim().is_empty() {
            return Err("Terminal command must not be empty".into());
        }
        let enter = self.encode_key_chord(KeyCode::ReturnKey, KeyModifiers::default())?;
        if !self.paste_text(cx, cmd, PasteSource::Text) {
            return Err("Terminal did not accept command input".into());
        }
        self.send_key_bytes(cx, &enter)
    }

    pub fn press_key(&mut self, cx: &mut Cx, key_name: &str) -> Result<(), String> {
        let (code, mods) = parse_key_chord(key_name)?;
        let bytes = self.encode_key_chord(code, mods)?;
        self.send_key_bytes(cx, &bytes)
    }

    fn encode_key_chord(&mut self, code: KeyCode, mods: KeyModifiers) -> Result<Vec<u8>, String> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| "Terminal session not started".to_string())?;
        session
            .key_encoder
            .set_options_from_terminal(&session.terminal);
        session
            .key_encoder
            .set_macos_option_as_alt(key::OptionAsAlt::True);
        let mut bytes = Vec::new();
        for action in [key::Action::Press, key::Action::Release] {
            encode_key(&mut session.key_encoder, code, mods, action, &mut bytes)?;
        }
        Ok(bytes)
    }

    fn send_key_bytes(&mut self, cx: &mut Cx, bytes: &[u8]) -> Result<(), String> {
        let session = self
            .session
            .as_mut()
            .ok_or("Terminal session not started")?;
        if session.write(bytes) {
            let _ = session.terminal.scroll_viewport(ScrollViewport::Bottom);
            self.redraw_self(cx);
            Ok(())
        } else {
            Err("Terminal session ended".into())
        }
    }

    pub fn signal_foreground(&mut self, signal: &str) -> Result<(), String> {
        let session = self
            .session
            .as_mut()
            .ok_or_else(|| "Terminal session not started".to_string())?;
        session
            .pty
            .signal_foreground(signal)
            .map_err(|e| e.to_string())
    }

    pub fn ai_screen_rows(&self, limit: Option<usize>) -> Option<(Vec<String>, usize, usize)> {
        let session = self.session.as_ref()?;
        let mut formatter = Formatter::new(&session.terminal).ok()?;
        let _ = formatter.set_format(FmtFormat::Plain);
        let _ = formatter.set_trim(true);
        let len = formatter.format_len().ok()?;
        let mut buf = vec![0u8; len];
        let written = formatter.format_buf(&mut buf).ok()?;
        let text = String::from_utf8_lossy(&buf[..written]);
        let mut rows: Vec<String> = text.lines().map(ToString::to_string).collect();
        if let Some(n) = limit {
            if rows.len() > n {
                rows = rows.split_off(rows.len() - n);
            }
        }
        Some((rows, session.cols as usize, session.rows as usize))
    }

    pub fn ai_type_bytes(&mut self, bytes: &[u8]) -> bool {
        self.session
            .as_mut()
            .is_some_and(|session| session.write(bytes))
    }

    fn effective_font_size(&self) -> f64 {
        let scale = if self.presentation_font_scale > 0.0 {
            self.presentation_font_scale
        } else {
            1.0
        };
        (self.font_size.max(6.0) * scale).clamp(6.0, 64.0)
    }

    fn refresh_metrics(&mut self, cx: &mut Cx2d) {
        let font_size = self.effective_font_size();
        self.draw_text.text_style.font_size = font_size as f32;
        if self.system_fonts_configured {
            self.bold_text_style.ensure_fonts_loaded(cx);
        }
        let epoch = cx.fonts.borrow().rasterizer().borrow().epoch();
        let families = cx.fonts.borrow().font_family_generation();
        let key = (
            font_size.to_bits(),
            cx.current_dpi_factor().to_bits(),
            epoch,
            families,
        );
        if key != self.glyph_cache_key {
            self.glyph_cache.clear();
            self.run_cache.clear();
            self.glyph_cache_key = key;
        }
        let dpi = cx.current_dpi_factor().max(1.0);
        let mut glyph_metrics = None;
        if let Some(run) = self.draw_text.prepare_single_line_run(cx, "M") {
            let g = &run.glyphs[0];
            self.cell_w = f64::from(g.advance_in_lpxs);
            let glyph_h = f64::from(run.ascender_in_lpxs - run.descender_in_lpxs);
            let (scale, pixels) = self.cell_height_adjustment;
            let base_h = glyph_h * f64::from(self.draw_text.text_style.line_spacing);
            self.cell_h = (base_h * scale + pixels / dpi).max(1.0);
            glyph_metrics = Some((glyph_h, f64::from(run.ascender_in_lpxs)));
        }
        if self.cell_w <= 0.0 {
            self.cell_w = font_size * 0.6;
        }
        if self.cell_h <= 0.0 {
            self.cell_h = font_size * 1.35;
        }
        self.cell_w = snap_to_pixel(self.cell_w, dpi);
        self.cell_h = snap_to_pixel(self.cell_h, dpi);
        self.cell_baseline = match glyph_metrics {
            Some((glyph_h, ascender)) => (self.cell_h - glyph_h) * 0.5 + ascender,
            None => font_size,
        };
    }

    fn face_family(&self, face: u8) -> Option<FontFamily> {
        if !self.system_fonts_configured {
            return None;
        }
        match face {
            FACE_BOLD => Some(self.bold_text_style.font_family.clone()),
            FACE_ITALIC => self.italic_family.clone(),
            f if f == FACE_BOLD | FACE_ITALIC => self.bold_italic_family.clone(),
            _ => None,
        }
    }

    fn cached_glyph(
        &mut self,
        cx: &mut Cx2d,
        ch: char,
        face: u8,
        columns: u8,
    ) -> Option<CachedGlyph> {
        if let Some(hit) = self.glyph_cache.get(&(ch, face, columns)) {
            return *hit;
        }
        let mut buf = [0u8; 4];
        let text = ch.encode_utf8(&mut buf);
        let saved_style = self.draw_text.text_style.clone();
        if let Some(family) = self.face_family(face) {
            self.draw_text.text_style.font_family = family;
        }
        let prepared = self.draw_text.prepare_single_line_run(cx, text);
        self.draw_text.text_style = saved_style;
        let cached = prepared.and_then(|run| {
            run.glyphs.first().map(|g| {
                let available = self.cell_w as f32 * f32::from(columns.max(1));
                let advance = run.width_in_lpxs;
                let fit = fit_scale(advance, available);
                let font_size = g.font_size_in_lpxs;
                let center_y = g.glyph.center_y_in_ems() * font_size;
                CachedGlyph {
                    glyph: g.glyph,
                    font_size_in_lpxs: font_size * fit,
                    x_offset_in_lpxs: (g.pen_x_in_lpxs + g.offset_x_in_lpxs) * fit,
                    y_offset_in_lpxs: center_y * (1.0 - fit),
                }
            })
        });
        if cached.is_some_and(|g| !g.glyph.is_pending()) {
            self.glyph_cache.insert((ch, face, columns), cached);
        }
        cached
    }

    fn cached_run(
        &mut self,
        cx: &mut Cx2d,
        text: &str,
        face: u8,
        columns: Option<u8>,
    ) -> Option<Vec<CachedGlyph>> {
        let key = (text.to_string(), face, columns);
        if let Some(hit) = self.run_cache.get(&key) {
            return hit.clone();
        }
        let saved_style = self.draw_text.text_style.clone();
        if let Some(family) = self.face_family(face) {
            self.draw_text.text_style.font_family = family;
        }
        let prepared = self.draw_text.prepare_single_line_run(cx, text);
        self.draw_text.text_style = saved_style;
        let mut pending = false;
        let cached = prepared.map(|run| {
            let fit = columns.map_or(1.0, |columns| {
                fit_scale(run.width_in_lpxs, f32::from(columns) * self.cell_w as f32)
            });
            // Ligature runs (no fixed column count) use the font's natural advance,
            // while single glyphs sit on the pixel-snapped cell grid. Rescale x so a run
            // lands on the same grid regardless of where color/style changes split it.
            let x_scale = if columns.is_none() {
                run_x_scale(text.chars().count(), self.cell_w as f32, run.width_in_lpxs)
            } else {
                1.0
            };
            run.glyphs
                .iter()
                .map(|g| {
                    if g.glyph.is_pending() {
                        pending = true;
                    }
                    let center_y = g.glyph.center_y_in_ems() * g.font_size_in_lpxs;
                    CachedGlyph {
                        glyph: g.glyph,
                        font_size_in_lpxs: g.font_size_in_lpxs * fit,
                        x_offset_in_lpxs: (g.pen_x_in_lpxs + g.offset_x_in_lpxs) * fit * x_scale,
                        y_offset_in_lpxs: g.offset_y_in_lpxs * fit + center_y * (1.0 - fit),
                    }
                })
                .collect::<Vec<_>>()
        });
        if !pending {
            if self.run_cache.len() >= 4096 {
                self.run_cache.clear();
            }
            self.run_cache.insert(key, cached.clone());
        }
        cached
    }

    fn draw_cached_glyph(&mut self, cx: &mut Cx2d, pos: Vec2d, glyph: CachedGlyph, color: Vec4f) {
        let point = Point::new(
            pos.x as f32 + glyph.x_offset_in_lpxs,
            pos.y as f32 + glyph.y_offset_in_lpxs,
        );
        self.draw_text.draw_prepared_glyph_abs(
            cx,
            point,
            glyph.font_size_in_lpxs,
            glyph.glyph,
            color,
        );
    }

    fn grid_size(&self) -> (u16, u16) {
        let cols = ((self.rect.size.x - PAD_X * 2.0) / self.cell_w)
            .floor()
            .clamp(2.0, f64::from(u16::MAX)) as u16;
        let rows = ((self.rect.size.y - PAD_Y * 2.0) / self.cell_h)
            .floor()
            .clamp(2.0, f64::from(u16::MAX)) as u16;
        (cols, rows)
    }

    fn pick_cell(&self, abs: Vec2d) -> Option<GridPoint> {
        let session = self.session.as_ref()?;
        let x = ((abs.x - self.rect.pos.x - PAD_X) / self.cell_w)
            .floor()
            .clamp(0.0, f64::from(session.cols.saturating_sub(1))) as u16;
        let y = ((abs.y - self.rect.pos.y - PAD_Y) / self.cell_h)
            .floor()
            .clamp(0.0, f64::from(session.rows.saturating_sub(1))) as u32;
        Some(GridPoint::Viewport(Coordinate { x, y }))
    }

    fn link_at(&self, abs: Vec2d) -> Option<String> {
        let session = self.session.as_ref()?;
        let local = abs - self.rect.pos - dvec2(PAD_X, PAD_Y);
        if local.x < 0.0
            || local.y < 0.0
            || local.x >= self.cell_w * f64::from(session.cols)
            || local.y >= self.cell_h * f64::from(session.rows)
        {
            return None;
        }
        links::link_at(&session.terminal, self.pick_cell(abs)?)
    }

    fn begin_selection(&mut self, abs: Vec2d, taps: u32) -> Option<()> {
        let point = self.pick_cell(abs)?;
        let term = &self.session.as_ref()?.terminal;
        let cell = term.grid_ref(point).ok()?;
        let selection = match taps {
            0 | 1 => None,
            2 => term.select_word(cell).finish().ok().flatten(),
            _ => term.select_line(cell).finish().ok().flatten(),
        };
        term.set_selection(selection).ok()?;
        self.selection_anchor = term.track_grid_ref(point).ok().map(|anchor| (anchor, taps));
        Some(())
    }

    fn extend_selection(&self, abs: Vec2d) -> Option<()> {
        let point = self.pick_cell(abs)?;
        let term = &self.session.as_ref()?.terminal;
        let (anchor, taps) = self.selection_anchor.as_ref()?;
        let anchor = anchor.snapshot(term).ok()??;
        let end = term.grid_ref(point).ok()?;
        let a = term.point_from_grid_ref(anchor, Space::Screen).ok()??;
        let b = term.point_from_grid_ref(end, Space::Screen).ok()??;
        let selection = match taps {
            0 | 1 if a == b => None,
            0 | 1 => Some(term.select(anchor, end, false)),
            2 if a == b => term.select_word(anchor).finish().ok()?,
            2 => term.select_word_between(anchor, end).finish().ok()?,
            _ => {
                let (first, last) = if (a.y, a.x) <= (b.y, b.x) {
                    (anchor, end)
                } else {
                    (end, anchor)
                };
                let first = term.select_line(first).finish().ok()??;
                let last = term.select_line(last).finish().ok()??;
                Some(term.select(first.start(), last.end(), false))
            }
        };
        term.set_selection(selection).ok()?;
        Some(())
    }

    fn selected_text(&self) -> Option<String> {
        format_selection(&self.session.as_ref()?.terminal)
    }

    fn send_mouse(
        &mut self,
        cx: &mut Cx,
        abs: Vec2d,
        action: mouse::Action,
        button: Option<mouse::Button>,
        mods: KeyModifiers,
        any_pressed: bool,
    ) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        session
            .mouse_encoder
            .set_options_from_terminal(&session.terminal);
        session.mouse_encoder.set_any_button_pressed(any_pressed);
        let dpi = self.dpi_factor.max(1.0);
        let _ = session.mouse_encoder.set_size(mouse::EncoderSize {
            screen_width: (self.rect.size.x * dpi).round().max(1.0) as u32,
            screen_height: (self.rect.size.y * dpi).round().max(1.0) as u32,
            cell_width: session.cell_px_w.max(1),
            cell_height: session.cell_px_h.max(1),
            padding_top: (PAD_Y * dpi).round() as u32,
            padding_bottom: (PAD_Y * dpi).round() as u32,
            padding_left: (PAD_X * dpi).round() as u32,
            padding_right: (PAD_X * dpi).round() as u32,
        });
        let Ok(mut ev) = mouse::Event::new() else {
            return false;
        };
        ev.set_action(action);
        ev.set_button(button);
        ev.set_mods(map_mods(mods));
        ev.set_position(mouse::Position {
            x: ((abs.x - self.rect.pos.x) * dpi) as f32,
            y: ((abs.y - self.rect.pos.y) * dpi) as f32,
        });
        let mut out = Vec::new();
        if session.mouse_encoder.encode_to_vec(&ev, &mut out).is_ok() && !out.is_empty() {
            session.write(&out);
            self.redraw_self(cx);
            return true;
        }
        false
    }

    fn send_scroll_arrow(&mut self, cx: &mut Cx, down: bool) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        session
            .key_encoder
            .set_options_from_terminal(&session.terminal);
        let Ok(mut event) = key::Event::new() else {
            return false;
        };
        event.set_action(key::Action::Press);
        event.set_key(if down {
            key::Key::ArrowDown
        } else {
            key::Key::ArrowUp
        });
        let mut out = Vec::new();
        if session.key_encoder.encode_to_vec(&event, &mut out).is_ok() && !out.is_empty() {
            session.write(&out);
            self.redraw_self(cx);
            true
        } else {
            false
        }
    }

    fn quoted_drop_path(&self, path: &str) -> Option<String> {
        if !Path::new(path).is_absolute() || path.len() > 4096 || path.chars().any(char::is_control)
        {
            return None;
        }
        if cfg!(windows) {
            let shell = self.shell.as_deref().unwrap_or("cmd.exe");
            let shell = shell.rsplit(['/', '\\']).next()?.to_ascii_lowercase();
            match shell.trim_end_matches(".exe") {
                "cmd" => {
                    // cmd expands these characters even inside double quotes.
                    return (!path.contains(['%', '!', '"'])).then(|| format!("\"{path}\" "));
                }
                "powershell" | "pwsh" => return Some(format!("'{}' ", path.replace('\'', "''"))),
                _ => {}
            }
        }
        Some(format!("'{}' ", path.replace('\'', "'\\''")))
    }

    fn paste_text(&mut self, cx: &mut Cx, text: &str, source: PasteSource) -> bool {
        let Some(session) = self.session.as_mut().filter(|session| !session.exited) else {
            return false;
        };
        let _ = session.terminal.scroll_viewport(ScrollViewport::Bottom);
        let mimes = [ClipboardMime::new(b"text/plain")];
        let written = session
            .terminal
            .paste(
                PasteOptions::new()
                    .with_source(source)
                    .with_allow_unsafe(true),
                &mimes,
                |_mime, out| out.write_all(text.as_bytes()),
            )
            .unwrap_or(false);
        self.redraw_self(cx);
        written
    }

    fn report_focus(&mut self, focused: bool) {
        if let Some(session) = self.session.as_mut() {
            session.report_focus(focused);
        }
    }

    fn ensure_session_for_draw(&mut self) {
        if self.session.is_some() {
            return;
        }
        let dpi = self.dpi_factor.max(1.0);
        let (cols, rows) = self.grid_size();
        let cell_px_w = (self.cell_w * dpi).round().max(1.0) as u32;
        let cell_px_h = (self.cell_h * dpi).round().max(1.0) as u32;
        match GhosttySession::spawn(
            session::SessionGrid {
                cols,
                rows,
                cell_px_w,
                cell_px_h,
            },
            self.cwd.as_deref(),
            self.shell.as_deref(),
            self.command.as_deref(),
            &self.env,
            &self.color_overrides,
        ) {
            Ok(session) => self.session = Some(session),
            Err(err) => eprintln!("[koma-terminal] {err}"),
        }
    }

    fn rgb_to_vec4(r: u8, g: u8, b: u8, a: f32) -> Vec4f {
        vec4(
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            a,
        )
    }

    fn upload_texture(
        cx: &mut Cx2d,
        width: u32,
        height: u32,
        format: ImageFormat,
        pixels: &[u8],
    ) -> Option<Texture> {
        let w = width as usize;
        let h = height as usize;
        if w == 0 || h == 0 {
            return None;
        }
        let mut bgra = Vec::with_capacity(w * h);
        match format {
            ImageFormat::Rgba => {
                for px in pixels.chunks_exact(4) {
                    let (r, g, b, a) = (
                        u32::from(px[0]),
                        u32::from(px[1]),
                        u32::from(px[2]),
                        u32::from(px[3]),
                    );
                    bgra.push((a << 24) | (r << 16) | (g << 8) | b);
                }
            }
            ImageFormat::Rgb => {
                for px in pixels.chunks_exact(3) {
                    let (r, g, b) = (u32::from(px[0]), u32::from(px[1]), u32::from(px[2]));
                    bgra.push((0xff << 24) | (r << 16) | (g << 8) | b);
                }
            }
            ImageFormat::GrayAlpha => {
                for px in pixels.chunks_exact(2) {
                    let (v, a) = (u32::from(px[0]), u32::from(px[1]));
                    bgra.push((a << 24) | (v << 16) | (v << 8) | v);
                }
            }
            ImageFormat::Gray => {
                for &v in pixels {
                    let v = u32::from(v);
                    bgra.push((0xff << 24) | (v << 16) | (v << 8) | v);
                }
            }
            _ => return None,
        }
        if bgra.len() != w * h {
            return None;
        }
        Some(Texture::new_with_format(
            cx,
            TextureFormat::VecBGRAu8_32 {
                width: w,
                height: h,
                data: Some(bgra),
                updated: TextureUpdated::Full,
            },
        ))
    }

    fn draw_image_layer(
        &mut self,
        cx: &mut Cx2d,
        placements: &[ImagePlacementDraw],
        layer: ImageLayer,
    ) {
        let mut bound: Option<(u32, u64)> = None;
        for p in placements.iter().filter(|p| p.layer == layer) {
            let key = (p.image_id, p.generation);
            if bound != Some(key) {
                let Some(tex) = self.texture_cache.get(&key) else {
                    continue;
                };
                self.draw_image.new_draw_call(cx);
                self.draw_image.draw_vars.set_texture(0, tex);
                bound = Some(key);
            }
            self.draw_image.uv_rect = p.uv_rect;
            self.draw_image.draw_abs(cx, p.rect);
        }
    }

    fn emit_pending_actions(&self, cx: &mut Cx) {
        if let Some(session) = self.session.as_ref() {
            for action in session.take_actions() {
                cx.widget_action(self.uid, action);
            }
        }
    }

    fn draw_terminal(&mut self, cx: &mut Cx2d) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        #[cfg(feature = "bench")]
        crate::bench::record_draw();

        let has_focus = cx.has_key_focus(self.area);
        let dpi = self.dpi_factor.max(1.0);
        let origin_x = self.rect.pos.x + PAD_X;
        let origin_y = self.rect.pos.y + PAD_Y;
        let cell_w = self.cell_w;
        let cell_h = self.cell_h;
        let bg_alpha = self.color_overrides.background_opacity.unwrap_or(1.0);

        let mut scratch = std::mem::take(&mut self.draw_scratch);
        scratch.clear();
        let DrawScratch {
            placements,
            active_keys,
            bg_runs,
            glyphs,
            decos,
            grapheme: grapheme_buf,
            ligature_run: run_text,
        } = &mut scratch;
        let mut cursor_on_wide = false;

        let (default_bg, default_bg_opaque, cursor_info, preedit_origin) = {
            let Ok(snapshot) = session.render_state.update(&session.terminal) else {
                self.session = Some(session);
                self.draw_scratch = scratch;
                return;
            };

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
            let def_bg = Self::rgb_to_vec4(def_bg_rgb.r, def_bg_rgb.g, def_bg_rgb.b, bg_alpha);
            let def_bg_opaque = Self::rgb_to_vec4(def_bg_rgb.r, def_bg_rgb.g, def_bg_rgb.b, 1.0);
            let def_fg = Self::rgb_to_vec4(def_fg_rgb.r, def_fg_rgb.g, def_fg_rgb.b, 1.0);

            let cursor = snapshot.cursor().ok();
            let cursor_color = snapshot
                .cursor_color()
                .ok()
                .flatten()
                .map(|c| Self::rgb_to_vec4(c.r, c.g, c.b, 0.9))
                .unwrap_or_else(|| vec4(def_fg.x, def_fg.y, def_fg.z, 0.9));
            let preedit = (!self.ime_preedit.is_empty())
                .then(|| {
                    cursor.and_then(|c| c.viewport).and_then(|vp| {
                        let start_col = if vp.at_wide_tail {
                            (vp.x as usize).saturating_sub(1)
                        } else {
                            vp.x as usize
                        };
                        build_preedit_layout(
                            &self.ime_preedit,
                            start_col,
                            vp.y as usize,
                            session.cols as usize,
                        )
                    })
                })
                .flatten();

            if let Ok(mut rows) = session.row_iter.update(&snapshot) {
                while let Some(row) = rows.next() {
                    let vis_row = row.viewport_y().unwrap_or(0);
                    if vis_row < 0 {
                        continue;
                    }
                    let row_idx = vis_row as usize;
                    let y = origin_y + row_idx as f64 * cell_h;
                    let selected = row.selection().ok().flatten();

                    if let Ok(mut cells) = session.cell_iter.update(row) {
                        let mut col = 0usize;
                        let mut run: Option<(usize, usize, Vec4f)> = None;
                        while let Some(cell) = cells.next() {
                            let in_preedit = preedit.as_ref().is_some_and(|p| {
                                p.row == row_idx && (p.start_col..=p.end_col).contains(&col)
                            });
                            let style = cell.style().unwrap_or_default();
                            let wide = cell
                                .raw_cell()
                                .ok()
                                .and_then(|c| c.wide().ok())
                                .unwrap_or(CellWide::Narrow);
                            if wide == CellWide::Wide
                                && cursor.and_then(|cursor| cursor.viewport).is_some_and(|vp| {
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

                            let bg_vec = if in_preedit {
                                None
                            } else if selected.is_some_and(|range| {
                                (usize::from(range.start_x)..=usize::from(range.end_x))
                                    .contains(&col)
                            }) {
                                Some(SELECTION_COLOR)
                            } else {
                                bg_opt.map(|c| Self::rgb_to_vec4(c.r, c.g, c.b, 1.0))
                            };

                            match (&mut run, bg_vec) {
                                (Some((_, end, color)), Some(c)) if *color == c && *end == col => {
                                    *end = col + 1;
                                }
                                (prev, next) => {
                                    if let Some((start, end, color)) = prev.take() {
                                        bg_runs.push(BgRun {
                                            rect: Rect {
                                                pos: dvec2(origin_x + start as f64 * cell_w, y),
                                                size: dvec2((end - start) as f64 * cell_w, cell_h),
                                            },
                                            color,
                                        });
                                    }
                                    if let Some(c) = next {
                                        *prev = Some((col, col + 1, c));
                                    }
                                }
                            }

                            if in_preedit
                                || (wide == CellWide::Wide
                                    && preedit.as_ref().is_some_and(|p| {
                                        p.row == row_idx && p.start_col == col + 1
                                    }))
                            {
                                col += 1;
                                continue;
                            }

                            let is_spacer =
                                matches!(wide, CellWide::SpacerTail | CellWide::SpacerHead);
                            let has_text = !is_spacer
                                && cell.graphemes_utf8(grapheme_buf).is_ok()
                                && !grapheme_buf.is_empty()
                                && !grapheme_buf.starts_with('\u{10EEEE}');

                            let alpha = if style.faint { 0.55 } else { 1.0 };
                            let fg_vec = Self::rgb_to_vec4(fg_rgb.r, fg_rgb.g, fg_rgb.b, alpha);
                            let columns = if wide == CellWide::Wide { 2 } else { 1 };

                            if !is_spacer && !style.invisible {
                                let ul_kind = match style.underline {
                                    Underline::None => 0.0,
                                    Underline::Double => 2.0,
                                    Underline::Curly => 3.0,
                                    Underline::Dotted => 4.0,
                                    Underline::Dashed => 5.0,
                                    _ => 1.0,
                                };
                                let w = f64::from(columns) * cell_w;
                                if ul_kind > 0.0 || style.strikethrough || style.overline {
                                    let ul_color = match style.underline_color {
                                        StyleColor::Rgb(c) => {
                                            Self::rgb_to_vec4(c.r, c.g, c.b, alpha)
                                        }
                                        StyleColor::Palette(idx) => {
                                            if let Some(pal) = palette_ref {
                                                let c = pal[usize::from(idx.0)];
                                                Self::rgb_to_vec4(c.r, c.g, c.b, alpha)
                                            } else {
                                                fg_vec
                                            }
                                        }
                                        StyleColor::None => fg_vec,
                                    };
                                    if ul_kind > 0.0 {
                                        decos.push(DecoDraw {
                                            x: origin_x + col as f64 * cell_w,
                                            y,
                                            w,
                                            color: ul_color,
                                            kind: ul_kind,
                                            strike: false,
                                            overline: false,
                                        });
                                    }
                                    if style.strikethrough {
                                        decos.push(DecoDraw {
                                            x: origin_x + col as f64 * cell_w,
                                            y,
                                            w,
                                            color: fg_vec,
                                            kind: 1.0,
                                            strike: true,
                                            overline: false,
                                        });
                                    }
                                }
                                if style.overline {
                                    decos.push(DecoDraw {
                                        x: origin_x + col as f64 * cell_w,
                                        y,
                                        w,
                                        color: fg_vec,
                                        kind: 1.0,
                                        strike: false,
                                        overline: true,
                                    });
                                }
                            }

                            if has_text && grapheme_buf != " " && !style.invisible {
                                if let Some(ch) = grapheme_buf.chars().next() {
                                    glyphs.push(GlyphDraw {
                                        col,
                                        row: row_idx,
                                        x: origin_x + col as f64 * cell_w,
                                        y,
                                        ch,
                                        cluster: (ch.len_utf8() != grapheme_buf.len())
                                            .then(|| grapheme_buf.clone()),
                                        color: fg_vec,
                                        face: face_of(style.bold, style.italic),
                                        columns,
                                    });
                                }
                            }
                            col += 1;
                        }
                        if let Some((start, end, color)) = run.take() {
                            bg_runs.push(BgRun {
                                rect: Rect {
                                    pos: dvec2(origin_x + start as f64 * cell_w, y),
                                    size: dvec2((end - start) as f64 * cell_w, cell_h),
                                },
                                color,
                            });
                        }
                    }
                }
            }

            if let (Ok(mut images), Ok(graphics)) = (
                session.image_iter.update(&snapshot),
                session.terminal.kitty_graphics(),
            ) {
                while let Some(pl) = images.next() {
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
                    active_keys.insert(key);
                    if let std::collections::hash_map::Entry::Vacant(entry) =
                        self.texture_cache.entry(key)
                    {
                        if let (Ok(fmt), Ok(Some(pixels))) = (img.format(), img.data()) {
                            if let Some(tex) = Self::upload_texture(cx, img_w, img_h, fmt, pixels) {
                                entry.insert(tex);
                            }
                        }
                    }

                    let col = f64::from(pl.viewport_col().unwrap_or(0));
                    let row = f64::from(pl.viewport_row().unwrap_or(0));
                    let off_x = f64::from(pl.cell_offset_x().unwrap_or(0)) / dpi;
                    let off_y = f64::from(pl.cell_offset_y().unwrap_or(0)) / dpi;
                    let dst_w = f64::from(pl.pixel_width().unwrap_or(img_w)) / dpi;
                    let dst_h = f64::from(pl.pixel_height().unwrap_or(img_h)) / dpi;

                    let sx = pl.source_x().unwrap_or(0) as f32 / img_w as f32;
                    let sy = pl.source_y().unwrap_or(0) as f32 / img_h as f32;
                    let raw_sw = pl.source_width().unwrap_or(img_w);
                    let raw_sh = pl.source_height().unwrap_or(img_h);
                    let sw = (if raw_sw == 0 { img_w } else { raw_sw }) as f32 / img_w as f32;
                    let sh = (if raw_sh == 0 { img_h } else { raw_sh }) as f32 / img_h as f32;

                    placements.push(ImagePlacementDraw {
                        image_id,
                        generation: gen,
                        layer,
                        z,
                        rect: Rect {
                            pos: dvec2(
                                origin_x + col * cell_w + off_x,
                                origin_y + row * cell_h + off_y,
                            ),
                            size: dvec2(dst_w, dst_h),
                        },
                        uv_rect: vec4(sx, sy, (sx + sw).min(1.0), (sy + sh).min(1.0)),
                    });
                }
            }

            if let Some(layout) = &preedit {
                let y = origin_y + layout.row as f64 * cell_h;
                let mut col = layout.start_col;
                for cluster in &layout.clusters[layout.cluster_offset..] {
                    let x = origin_x + col as f64 * cell_w;
                    if let Some(ch) = cluster.text.chars().next() {
                        glyphs.push(GlyphDraw {
                            col,
                            row: layout.row,
                            x,
                            y,
                            ch,
                            cluster: (ch.len_utf8() != cluster.text.len())
                                .then(|| cluster.text.clone()),
                            color: def_fg,
                            face: 0,
                            columns: cluster.width,
                        });
                    }
                    decos.push(DecoDraw {
                        x,
                        y,
                        w: f64::from(cluster.width) * cell_w,
                        color: def_fg,
                        kind: 1.0,
                        strike: false,
                        overline: false,
                    });
                    col += usize::from(cluster.width);
                }
            }

            let _ = snapshot.clean();
            (
                def_bg,
                def_bg_opaque,
                cursor.map(|c| (c, cursor_color)),
                preedit.map(|p| (p.start_col, p.row)),
            )
        };

        self.texture_cache.retain(|k, _| active_keys.contains(k));
        placements.sort_by_key(|p| (p.z, p.image_id, p.generation));

        self.draw_bg.color = default_bg;
        self.draw_bg.draw_abs(cx, self.rect);

        self.draw_image_layer(cx, placements, ImageLayer::BelowBackground);

        self.draw_bg.new_draw_call(cx);
        for bg in bg_runs.iter() {
            self.draw_bg.color = bg.color;
            self.draw_bg.draw_abs(cx, bg.rect);
        }

        self.draw_image_layer(cx, placements, ImageLayer::BelowText);

        let block_cursor_cell = cursor_info.and_then(|(cursor, _)| {
            if preedit_origin.is_none()
                && cursor.visible
                && has_focus
                && !matches!(
                    cursor.visual_style,
                    CursorStyle::Bar | CursorStyle::Underline
                )
            {
                cursor.viewport.map(|vp| {
                    let col = if vp.at_wide_tail {
                        (vp.x as usize).saturating_sub(1)
                    } else {
                        vp.x as usize
                    };
                    (
                        col,
                        vp.y as usize,
                        u8::from(vp.at_wide_tail || cursor_on_wide) + 1,
                    )
                })
            } else {
                None
            }
        });

        if let Some((cursor, cursor_color)) = cursor_info {
            if let Some((col, row)) = preedit_origin {
                self.cursor_ime_pos = dvec2(
                    PAD_X + col as f64 * cell_w,
                    PAD_Y + (row + 1) as f64 * cell_h,
                );
            } else if let Some(vp) = cursor.viewport {
                self.cursor_ime_pos = dvec2(
                    PAD_X + f64::from(vp.x) * cell_w,
                    PAD_Y + (f64::from(vp.y) + 1.0) * cell_h,
                );
            }
            if preedit_origin.is_none() && cursor.visible {
                if let Some(vp) = cursor.viewport {
                    let cursor_col = if vp.at_wide_tail {
                        (vp.x as usize).saturating_sub(1)
                    } else {
                        vp.x as usize
                    };
                    let cursor_w = if vp.at_wide_tail || cursor_on_wide {
                        cell_w * 2.0
                    } else {
                        cell_w
                    };
                    let cx_x = origin_x + cursor_col as f64 * cell_w;
                    let cx_y = origin_y + f64::from(vp.y) * cell_h;
                    let rect = match cursor.visual_style {
                        CursorStyle::Bar => Rect {
                            pos: dvec2(cx_x, cx_y),
                            size: dvec2(2.0, cell_h),
                        },
                        CursorStyle::Underline => Rect {
                            pos: dvec2(cx_x, cx_y + cell_h - 2.0),
                            size: dvec2(cursor_w, 2.0),
                        },
                        _ => Rect {
                            pos: dvec2(cx_x, cx_y),
                            size: dvec2(cursor_w, cell_h),
                        },
                    };
                    self.draw_bg.color = if has_focus {
                        cursor_color
                    } else {
                        vec4(cursor_color.x, cursor_color.y, cursor_color.z, 0.35)
                    };
                    self.draw_bg.draw_abs(cx, rect);
                }
            }
        }

        let baseline = self.cell_baseline;
        self.draw_text.new_draw_call(cx);
        self.draw_text.begin_many_instances(cx);
        self.draw_text.glyph_depth = self.draw_text.draw_depth;

        let effective_color = |g: &GlyphDraw| -> Vec4f {
            if block_cursor_cell.is_some_and(|(col, row, _)| col == g.col && row == g.row) {
                default_bg_opaque
            } else {
                g.color
            }
        };

        let mut i = 0;
        while i < glyphs.len() {
            let g = &glyphs[i];
            let color = effective_color(g);
            let pos = dvec2(g.x, g.y + baseline);
            if let Some(cluster) = &g.cluster {
                if let Some(shaped) = self.cached_run(cx, cluster, g.face, Some(g.columns)) {
                    for glyph in shaped {
                        self.draw_cached_glyph(cx, pos, glyph, color);
                    }
                }
                i += 1;
                continue;
            }
            if self.ligatures && g.columns == 1 && g.ch.is_ascii_graphic() {
                let mut end = i + 1;
                run_text.clear();
                run_text.push(g.ch);
                while end < glyphs.len() {
                    let prev = &glyphs[end - 1];
                    let next = &glyphs[end];
                    if next.columns != 1
                        || next.cluster.is_some()
                        || !next.ch.is_ascii_graphic()
                        || next.face != g.face
                        || next.row != g.row
                        || next.col != prev.col + 1
                        || effective_color(next) != color
                    {
                        break;
                    }
                    run_text.push(next.ch);
                    end += 1;
                }
                if end - i >= 2 {
                    if let Some(shaped) = self.cached_run(cx, run_text, g.face, None) {
                        for sg in shaped {
                            self.draw_cached_glyph(cx, pos, sg, color);
                        }
                        i = end;
                        continue;
                    }
                }
            }

            if let Some(glyph) = self.cached_glyph(cx, g.ch, g.face, g.columns) {
                self.draw_cached_glyph(cx, pos, glyph, color);
            }
            i += 1;
        }
        self.draw_text.end_many_instances(cx);

        if !decos.is_empty() {
            self.draw_underline.new_draw_call(cx);
            for d in decos.iter() {
                self.draw_underline.color = d.color;
                self.draw_underline.kind = d.kind;
                let (y, h) = if d.overline {
                    (d.y, (cell_h * 0.08).max(1.0))
                } else if d.strike {
                    (d.y + cell_h * 0.5, (cell_h * 0.08).max(1.0))
                } else {
                    let h = if d.kind > 1.5 {
                        (cell_h * 0.16).max(3.0)
                    } else {
                        (cell_h * 0.08).max(1.0)
                    };
                    (d.y + baseline + 1.5, h)
                };
                self.draw_underline.draw_abs(
                    cx,
                    Rect {
                        pos: dvec2(d.x, y),
                        size: dvec2(d.w, h),
                    },
                );
            }
        }

        self.draw_image_layer(cx, placements, ImageLayer::AboveText);

        self.session = Some(session);
        self.draw_scratch = scratch;
    }

    fn encode_and_send_key(&mut self, cx: &mut Cx, e: &KeyEvent, action: key::Action) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        session
            .key_encoder
            .set_options_from_terminal(&session.terminal);
        session
            .key_encoder
            .set_macos_option_as_alt(key::OptionAsAlt::True);

        let mut out = Vec::new();
        encode_key(
            &mut session.key_encoder,
            e.key_code,
            e.modifiers,
            action,
            &mut out,
        )
        .is_ok()
            && !out.is_empty()
            && self.send_key_bytes(cx, &out).is_ok()
    }
    pub fn draw_content(&mut self, cx: &mut Cx2d, walk: Walk, paint: bool) {
        cx.begin_turtle(walk, self.layout);
        self.rect = cx.turtle().rect();
        self.dpi_factor = cx.current_dpi_factor().max(1.0);
        self.refresh_metrics(cx);
        self.ensure_session_for_draw();

        let dpi = self.dpi_factor.max(1.0);
        let (cols, rows) = self.grid_size();
        let cell_px_w = (self.cell_w * dpi).round().max(1.0) as u32;
        let cell_px_h = (self.cell_h * dpi).round().max(1.0) as u32;
        if let Some(session) = self.session.as_mut() {
            session.resize(cols, rows, cell_px_w, cell_px_h);
            session.drain();
            if session.has_pending_actions() {
                SignalToUI::set_ui_signal();
            }
        }

        if paint {
            self.draw_terminal(cx);
        } else {
            self.invalidate_draw_cache();
        }
        cx.end_turtle_with_area(&mut self.area);

        if !self.took_focus {
            self.took_focus = true;
            if self.focus_on_first_draw {
                cx.set_key_focus(self.area);
            }
        }
        if self.session.is_some() && cx.has_key_focus(self.area) {
            self.show_ime(cx);
        }
    }
}

fn begin_terminal_draw(cx: &mut Cx2d, list: &mut DrawList2d, will_redraw: bool) -> bool {
    // Overview applies its transform recursively after drawing, and Makepad retains it across frames.
    let identity = Mat4f::identity();
    if list.get_view_transform(cx).v != identity.v {
        list.set_view_transform_self_only(cx, &identity);
    }
    list.begin_maybe(cx, will_redraw).is_redrawing()
}

impl Widget for KomaTerm {
    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        let dpi = cx.current_dpi_factor().max(1.0);
        let cache_key = self.current_draw_cache_key(cx, dpi);
        let needs_forced_redraw = self.session.is_none() || self.last_draw_key != Some(cache_key);
        let will_redraw = cx.will_redraw(&mut self.draw_list, walk) || needs_forced_redraw;
        if !begin_terminal_draw(cx, &mut self.draw_list, will_redraw) {
            cx.walk_turtle_with_area(&mut self.area, walk);
            return DrawStep::done();
        }
        self.draw_content(cx, walk, true);
        self.draw_list.end(cx);
        self.last_draw_key = Some(cache_key);
        DrawStep::done()
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        if cx.has_key_focus(self.area) {
            match event {
                Event::WindowGotFocus(_) => self.report_focus(true),
                Event::WindowLostFocus(_) => self.report_focus(false),
                _ => {}
            }
        }
        if matches!(event, Event::Drag(_) | Event::Drop(_)) {
            match event.drag_hits(cx, self.area) {
                DragHit::Drag(drag) => {
                    let accepts = self.session.as_ref().is_some_and(|session| !session.exited)
                        && drag.items.iter().any(|item| match item {
                            DragItem::FilePath { path, .. } => {
                                self.quoted_drop_path(path).is_some()
                            }
                            _ => false,
                        });
                    if let Ok(mut response) = drag.response.try_lock() {
                        *response = if accepts {
                            DragResponse::Copy
                        } else {
                            DragResponse::None
                        };
                    }
                }
                DragHit::Drop(drop) => {
                    if let Some((path, quoted)) = drop.items.iter().find_map(|item| match item {
                        DragItem::FilePath { path, .. } => {
                            self.quoted_drop_path(path).map(|quoted| (path, quoted))
                        }
                        _ => None,
                    }) {
                        if self.paste_text(cx, &quoted, PasteSource::Text) {
                            cx.widget_action(
                                self.uid,
                                KomaTermAction::FileDropped {
                                    path: PathBuf::from(path),
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
        }
        if let Event::Signal = event {
            if let Some(session) = self.session.as_mut() {
                if session.drain() {
                    self.redraw_self(cx);
                }
            }
            self.emit_pending_actions(cx);
        }

        match event.hits(cx, self.area) {
            Hit::FingerHoverIn(e) | Hit::FingerHoverOver(e) => {
                let cursor = if link_modifier(e.modifiers) && self.link_at(e.abs).is_some() {
                    MouseCursor::Hand
                } else {
                    MouseCursor::Text
                };
                cx.set_cursor(cursor);
            }
            Hit::FingerDown(e) => {
                cx.set_key_focus(self.area);
                self.show_ime(cx);
                let btn = match e.mouse_button() {
                    Some(MouseButton::SECONDARY) => mouse::Button::Right,
                    Some(MouseButton::MIDDLE) => mouse::Button::Middle,
                    _ => mouse::Button::Left,
                };
                if btn == mouse::Button::Left {
                    self.pressed_link = (e.device.is_mouse() && link_modifier(e.modifiers))
                        .then(|| self.link_at(e.abs))
                        .flatten();
                    if self.pressed_link.is_some() {
                        return;
                    }
                }
                if !self.send_mouse(
                    cx,
                    e.abs,
                    mouse::Action::Press,
                    Some(btn),
                    e.modifiers,
                    true,
                ) && btn == mouse::Button::Left
                    && self.begin_selection(e.abs, e.tap_count).is_some()
                {
                    self.redraw_self(cx);
                }
            }
            Hit::FingerMove(e) => {
                if self.pressed_link.is_some() {
                    return;
                }
                if !self.send_mouse(
                    cx,
                    e.abs,
                    mouse::Action::Motion,
                    Some(mouse::Button::Left),
                    e.modifiers,
                    true,
                ) && self.extend_selection(e.abs).is_some()
                {
                    self.redraw_self(cx);
                }
            }
            Hit::FingerUp(e) => {
                let btn = match e.mouse_button() {
                    Some(MouseButton::SECONDARY) => mouse::Button::Right,
                    Some(MouseButton::MIDDLE) => mouse::Button::Middle,
                    _ => mouse::Button::Left,
                };
                if btn == mouse::Button::Left && e.device.is_mouse() {
                    if let Some(url) = self.pressed_link.take() {
                        if e.is_over && e.was_tap() && self.link_at(e.abs).as_deref() == Some(&url)
                        {
                            cx.widget_action(self.uid, KomaTermAction::OpenLink(url));
                        }
                        return;
                    }
                }
                let _ = self.send_mouse(
                    cx,
                    e.abs,
                    mouse::Action::Release,
                    Some(btn),
                    e.modifiers,
                    false,
                );
                if btn == mouse::Button::Left
                    && self.selection_anchor.take().is_some()
                    && self.copy_on_select
                {
                    if let Some(text) = self.selected_text() {
                        cx.copy_to_clipboard(&text);
                    }
                }
            }
            Hit::KeyFocus(_) => {
                self.report_focus(true);
                self.redraw_self(cx);
            }
            Hit::KeyFocusLost(kf) => {
                self.pressed_link = None;
                if kf.focus == Area::Empty {
                    cx.hide_text_ime();
                }
                self.report_focus(false);
                self.redraw_self(cx);
            }
            Hit::FingerScroll(e) => {
                if matches!(e.phase, ScrollPhase::Touched)
                    || !e.scroll.y.is_finite()
                    || e.scroll.y == 0.0
                {
                    return;
                }
                let down = e.scroll.y > 0.0;
                let step = if e.device.is_mouse() {
                    40.0
                } else {
                    self.cell_h.max(1.0)
                };
                let lines = (e.scroll.y.abs() / step).ceil().max(1.0) as usize;
                let alternate_scroll = !e.modifiers.shift
                    && self.session.as_ref().is_some_and(|session| {
                        let term = &session.terminal;
                        term.mode(Mode::ALT_SCROLL).unwrap_or(false)
                            && (term.mode(Mode::ALT_SCREEN).unwrap_or(false)
                                || term.mode(Mode::ALT_SCREEN_SAVE).unwrap_or(false)
                                || term.mode(Mode::ALT_SCREEN_LEGACY).unwrap_or(false))
                            && ![
                                Mode::X10_MOUSE,
                                Mode::NORMAL_MOUSE,
                                Mode::BUTTON_MOUSE,
                                Mode::ANY_MOUSE,
                            ]
                            .into_iter()
                            .any(|mode| term.mode(mode).unwrap_or(false))
                    });
                if alternate_scroll {
                    for _ in 0..lines.min(8) {
                        if !self.send_scroll_arrow(cx, down) {
                            break;
                        }
                    }
                    return;
                }
                let scroll_btn = if down {
                    mouse::Button::Five
                } else {
                    mouse::Button::Four
                };
                let mut sent_mouse = false;
                if !e.modifiers.shift {
                    for _ in 0..lines.min(8) {
                        if self.send_mouse(
                            cx,
                            e.abs,
                            mouse::Action::Press,
                            Some(scroll_btn),
                            e.modifiers,
                            false,
                        ) {
                            sent_mouse = true;
                        } else {
                            break;
                        }
                    }
                }
                if !sent_mouse {
                    if let Some(session) = self.session.as_mut() {
                        let delta = if down {
                            lines as isize
                        } else {
                            -(lines as isize)
                        };
                        let _ = session
                            .terminal
                            .scroll_viewport(ScrollViewport::Delta(delta));
                        let _ = self.extend_selection(e.abs);
                        self.redraw_self(cx);
                    }
                }
            }
            Hit::TextCopy(e) => {
                if let Some(text) = self.selected_text() {
                    *e.response.borrow_mut() = Some(text);
                }
            }
            Hit::KeyDown(e) => {
                if !self.ime_preedit.is_empty() || e.modifiers.logo {
                    return;
                }
                self.selection_anchor = None;
                if let Some(session) = self
                    .session
                    .as_ref()
                    .filter(|session| session.terminal.selection().ok().flatten().is_some())
                {
                    let _ = session.terminal.set_selection(None);
                    self.redraw_self(cx);
                }
                if self.session.is_some()
                    && e.key_code == KeyCode::ReturnKey
                    && !e.is_repeat
                    && !e.modifiers.shift
                    && !e.modifiers.control
                    && !e.modifiers.logo
                    && !e.modifiers.alt
                {
                    cx.widget_action(self.uid, KomaTermAction::PromptSubmitted);
                }
                let action = if e.is_repeat {
                    key::Action::Repeat
                } else {
                    key::Action::Press
                };
                let kitty_flags = self
                    .session
                    .as_ref()
                    .and_then(|s| s.terminal.kitty_keyboard_flags().ok())
                    .unwrap_or_else(KittyKeyFlags::empty);
                let kitty_handles_plain_keys = kitty_flags.contains(KittyKeyFlags::REPORT_ALL);
                let is_special = is_special_key(e.key_code);
                let should_encode = is_special
                    || e.modifiers.control
                    || e.modifiers.alt
                    || kitty_handles_plain_keys;
                if should_encode {
                    self.encode_and_send_key(cx, &e, action);
                }
            }
            Hit::KeyUp(e) => {
                if !self.ime_preedit.is_empty() || e.modifiers.logo {
                    return;
                }
                self.encode_and_send_key(cx, &e, key::Action::Release);
            }
            Hit::TextInput(e) => {
                if e.replace_last {
                    self.ime_preedit = e.input.clone();
                    self.redraw_self(cx);
                    return;
                }
                let committed_ime = !self.ime_preedit.is_empty();
                if committed_ime {
                    self.ime_preedit.clear();
                    self.redraw_self(cx);
                }
                if e.was_paste {
                    self.paste_text(cx, &e.input, PasteSource::Clipboard);
                    return;
                }
                let kitty_flags = self
                    .session
                    .as_ref()
                    .and_then(|s| s.terminal.kitty_keyboard_flags().ok())
                    .unwrap_or_else(KittyKeyFlags::empty);
                if kitty_flags.contains(KittyKeyFlags::REPORT_ALL) && !committed_ime {
                    return;
                }
                let filtered: String = e.input.chars().filter(|c| !c.is_control()).collect();
                if !filtered.is_empty() {
                    if let Some(session) = self.session.as_mut() {
                        let _ = session.terminal.scroll_viewport(ScrollViewport::Bottom);
                        session.write(filtered.as_bytes());
                        self.redraw_self(cx);
                    }
                }
            }
            _ => {}
        }
    }
}

fn snap_to_pixel(value: f64, dpi: f64) -> f64 {
    let dpi = dpi.max(1.0);
    (value * dpi).round().max(1.0) / dpi
}

fn link_modifier(mods: KeyModifiers) -> bool {
    if cfg!(target_os = "macos") {
        mods.logo && !mods.control && !mods.shift && !mods.alt
    } else {
        mods.control && !mods.logo && !mods.shift && !mods.alt
    }
}

#[derive(Debug, PartialEq, Eq)]
struct PreeditCluster {
    text: String,
    width: u8,
}

#[derive(Debug, PartialEq, Eq)]
struct PreeditLayout {
    start_col: usize,
    end_col: usize,
    row: usize,
    cluster_offset: usize,
    clusters: Vec<PreeditCluster>,
}

fn build_preedit_layout(
    preedit: &str,
    cursor_col: usize,
    cursor_row: usize,
    total_cols: usize,
) -> Option<PreeditLayout> {
    if preedit.is_empty() || total_cols == 0 {
        return None;
    }
    let chars: Vec<char> = preedit.chars().collect();
    let mut clusters = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (consumed, width) = unicode::grapheme_width(&chars[i..]);
        let consumed = consumed.max(1);
        if width > 0 {
            let text: String = chars[i..i + consumed].iter().collect();
            clusters.push(PreeditCluster { text, width });
        }
        i += consumed;
    }
    if clusters.is_empty() {
        return None;
    }

    let mut width = 0usize;
    let mut cluster_offset = clusters.len();
    for idx in (0..clusters.len()).rev() {
        let cw = usize::from(clusters[idx].width);
        if width + cw > total_cols {
            break;
        }
        width += cw;
        cluster_offset = idx;
    }
    if width == 0 {
        return None;
    }

    let max_col = total_cols - 1;
    let mut start_col = cursor_col.min(max_col);
    let mut end_col = start_col + width - 1;
    if end_col > max_col {
        let shift = end_col - max_col;
        start_col -= shift;
        end_col -= shift;
    }
    Some(PreeditLayout {
        start_col,
        end_col,
        row: cursor_row,
        cluster_offset,
        clusters,
    })
}

fn format_selection(term: &libghostty_vt::Terminal<'_, '_>) -> Option<String> {
    let selection = term.selection().ok()??;
    let mut formatter = Formatter::new(term).ok()?;
    formatter.set_format(FmtFormat::Plain).ok()?;
    formatter.set_trim(true).ok()?;
    formatter.set_unwrap(true).ok()?;
    formatter.set_selection(Some(selection)).ok()?;
    let bytes = formatter.format_alloc(None).ok()?;
    (!bytes.is_empty()).then(|| String::from_utf8_lossy(&bytes).into_owned())
}

#[test]
fn terminal_resets_overview_transform_on_next_draw() {
    let mut cx = Cx::new(Box::new(|_, _| {}));
    let pass = DrawPass::new(&mut cx);
    let mut overview = DrawList2d::new(&mut cx);
    let mut terminal = DrawList2d::new(&mut cx);
    let event = DrawEvent::default();
    let mut cx_draw = CxDraw::new(&mut cx, &event);
    let mut draw = Cx2d::new(&mut cx_draw);
    draw.begin_pass(&pass, None);
    overview.begin_always(&mut draw);
    terminal.begin_always(&mut draw);
    terminal.end(&mut draw);
    overview.end(&mut draw);
    let mut zoom = Mat4f::identity();
    zoom.v[0] = 0.5;
    zoom.v[12] = -100.0;
    overview.set_view_transform(&mut draw, &zoom);
    assert_eq!(terminal.get_view_transform(&draw).v, zoom.v);
    draw.end_pass(&pass);

    draw.begin_pass(&pass, None);
    assert!(begin_terminal_draw(&mut draw, &mut terminal, true));
    assert_eq!(terminal.get_view_transform(&draw).v, Mat4f::identity().v);
    terminal.end(&mut draw);
    draw.end_pass(&pass);
}

#[cfg(test)]
#[test]
fn copied_selection_follows_cells_outside_viewport() {
    let mut term = libghostty_vt::Terminal::new(20, 3).unwrap();
    term.vt_write(b"a beta\r\n");
    let point = GridPoint::Viewport(Coordinate { x: 0, y: 0 });
    let cell = term.grid_ref(point).unwrap();
    term.set_selection(term.select_word(cell).finish().unwrap())
        .unwrap();
    assert_eq!(format_selection(&term).as_deref(), Some("a"));

    term.vt_write(b"second\r\nthird\r\nfourth\r\n");
    assert_eq!(format_selection(&term).as_deref(), Some("a"));
    term.scroll_viewport(ScrollViewport::Top).unwrap();
    assert_eq!(format_selection(&term).as_deref(), Some("a"));
}

#[cfg(test)]
#[test]
fn preedit_layout_measures_cells_shifts_left_and_clips_from_start() {
    let layout = build_preedit_layout("aあb", 2, 1, 10).unwrap();
    assert_eq!((layout.start_col, layout.end_col, layout.row), (2, 5, 1));
    assert_eq!(layout.cluster_offset, 0);
    assert_eq!(
        layout
            .clusters
            .iter()
            .map(|c| (c.text.as_str(), c.width))
            .collect::<Vec<_>>(),
        [("a", 1), ("あ", 2), ("b", 1)]
    );

    let shifted = build_preedit_layout("あいう", 8, 0, 10).unwrap();
    assert_eq!((shifted.start_col, shifted.end_col), (4, 9));
    assert_eq!(shifted.cluster_offset, 0);

    let clipped = build_preedit_layout("あいう", 0, 0, 4).unwrap();
    assert_eq!((clipped.start_col, clipped.end_col), (0, 3));
    assert_eq!(clipped.cluster_offset, 1);
    assert_eq!(
        clipped.clusters[clipped.cluster_offset..]
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["い", "う"]
    );
}

#[cfg(test)]
#[test]
fn snap_to_pixel_aligns_cell_size_with_device_pixels() {
    assert_eq!(snap_to_pixel(17.24, 2.0), 17.0);
    assert_eq!(snap_to_pixel(17.26, 2.0), 17.5);
    assert_eq!(snap_to_pixel(0.1, 2.0), 0.5);
}

/// Shrink factor so a glyph of `advance` fits in `available`; never enlarges.
fn fit_scale(advance: f32, available: f32) -> f32 {
    if advance > available {
        available / advance
    } else {
        1.0
    }
}

/// Horizontal rescale that puts a shaped run of `chars` cells on the cell grid.
/// Returns 1.0 when the natural width is too far from the grid to be a monospace run.
fn run_x_scale(chars: usize, cell_w: f32, run_width: f32) -> f32 {
    if run_width <= 0.0 {
        return 1.0;
    }
    let ratio = chars as f32 * cell_w / run_width;
    if (0.9..=1.1).contains(&ratio) {
        ratio
    } else {
        1.0
    }
}

fn face_of(bold: bool, italic: bool) -> u8 {
    (u8::from(bold) * FACE_BOLD) | (u8::from(italic) * FACE_ITALIC)
}

fn system_font_family<'a>(
    vm: &mut ScriptVm,
    style: ScriptObject,
    names: impl Iterator<Item = &'a String>,
    weight: f32,
    italic: bool,
) -> FontFamily {
    let family = vm.new_object();
    for name in names {
        let member = vm.new_object();
        let system = vm.new_string(name);
        vm.set_value_def(member, id!(system), system);
        vm.set_value_def(member, id!(weight), weight);
        vm.set_value_def(member, id!(italic), italic);
        vm.vec_push(family, NIL, member);
    }
    if let Some(fallback) = vm.value(style, id!(font_family)).as_object() {
        vm.heap_mut().vec_push_vec(family, fallback, NoTrap);
    }
    FontFamily::script_from_value(vm, family.into())
}

#[cfg(test)]
#[test]
fn fit_scale_only_shrinks() {
    assert_eq!(fit_scale(8.0, 8.0), 1.0);
    assert_eq!(fit_scale(6.0, 8.0), 1.0);
    assert_eq!(fit_scale(10.0, 8.0), 0.8);
}

#[cfg(test)]
#[test]
fn run_x_scale_lands_on_cell_grid() {
    // 5 cells of 8.0 shaped with a natural advance of 7.8 each.
    let scale = run_x_scale(5, 8.0, 5.0 * 7.8);
    assert!((7.8 * 5.0 * scale - 40.0).abs() < 1e-4);
}

#[cfg(test)]
#[test]
fn run_x_scale_ignores_non_monospace_runs() {
    assert_eq!(run_x_scale(3, 8.0, 0.0), 1.0);
    assert_eq!(run_x_scale(3, 8.0, 40.0), 1.0);
    assert_eq!(run_x_scale(3, 8.0, 10.0), 1.0);
}

/// Splitting a run (selection, color change) must not move glyphs: the i-th glyph of a
/// whole run and the same glyph drawn alone at its cell land at the same x.
#[cfg(test)]
#[test]
fn split_run_keeps_glyph_positions() {
    let (cell_w, advance, chars) = (8.0_f32, 7.83_f32, 6usize);
    let scale = run_x_scale(chars, cell_w, advance * chars as f32);
    for i in 0..chars {
        let in_run = i as f32 * advance * scale;
        let alone = i as f32 * cell_w;
        assert!(
            (in_run - alone).abs() < 0.01,
            "glyph {i}: {in_run} vs {alone}"
        );
    }
}

#[cfg(test)]
#[test]
fn face_of_combines_bold_and_italic() {
    assert_eq!(face_of(false, false), 0);
    assert_eq!(face_of(true, false), FACE_BOLD);
    assert_eq!(face_of(false, true), FACE_ITALIC);
    assert_eq!(face_of(true, true), FACE_BOLD | FACE_ITALIC);
}
