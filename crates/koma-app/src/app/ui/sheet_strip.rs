//! Horizontally scrollable strip of Komas that zooms out GPU-side into a Niri-like live-canvas Overview.

use std::collections::HashMap;

use super::koma_header::{format_koma_header, home_dir};
use koma_app::data::config::{CenterFocused, ScaleConfig};
use koma_app::data::ghostty_config::TerminalSettings;
use koma_core::model::{
    InputMode, KomaContent, KomaId, KomaWidth, ProgramStatusState, SheetId, MIN_PROPORTIONAL_WIDTH,
};
use makepad_widgets::event::ScrollPhase;
use makepad_widgets::turtle::RowAlign;
use makepad_widgets::*;

mod animation;
#[cfg(feature = "bench")]
mod bench;
mod input;
mod overview;
mod widgets;

use animation::{CloseGap, StripAnimation};
#[cfg(feature = "bench")]
use bench::SheetDrawMetrics;
use input::{resolve_sheet_scroll, PinchTarget, ResizeDrag, StripDrag};
use overview::OverviewState;
use widgets::KomaWidget;

pub const STRIP_SPACING: f64 = 10.0;
const HEADER_HEIGHT: f64 = 22.0;
const DEFAULT_OVERVIEW_SCALE: f64 = 0.44;
const OVERVIEW_RENDER_EPS: f64 = 0.002;
const DRAG_THRESHOLD_PX: f64 = 8.0;

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    set_type_default() do #(DrawKomaFrame::script_shader(vm)) {
        ..mod.draw.DrawQuad
        border_color: #0000
        bg_color: #0000
        border_radius: 0.0
        border_size: 2.0
        pixel: fn() {
            // Sdf2d.box uses 2*r as the visual corner radius.
            let sdf = Sdf2d.viewport(self.pos * self.rect_size)
            sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, self.border_radius * 0.5)
            let outer_a = 1.0 - smoothstep(-0.5, 0.5, sdf.dist)
            let inner_a = 1.0 - smoothstep(-0.5, 0.5, sdf.dist + self.border_size)
            let b = vec4(self.border_color.rgb * self.border_color.a, self.border_color.a)
            let bg = vec4(self.bg_color.rgb * self.bg_color.a, self.bg_color.a)
            return b * clamp(outer_a - inner_a, 0.0, 1.0) + bg * (1.0 - outer_a)
        }
    }

    mod.widgets.SheetStripBase = #(SheetStrip::register_widget(vm))
    mod.widgets.SheetStrip = set_type_default() do mod.widgets.SheetStripBase{
        width: Fill
        height: Fill
        scroll_bars: ScrollBars{
            show_scroll_x: true
            show_scroll_y: false
        }
        term_template: KomaTerm{
            focus_on_first_draw: false
        }
        web_template: WebKoma{}
        status_dot: StatusDot{}
        draw_strip_bg +: {
            color: theme.color_surface
        }
        draw_overview_bg +: {
            color: mix(theme.color_surface, #0, 0.3)
        }
        overview_border: theme.color_outline_variant
        overview_header: theme.color_surface_container
        draw_border +: {
            color: theme.color_outline_variant
        }
        draw_header +: {
            color: theme.color_surface_container
        }
        draw_drop_bar +: {
            color: theme.color_primary
        }
        draw_title +: {
            color: theme.color_on_surface
            text_style: theme.font_regular{
                font_size: 11
            }
        }
        draw_detail +: {
            color: theme.color_on_surface_variant
            text_style: theme.font_regular{
                font_size: 11
            }
        }
        draw_sheet_label +: {
            color: theme.color_on_surface_variant
            text_style: theme.font_regular{
                font_size: 20
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum SheetStripAction {
    #[default]
    None,
    FocusKoma {
        koma_id: KomaId,
        enter_content_input: bool,
    },
    EnterOverviewTarget {
        sheet_idx: usize,
        koma_id: Option<KomaId>,
    },
    ExitOverview,
    MoveKoma {
        koma_id: KomaId,
        target_sheet: usize,
        target_index: usize,
    },
    ResizeKoma {
        koma_id: KomaId,
        width: f64,
    },
    OverviewSettled,
}

#[derive(Clone, Debug)]
struct KomaSlot {
    koma_id: KomaId,
    content: KomaContent,
    label: String,
    detail: String,
    status: Option<ProgramStatusState>,
    display_width: KomaWidth,
    width: f64,
    focused: bool,
}

#[derive(Clone, Debug)]
struct SheetSnapshot {
    sheet_id: SheetId,
    label: String,
    focused_koma_id: Option<KomaId>,
    komas: Vec<KomaSlot>,
}

impl SheetSnapshot {
    fn koma_x_span(&self, koma_idx: usize, koma_gap: f64) -> (f64, f64) {
        let start_x = koma_gap
            + self.komas[..koma_idx]
                .iter()
                .map(|s| s.width + koma_gap)
                .sum::<f64>();
        (start_x, start_x + self.komas[koma_idx].width)
    }

    fn total_width(&self, koma_gap: f64) -> f64 {
        if self.komas.is_empty() {
            640.0
        } else {
            koma_gap * 2.0
                + self.komas.iter().map(|b| b.width).sum::<f64>()
                + koma_gap * self.komas.len().saturating_sub(1) as f64
        }
    }

    fn gap_x(&self, insert_idx: usize, koma_gap: f64) -> f64 {
        if insert_idx == 0 || self.komas.is_empty() {
            koma_gap * 0.5
        } else if insert_idx >= self.komas.len() {
            let (_, ex) = self.koma_x_span(self.komas.len() - 1, koma_gap);
            ex + koma_gap * 0.5
        } else {
            let (sx, _) = self.koma_x_span(insert_idx, koma_gap);
            sx - koma_gap * 0.5
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct StripThemeColors {
    dark: bool,
    koma_mode_border: Vec4f,
    koma_mode_header: Vec4f,
    inactive_border: Vec4f,
    inactive_header: Vec4f,
}

impl Default for StripThemeColors {
    fn default() -> Self {
        Self::for_scheme(true)
    }
}

impl StripThemeColors {
    fn for_scheme(dark: bool) -> Self {
        if dark {
            Self {
                dark: true,
                koma_mode_border: vec4(0.22, 0.74, 0.97, 1.0),
                koma_mode_header: vec4(0.11, 0.22, 0.33, 1.0),
                inactive_border: vec4(0.16, 0.19, 0.27, 1.0),
                inactive_header: vec4(0.09, 0.10, 0.15, 1.0),
            }
        } else {
            Self {
                dark: false,
                koma_mode_border: vec4(0.02, 0.52, 0.78, 1.0),
                koma_mode_header: vec4(0.82, 0.93, 0.98, 1.0),
                inactive_border: vec4(0.78, 0.81, 0.86, 1.0),
                inactive_header: vec4(0.91, 0.93, 0.96, 1.0),
            }
        }
    }
}

#[derive(Script, ScriptHook)]
#[repr(C)]
struct DrawKomaFrame {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    border_color: Vec4f,
    #[live]
    bg_color: Vec4f,
    #[live]
    border_radius: f32,
    #[live]
    border_size: f32,
}

fn status_dot_kind(state: ProgramStatusState) -> Option<StatusKind> {
    match state {
        ProgramStatusState::Blocked => Some(StatusKind::Warning),
        ProgramStatusState::Working => Some(StatusKind::InProgress),
        ProgramStatusState::Done => Some(StatusKind::Success),
        ProgramStatusState::Error => Some(StatusKind::Error),
        ProgramStatusState::Idle => None,
    }
}

#[derive(Clone, Copy)]
struct KomaStyle {
    highlight_glow: bool,
    colors: (Vec4f, Vec4f),
}

struct KomaPainter<'a> {
    mode: InputMode,
    theme_colors: StripThemeColors,
    accent_color: Vec4f,
    koma_gap: f64,
    koma_radius: f64,
    strip_bg: Vec4f,
    draw_border: &'a mut DrawColor,
    draw_koma_frame: &'a mut DrawKomaFrame,
    draw_header: &'a mut DrawColor,
    status_dot: &'a mut StatusDot,
    draw_title: &'a mut DrawText,
    draw_detail: &'a mut DrawText,
    session_prefixes: &'a [String],
    vimium_config: &'a crate::app::feature::web::WebNavigationConfig,
    koma_widgets: &'a mut HashMap<KomaId, KomaWidget>,
}

impl KomaPainter<'_> {
    fn slot_colors(&self, focused: bool) -> (Vec4f, Vec4f) {
        let t = &self.theme_colors;
        if !focused {
            return (t.inactive_border, t.inactive_header);
        }
        match self.mode {
            InputMode::KomaMode | InputMode::Overview => (t.koma_mode_border, t.koma_mode_header),
            InputMode::ContentInput => {
                // Reuse `draw_drop_bar.color` so ContentInput focus tracks `theme.color_primary`.
                let accent = self.accent_color;
                let mix = if t.dark { 0.20 } else { 0.14 };
                let header = t.inactive_header * (1.0 - mix) + accent * mix;
                (accent, vec4(header.x, header.y, header.z, 1.0))
            }
        }
    }

    fn draw_koma(
        &mut self,
        cx: &mut Cx2d,
        scope: &mut Scope,
        slot: &KomaSlot,
        koma_walk: Walk,
        style: Option<KomaStyle>,
    ) -> Rect {
        let radius = self.koma_radius as f32;
        if let Some(style) = style.filter(|_| radius <= 0.0) {
            let preview = cx.peek_walk_turtle(koma_walk);
            let border = if style.highlight_glow {
                preview.add_margin(dvec2(4.0, 4.0))
            } else {
                preview
            };
            self.draw_border.color = style.colors.0;
            self.draw_border.draw_abs(cx, border);
        }

        cx.begin_turtle(
            koma_walk,
            Layout {
                flow: Flow::Down,
                padding: Inset {
                    left: 2.0,
                    right: 2.0,
                    top: 2.0,
                    bottom: 2.0,
                },
                spacing: 0.0,
                ..Layout::default()
            },
        );

        let header_walk = Walk::new(Size::fill(), Size::Fixed(HEADER_HEIGHT));
        if let Some(style) = style {
            self.draw_koma_header(cx, slot, header_walk, style);
        } else {
            cx.walk_turtle(header_walk);
        }

        if let Some(widget) = self.koma_widgets.get_mut(&slot.koma_id) {
            let walk = Walk::fill();
            if matches!(widget, KomaWidget::Web(_)) {
                if let Some(mut web) = widget.web_mut() {
                    web.draw_in_sheet(cx, walk, style.is_some());
                }
            } else if style.is_some() {
                widget.as_widget_mut().draw_walk_all(cx, scope, walk);
            } else if let Some(mut term) = widget.terminal_mut() {
                // Keep input areas and content sizes current while omitting paint.
                term.draw_content(cx, walk, false);
            }
        }

        let rect = cx.end_turtle();
        if let Some(style) = style.filter(|_| radius > 0.0) {
            // shortcut: masks corners with strip_bg, so translucent terminal backgrounds show strip_bg at the clipped corners.
            let (frame_rect, border_radius, border_size, bg_color) = if style.highlight_glow {
                (
                    rect.add_margin(dvec2(4.0, 4.0)),
                    radius + 4.0,
                    6.0,
                    vec4(0.0, 0.0, 0.0, 0.0),
                )
            } else {
                (rect, radius, 2.0, self.strip_bg)
            };
            self.draw_koma_frame.border_color = style.colors.0;
            self.draw_koma_frame.bg_color = bg_color;
            self.draw_koma_frame.border_radius = border_radius;
            self.draw_koma_frame.border_size = border_size;
            self.draw_koma_frame.draw_abs(cx, frame_rect);
        }
        rect
    }

    fn draw_koma_header(
        &mut self,
        cx: &mut Cx2d,
        slot: &KomaSlot,
        header_walk: Walk,
        style: KomaStyle,
    ) {
        let header_rect = cx.peek_walk_turtle(header_walk);
        self.draw_header.color = style.colors.1;
        self.draw_header.draw_abs(cx, header_rect);

        cx.begin_turtle(
            header_walk,
            Layout {
                flow: Flow::Right {
                    row_align: RowAlign::Top,
                    wrap: false,
                },
                padding: Inset {
                    left: 8.0,
                    right: 8.0,
                    top: 0.0,
                    bottom: 0.0,
                },
                align: Align { x: 0.0, y: 0.5 },
                ..Layout::default()
            },
        );
        if let Some(status_kind) = slot.status.and_then(status_dot_kind) {
            self.status_dot.status = status_kind;
            let _ = self.status_dot.draw_walk(
                cx,
                &mut Scope::empty(),
                Walk::fixed(10.0, 10.0).with_margin_right(6.0),
            );
        }
        let (primary, mut secondary) = format_koma_header(
            &slot.content,
            &slot.label,
            &slot.detail,
            self.session_prefixes,
            home_dir(),
        );
        if let KomaContent::Web {
            vimium_override, ..
        } = slot.content
        {
            if !koma_app::data::config::effective_vimium_enabled(
                self.vimium_config.enabled,
                &self.vimium_config.ignored_hosts,
                &slot.detail,
                vimium_override,
            ) {
                if secondary.is_empty() {
                    secondary = "[Vimium OFF]".to_string();
                } else {
                    secondary.push_str("  [Vimium OFF]");
                }
            }
        }
        self.draw_title
            .draw_walk(cx, Walk::fit(), Align::default(), &primary);
        if !secondary.is_empty() {
            let detail = format!("  {secondary}");
            self.draw_detail
                .draw_walk(cx, Walk::fit(), Align::default(), &detail);
        }
        cx.end_turtle();
    }

    fn draw_sheet_row_at(
        &mut self,
        cx: &mut Cx2d,
        scope: &mut Scope,
        slots: &[KomaSlot],
        origin: Vec2d,
        row_height: f64,
        mut koma_rects: Option<&mut Vec<(KomaId, Rect)>>,
    ) {
        cx.begin_turtle(
            Walk::new(Size::fit(), Size::Fixed(row_height)).with_abs_pos(origin),
            Layout {
                flow: Flow::Right {
                    row_align: RowAlign::Top,
                    wrap: false,
                },
                spacing: self.koma_gap,
                ..Layout::default()
            },
        );
        if slots.is_empty() {
            self.draw_title.draw_walk(
                cx,
                Walk::fit(),
                Align::default(),
                "Empty Sheet — Cmd+T: Palette | Cmd+Shift+T: Terminal | Ctrl+,: Koma Mode",
            );
        } else {
            for slot in slots {
                let koma_walk = Walk::new(Size::Fixed(slot.width), Size::Fixed(row_height));
                let drawn_rect = self.draw_koma(
                    cx,
                    scope,
                    slot,
                    koma_walk,
                    Some(KomaStyle {
                        highlight_glow: false,
                        colors: self.slot_colors(slot.focused),
                    }),
                );
                if let Some(rects) = koma_rects.as_deref_mut() {
                    rects.push((slot.koma_id.clone(), drawn_rect));
                }
            }
        }
        cx.end_turtle();
    }
}

#[derive(Script, ScriptHook, Widget)]
pub struct SheetStrip {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[redraw]
    #[live]
    draw_strip_bg: DrawColor,
    #[live]
    scroll_bars: ScrollBars,
    #[live]
    draw_overview_bg: DrawColor,
    #[live]
    overview_border: Vec4f,
    #[live]
    overview_header: Vec4f,
    #[live]
    draw_border: DrawColor,
    #[live]
    draw_koma_frame: DrawKomaFrame,
    #[live]
    draw_header: DrawColor,
    #[live]
    status_dot: StatusDot,
    #[live]
    draw_drop_bar: DrawColor,
    #[live]
    draw_title: DrawText,
    #[live]
    draw_detail: DrawText,
    #[live]
    draw_sheet_label: DrawText,
    #[live]
    term_template: ScriptObjectRef,
    #[live]
    web_template: ScriptObjectRef,
    #[rust]
    web_koma_binder: Option<widgets::WebKomaBinder>,
    #[rust]
    terminal_settings: TerminalSettings,
    #[rust]
    terminal_shell: Option<String>,
    #[rust]
    session_prefixes: Vec<String>,
    #[rust]
    vimium_config: crate::app::feature::web::WebNavigationConfig,
    #[rust]
    koma_widgets: HashMap<KomaId, KomaWidget>,
    #[rust]
    sheets: Vec<SheetSnapshot>,
    #[rust]
    active_sheet: usize,
    #[rust]
    sheet_scroll_x: HashMap<SheetId, f64>,
    #[rust]
    koma_rects: Vec<(KomaId, Rect)>,
    #[cfg(feature = "bench")]
    #[rust(SheetDrawMetrics::from_env())]
    draw_metrics: Option<SheetDrawMetrics>,
    #[rust]
    content_pinch: Option<PinchTarget>,
    #[rust(InputMode::ContentInput)]
    mode: InputMode,
    #[rust]
    pending_reveal_koma: Option<KomaId>,
    #[rust]
    pending_center_koma: Option<KomaId>,
    #[rust]
    discard_scroll_continuation: bool,
    #[rust]
    strip_scroll_gesture: Option<bool>,
    #[rust]
    center_focused: CenterFocused,
    #[rust]
    scale: ScaleConfig,
    #[rust]
    theme_colors: StripThemeColors,
    #[rust(STRIP_SPACING)]
    koma_gap: f64,
    #[rust]
    koma_radius: f64,
    #[rust]
    strip_drag: Option<StripDrag>,
    #[rust]
    resize_drag: Option<ResizeDrag>,
    #[rust]
    last_viewport: Rect,
    #[rust]
    anim: StripAnimation,
    #[rust]
    overview: OverviewState,
    #[rust]
    pending_captures: Vec<widgets::PendingCaptureRequest>,
    #[rust]
    in_flight_captures: Vec<widgets::InFlightCapture>,
}

impl SheetStrip {
    pub fn overview_t(&self) -> f64 {
        self.overview.t
    }

    pub fn usable_width(&self) -> f64 {
        (self.effective_viewport_size().x - 2.0 * self.koma_gap).max(MIN_PROPORTIONAL_WIDTH)
    }

    fn refresh_slot_widths(&mut self, viewport_w: f64) {
        let usable = (viewport_w - 2.0 * self.koma_gap).max(MIN_PROPORTIONAL_WIDTH);
        for sheet in &mut self.sheets {
            for slot in &mut sheet.komas {
                slot.width = self
                    .resize_drag
                    .as_ref()
                    .filter(|drag| drag.koma_id == slot.koma_id)
                    .and_then(|drag| drag.preview_width)
                    .unwrap_or_else(|| slot.display_width.effective_width(usable, self.koma_gap));
                if slot.content.is_web() {
                    if let Some(live_url) = self
                        .koma_widgets
                        .get(&slot.koma_id)
                        .and_then(KomaWidget::web)
                        .and_then(|w| w.current_url())
                    {
                        slot.detail = live_url;
                    }
                }
            }
        }
    }

    fn effective_viewport_size(&self) -> Vec2d {
        if self.last_viewport.size.x > 1.0 && self.last_viewport.size.y > 1.0 {
            self.last_viewport.size
        } else {
            dvec2(1264.0, 680.0)
        }
    }

    pub(super) fn max_scroll_x(&self, view_w: f64) -> f64 {
        if view_w <= 1.0 {
            return 0.0;
        }
        self.sheets.get(self.active_sheet).map_or(0.0, |sheet| {
            (sheet.total_width(self.koma_gap) - view_w).max(0.0)
        })
    }

    fn target_scroll_x_for_koma(&self, koma_id: &KomaId, view_w: f64) -> Option<f64> {
        if view_w <= 1.0 {
            return None;
        }
        let sheet = self.sheets.get(self.active_sheet)?;
        let target_idx = sheet.komas.iter().position(|s| &s.koma_id == koma_id)?;
        let (start_x, end_x) = sheet.koma_x_span(target_idx, self.koma_gap);
        let want_left = (start_x - self.koma_gap).max(0.0);
        let want_right = end_x + self.koma_gap;
        let max_scroll = self.max_scroll_x(view_w);
        let cur_x = self
            .anim
            .scroll_target_x
            .unwrap_or_else(|| self.scroll_bars.get_scroll_pos().x)
            .min(max_scroll);

        reveal_scroll_x(want_left, want_right, cur_x, view_w).map(|x| x.min(max_scroll))
    }

    fn target_center_scroll_x_for_koma(&self, koma_id: &KomaId, view_w: f64) -> Option<f64> {
        if view_w <= 1.0 {
            return None;
        }
        let sheet = self.sheets.get(self.active_sheet)?;
        let target_idx = sheet.komas.iter().position(|s| &s.koma_id == koma_id)?;
        let (start_x, end_x) = sheet.koma_x_span(target_idx, self.koma_gap);
        let max_scroll = (sheet.total_width(self.koma_gap) - view_w).max(0.0);
        Some(((start_x + end_x) * 0.5 - view_w * 0.5).clamp(0.0, max_scroll))
    }

    fn target_reveal_scroll_x_for_koma(&self, koma_id: &KomaId, view_w: f64) -> Option<f64> {
        match self.center_focused {
            CenterFocused::Never => self.target_scroll_x_for_koma(koma_id, view_w),
            CenterFocused::Always => self.target_center_scroll_x_for_koma(koma_id, view_w),
            CenterFocused::OnOverflow => {
                self.target_scroll_x_for_koma(koma_id, view_w)?;
                self.target_center_scroll_x_for_koma(koma_id, view_w)
            }
        }
    }

    pub fn center_focused_koma(&mut self, cx: &mut Cx) {
        let Some(koma_id) = self
            .sheets
            .get(self.active_sheet)
            .and_then(|d| d.focused_koma_id.clone())
        else {
            return;
        };
        let view_w = self.scroll_bars.get_scroll_view_visible().x;
        if view_w <= 1.0 {
            self.pending_center_koma = Some(koma_id);
            return;
        }
        self.pending_center_koma = None;
        if let Some(target_x) = self.target_center_scroll_x_for_koma(&koma_id, view_w) {
            self.animate_scroll_to(cx, target_x);
        }
    }

    fn ensure_koma_visible(&mut self, cx: &mut Cx, koma_id: &KomaId, animate: bool) {
        let view_w = self.scroll_bars.get_scroll_view_visible().x;
        if view_w <= 1.0 {
            self.pending_reveal_koma = Some(koma_id.clone());
            return;
        }
        self.pending_reveal_koma = None;
        if let Some(target_x) = self.target_reveal_scroll_x_for_koma(koma_id, view_w) {
            if animate {
                self.animate_scroll_to(cx, target_x);
            } else {
                self.anim.scroll_target_x = None;
                let _ = self
                    .scroll_bars
                    .set_scroll_pos_no_clip(cx, dvec2(target_x, 0.0));
            }
        }
    }

    pub fn set_theme(&mut self, dark: bool) {
        self.theme_colors = StripThemeColors::for_scheme(dark);
    }
}

impl Widget for SheetStrip {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if matches!(event, Event::Signal | Event::Shutdown) {
            #[cfg(feature = "bench")]
            let measure = matches!(event, Event::Signal)
                && crate::bench::active(crate::bench::Metric::TerminalSignal);
            #[cfg(feature = "bench")]
            if measure {
                koma_terminal::bench::begin_signal();
            }
            for widget in self.koma_widgets.values_mut() {
                widget.as_widget_mut().handle_event(cx, event, scope);
            }
            #[cfg(feature = "bench")]
            if measure {
                let (elapsed, bytes) = koma_terminal::bench::finish_signal();
                if bytes > 0 {
                    crate::bench::record(elapsed, bytes as u64);
                }
            }
            if matches!(event, Event::Signal) {
                self.poll_in_flight_captures(cx);
                if self.is_overview_rendered() {
                    self.redraw(cx);
                }
            } else {
                self.fail_all_captures("Application shutting down");
            }
            return;
        }

        if let Event::Scroll(scroll) = event {
            match scroll.phase {
                ScrollPhase::Began => {
                    self.discard_scroll_continuation = false;
                    self.strip_scroll_gesture = None;
                }
                ScrollPhase::Changed
                | ScrollPhase::Ended
                | ScrollPhase::Momentum
                | ScrollPhase::MomentumEnded
                    if self.discard_scroll_continuation =>
                {
                    self.strip_scroll_gesture = None;
                    return;
                }
                _ => {}
            }
        }

        if self.anim.animating {
            if let Some(ne) = self.anim.next_frame.is_event(event) {
                self.step_animation(cx, ne.time);
            }
        }

        if self.mode == InputMode::Overview {
            self.handle_overview_event(cx, event);
            return;
        }
        // Focus is already on the chosen Koma, but pointer coordinates still belong to Overview.
        if self.is_overview_rendered()
            && !matches!(
                event,
                Event::KeyFocus(_)
                    | Event::KeyFocusLost(_)
                    | Event::KeyDown(_)
                    | Event::KeyUp(_)
                    | Event::TextInput(_)
                    | Event::TextCopy(_)
                    | Event::TextCut(_)
                    | Event::TextRangeReplace(_)
                    | Event::ImeAction(_)
            )
        {
            return;
        }

        if let Event::Pinch(pinch) = event {
            self.handle_content_pinch(cx, event, pinch.phase, pinch.scale);
            return;
        }

        let mut actions = Vec::new();
        self.scroll_bars
            .handle_main_event(cx, event, scope, &mut actions);
        let _ = self.scroll_bars.catch_fling_on_press(cx, event);

        if self.handle_resize_event(cx, event) || self.handle_strip_pointer_event(cx, event) {
            return;
        }

        let is_scroll = matches!(event, Event::Scroll(_));
        let sheet_scroll_event = if let Event::Scroll(scroll) = event {
            let over_web_content = self.is_over_web_content(scroll.abs);
            resolve_sheet_scroll(&mut self.strip_scroll_gesture, scroll, over_web_content).map(
                |delta_x| {
                    let mut adjusted = scroll.clone();
                    adjusted.scroll = dvec2(delta_x, 0.0);
                    Event::Scroll(adjusted)
                },
            )
        } else {
            None
        };
        let strip_takes_scroll = sheet_scroll_event.is_some();
        if strip_takes_scroll {
            self.anim.scroll_target_x = None;
        }
        let strip_claims_x = sheet_scroll_event
            .as_ref()
            .is_some_and(|ev| self.scroll_bars.scroll_container_axes(cx, ev)[0]);

        cx.begin_scroll_container([strip_claims_x, false]);
        if !strip_takes_scroll {
            if let Some(sheet) = self.sheets.get(self.active_sheet) {
                for slot in &sheet.komas {
                    if let Some(widget) = self.koma_widgets.get_mut(&slot.koma_id) {
                        widget.as_widget_mut().handle_event(cx, event, scope);
                    }
                }
            }
        }
        cx.end_scroll_container([strip_claims_x, false]);

        if let Some(sheet_ev) = &sheet_scroll_event {
            #[cfg(feature = "bench")]
            let previous_x = self
                .draw_metrics
                .is_some()
                .then(|| self.scroll_bars.get_scroll_pos().x);
            self.scroll_bars
                .handle_scroll_event(cx, sheet_ev, scope, &mut actions);
            #[cfg(feature = "bench")]
            if previous_x.is_some_and(|x| x != self.scroll_bars.get_scroll_pos().x) {
                if let Some(metrics) = &mut self.draw_metrics {
                    metrics.pending = true;
                }
            }
        } else if !is_scroll {
            self.scroll_bars
                .handle_scroll_event(cx, event, scope, &mut actions);
        }
        if !actions.is_empty() {
            cx.redraw_area_and_children(self.scroll_bars.area());
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let outer_rect = cx.peek_walk_turtle(walk);
        self.last_viewport = outer_rect;
        self.process_pending_captures(cx, scope, outer_rect);
        self.draw_strip_bg.draw_abs(cx, outer_rect);

        if self.is_overview_rendered() {
            return self.draw_overview_canvas(cx, scope, walk);
        }

        if outer_rect.size.x > 1.0 {
            self.refresh_slot_widths(outer_rect.size.x);
            if let Some(center_id) = self.pending_center_koma.take() {
                if let Some(target_x) =
                    self.target_center_scroll_x_for_koma(&center_id, outer_rect.size.x)
                {
                    self.scroll_bars
                        .set_scroll_pos_no_clip(cx, dvec2(target_x, 0.0));
                }
            } else if let Some(pending_id) = self.pending_reveal_koma.take() {
                if let Some(target_x) =
                    self.target_reveal_scroll_x_for_koma(&pending_id, outer_rect.size.x)
                {
                    self.scroll_bars
                        .set_scroll_pos_no_clip(cx, dvec2(target_x, 0.0));
                }
            }
        }

        self.koma_rects.clear();
        if let Some(slide) = &self.anim.sheet_slide {
            let prev_scroll_x = slide.prev_scroll_x;
            let offset_y = slide.offset_y;
            let direction = slide.direction;
            let prev_slots = self
                .sheets
                .iter()
                .find(|d| d.sheet_id == slide.prev_sheet_id)
                .map_or(&[][..], |d| d.komas.as_slice());
            let cur_slots = self
                .sheets
                .get(self.active_sheet)
                .map_or(&[][..], |d| d.komas.as_slice());
            let cur_scroll_x = self.scroll_bars.get_scroll_pos().x;
            let row_h = (outer_rect.size.y - 2.0 * self.koma_gap).max(40.0);
            let mut painter = KomaPainter {
                mode: self.mode,
                theme_colors: self.theme_colors,
                accent_color: self.draw_drop_bar.color,
                koma_gap: self.koma_gap,
                koma_radius: self.koma_radius,
                strip_bg: self.draw_strip_bg.color,
                draw_border: &mut self.draw_border,
                draw_koma_frame: &mut self.draw_koma_frame,
                draw_header: &mut self.draw_header,
                status_dot: &mut self.status_dot,
                draw_title: &mut self.draw_title,
                draw_detail: &mut self.draw_detail,
                session_prefixes: &self.session_prefixes,
                vimium_config: &self.vimium_config,
                koma_widgets: &mut self.koma_widgets,
            };

            cx.begin_turtle(
                Walk::fixed(outer_rect.size.x, outer_rect.size.y).with_abs_pos(outer_rect.pos),
                Layout {
                    clip_x: true,
                    clip_y: true,
                    ..Layout::default()
                },
            );
            let prev_y =
                outer_rect.pos.y + self.koma_gap + offset_y - direction * outer_rect.size.y;
            painter.draw_sheet_row_at(
                cx,
                scope,
                prev_slots,
                dvec2(outer_rect.pos.x + self.koma_gap - prev_scroll_x, prev_y),
                row_h,
                None,
            );
            let cur_y = outer_rect.pos.y + self.koma_gap + offset_y;
            painter.draw_sheet_row_at(
                cx,
                scope,
                cur_slots,
                dvec2(outer_rect.pos.x + self.koma_gap - cur_scroll_x, cur_y),
                row_h,
                Some(&mut self.koma_rects),
            );
            cx.end_turtle();
            return DrawStep::done();
        }

        #[cfg(feature = "bench")]
        let mut sample = self
            .draw_metrics
            .as_mut()
            .and_then(SheetDrawMetrics::begin_draw);
        self.scroll_bars.begin(
            cx,
            walk,
            Layout {
                flow: Flow::Right {
                    row_align: RowAlign::Top,
                    wrap: false,
                },
                padding: Inset {
                    left: self.koma_gap,
                    right: self.koma_gap,
                    top: self.koma_gap,
                    bottom: self.koma_gap,
                },
                spacing: self.koma_gap,
                ..Layout::default()
            },
        );

        let slots = self
            .sheets
            .get(self.active_sheet)
            .map_or(&[][..], |d| d.komas.as_slice());

        if slots.is_empty() {
            let color = self.draw_title.color;
            if let Some(gap) = &self.anim.trailing_close_gap {
                self.draw_title.color.w *= (1.0 - gap.remaining()) as f32;
            }
            self.draw_title.draw_walk(
                cx,
                Walk::fit(),
                Align::default(),
                "Empty Sheet — Cmd+T: Palette | Cmd+Shift+T: Terminal | Ctrl+,: Koma Mode",
            );
            self.draw_title.color = color;
        } else {
            let mut painter = KomaPainter {
                mode: self.mode,
                theme_colors: self.theme_colors,
                accent_color: self.draw_drop_bar.color,
                koma_gap: self.koma_gap,
                koma_radius: self.koma_radius,
                strip_bg: self.draw_strip_bg.color,
                draw_border: &mut self.draw_border,
                draw_koma_frame: &mut self.draw_koma_frame,
                draw_header: &mut self.draw_header,
                status_dot: &mut self.status_dot,
                draw_title: &mut self.draw_title,
                draw_detail: &mut self.draw_detail,
                session_prefixes: &self.session_prefixes,
                vimium_config: &self.vimium_config,
                koma_widgets: &mut self.koma_widgets,
            };
            for slot in slots {
                let gap = self.anim.close_gap_width(&slot.koma_id);
                let offset = self.anim.reorder_offset(&slot.koma_id);
                let mut koma_walk =
                    Walk::new(Size::Fixed(slot.width), Size::fill()).with_margin_left(gap + offset);
                // Translate the Koma without changing the row's scroll extent.
                koma_walk.margin.right = -offset;
                let visible = outer_rect.intersects(cx.peek_walk_turtle(koma_walk));
                #[cfg(feature = "bench")]
                if let Some((_, drawn)) = &mut sample {
                    *drawn += usize::from(visible);
                }
                let drawn_rect = painter.draw_koma(
                    cx,
                    scope,
                    slot,
                    koma_walk,
                    visible.then(|| KomaStyle {
                        highlight_glow: false,
                        colors: painter.slot_colors(slot.focused),
                    }),
                );
                self.koma_rects.push((slot.koma_id.clone(), drawn_rect));
            }
            let trailing = self
                .anim
                .trailing_close_gap
                .as_ref()
                .map_or(0.0, CloseGap::width);
            cx.walk_turtle(Walk::fixed(8.0 + trailing, 0.0));
        }

        self.scroll_bars.end(cx);
        #[cfg(feature = "bench")]
        if let Some((sample, metrics)) = sample.zip(self.draw_metrics.as_mut()) {
            let atlas_epoch = cx.fonts.borrow().rasterizer().borrow().epoch();
            let blank_frames = cx.cx.blank_glyph_frames();
            if metrics.record(
                sample,
                outer_rect,
                &self.koma_rects,
                atlas_epoch,
                blank_frames,
            ) {
                self.draw_metrics = None;
            }
        }

        if let Some(drag) = &self.strip_drag {
            if drag.active {
                if let (Some(ti), Some(sheet)) =
                    (drag.drop_index, self.sheets.get(self.active_sheet))
                {
                    let motion_gap = sheet
                        .komas
                        .iter()
                        .take(ti.saturating_add(1))
                        .map(|slot| self.anim.close_gap_width(&slot.koma_id))
                        .sum::<f64>();
                    let gap_x = sheet.gap_x(ti, self.koma_gap) + motion_gap
                        - self.scroll_bars.get_scroll_pos().x;
                    let bar_rect = Rect {
                        pos: dvec2(
                            outer_rect.pos.x + gap_x - 2.0,
                            outer_rect.pos.y + self.koma_gap,
                        ),
                        size: dvec2(4.0, (outer_rect.size.y - 2.0 * self.koma_gap).max(40.0)),
                    };
                    self.draw_drop_bar.draw_abs(cx, bar_rect);
                }
            }
        }

        DrawStep::done()
    }
}

fn reveal_scroll_x(want_left: f64, want_right: f64, cur_x: f64, view_w: f64) -> Option<f64> {
    let right_aligned = (want_right - view_w).max(0.0);
    let clamped = cur_x.clamp(want_left.min(right_aligned), want_left.max(right_aligned));
    (clamped != cur_x).then_some(clamped)
}

#[cfg(test)]
mod tests {
    use super::reveal_scroll_x;

    #[test]
    fn reveal_scroll_x_fits_standard_koma_and_avoids_jitter_when_wider_than_viewport() {
        // Fits within viewport: scrolls only when clipped on either side.
        assert_eq!(reveal_scroll_x(200.0, 800.0, 300.0, 1000.0), Some(200.0));
        assert_eq!(reveal_scroll_x(800.0, 1400.0, 200.0, 1000.0), Some(400.0));
        assert_eq!(reveal_scroll_x(200.0, 800.0, 100.0, 1000.0), None);

        // Wider than viewport (e.g. 2000px koma in 1000px viewport): stays settled once aligned.
        let left_aligned = reveal_scroll_x(500.0, 2500.0, 0.0, 1000.0).unwrap();
        assert_eq!(left_aligned, 500.0);
        assert_eq!(reveal_scroll_x(500.0, 2500.0, left_aligned, 1000.0), None);

        let right_aligned = reveal_scroll_x(500.0, 2500.0, 2000.0, 1000.0).unwrap();
        assert_eq!(right_aligned, 1500.0);
        assert_eq!(reveal_scroll_x(500.0, 2500.0, right_aligned, 1000.0), None);
    }
}
