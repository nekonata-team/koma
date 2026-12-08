use std::collections::HashSet;

use koma_core::model::{InputMode, KomaId};
use makepad_widgets::makepad_draw::DrawList2d;
use makepad_widgets::*;

use super::{
    KomaPainter, KomaStyle, KomaWidget, SheetStrip, SheetStripAction, DEFAULT_OVERVIEW_SCALE,
    DRAG_THRESHOLD_PX, OVERVIEW_RENDER_EPS,
};

const SHEET_GAP: f64 = 72.0;
const SHEET_LABEL_OFFSET_Y: f64 = 28.0;

const CANVAS_ORIGIN: f64 = 16384.0;
const CANVAS_ROOT_SIZE: f64 = 65536.0;
const MIN_OVERVIEW_SCALE: f64 = 0.25;
const MAX_OVERVIEW_SCALE: f64 = 0.85;
const OVERVIEW_SCALE_STEP: f64 = 0.08;
pub(super) const OVERVIEW_SNAP_T_EPS: f64 = 0.004;

#[derive(Clone, Debug)]
struct OverviewKomaHit {
    sheet_idx: usize,
    koma_id: KomaId,
    world_rect: Rect,
}

#[derive(Clone, Debug)]
struct OverviewDrag {
    koma_id: KomaId,
    origin_sheet: usize,
    start_abs: Vec2d,
    active: bool,
    drop_target: Option<(usize, usize)>,
}

#[derive(Clone, Copy, Debug)]
enum BgKind {
    Sheet(usize),
    Outer,
}

#[derive(Clone, Copy, Debug)]
struct BgPanDrag {
    kind: BgKind,
    start_abs: Vec2d,
    last_abs: Vec2d,
    moved: bool,
}

pub(super) struct OverviewState {
    draw_list: Option<DrawList2d>,
    pub(super) t: f64,
    scale: f64,
    pub(super) cam_scale: f64,
    pub(super) cam_x: f64,
    pub(super) cam_y: f64,
    pub(super) cam_pan_offset: Vec2d,
    last_transform: (f64, f64, f64),
    koma_rects: Vec<OverviewKomaHit>,
    sheet_rects: Vec<(usize, Rect)>,
    hovered_koma: Option<KomaId>,
    drag: Option<OverviewDrag>,
    bg_pan_drag: Option<BgPanDrag>,
}

impl Default for OverviewState {
    fn default() -> Self {
        Self {
            draw_list: None,
            t: 0.0,
            scale: DEFAULT_OVERVIEW_SCALE,
            cam_scale: 1.0,
            cam_x: 0.0,
            cam_y: 0.0,
            cam_pan_offset: dvec2(0.0, 0.0),
            last_transform: (1.0, 0.0, 0.0),
            koma_rects: Vec::new(),
            sheet_rects: Vec::new(),
            hovered_koma: None,
            drag: None,
            bg_pan_drag: None,
        }
    }
}

impl OverviewState {
    pub(super) fn clear_interaction(&mut self) {
        self.hovered_koma = None;
        self.drag = None;
        self.bg_pan_drag = None;
        self.cam_pan_offset = dvec2(0.0, 0.0);
    }

    pub(super) fn remove_koma(&mut self, koma_id: &KomaId) {
        self.koma_rects.retain(|c| &c.koma_id != koma_id);
        if self.hovered_koma.as_ref() == Some(koma_id) {
            self.hovered_koma = None;
        }
    }
}

fn intersect_rect(a: Rect, b: Rect) -> Rect {
    let x1 = a.pos.x.max(b.pos.x);
    let y1 = a.pos.y.max(b.pos.y);
    let x2 = (a.pos.x + a.size.x).min(b.pos.x + b.size.x);
    let y2 = (a.pos.y + a.size.y).min(b.pos.y + b.size.y);
    Rect {
        pos: dvec2(x1, y1),
        size: dvec2((x2 - x1).max(0.0), (y2 - y1).max(0.0)),
    }
}

impl SheetStrip {
    pub fn is_overview_rendered(&self) -> bool {
        self.mode == InputMode::Overview || self.overview.t > OVERVIEW_RENDER_EPS
    }

    pub fn adjust_overview_zoom(&mut self, cx: &mut Cx, delta_step: isize) {
        let next = (self.overview.scale + delta_step as f64 * OVERVIEW_SCALE_STEP)
            .clamp(MIN_OVERVIEW_SCALE, MAX_OVERVIEW_SCALE);
        if (next - self.overview.scale).abs() < 0.001 {
            return;
        }
        self.overview.scale = next;
        self.start_animation(cx);
    }

    pub fn reset_overview_zoom(&mut self, cx: &mut Cx) {
        self.overview.scale = DEFAULT_OVERVIEW_SCALE;
        self.overview.cam_pan_offset = dvec2(0.0, 0.0);
        self.start_animation(cx);
    }

    fn sheet_row_step(viewport_h: f64) -> f64 {
        viewport_h + SHEET_GAP
    }

    pub(super) fn sheet_y_top(sheet_idx: usize, viewport_h: f64) -> f64 {
        sheet_idx as f64 * Self::sheet_row_step(viewport_h)
    }

    fn overview_base_camera(&self, scale: f64) -> Vec2d {
        let vp = self.effective_viewport_size();
        let vis_w = vp.x / scale;
        let vis_h = vp.y / scale;

        let active_sheet = self.sheets.get(self.active_sheet);
        let base_x = match active_sheet {
            Some(sheet) => {
                let row_w = sheet.total_width(self.koma_gap);
                if row_w <= vis_w - 80.0 {
                    row_w * 0.5
                } else if let Some(bi) = sheet.komas.iter().position(|b| b.focused) {
                    let (sx, ex) = sheet.koma_x_span(bi, self.koma_gap);
                    (sx + ex) * 0.5
                } else {
                    row_w * 0.5
                }
            }
            None => vp.x * 0.5,
        };

        let total_h = (self.sheets.len().max(1) as f64) * Self::sheet_row_step(vp.y) - SHEET_GAP;
        let base_y = if total_h <= vis_h - 80.0 {
            total_h * 0.5
        } else {
            Self::sheet_y_top(self.active_sheet, vp.y) + vp.y * 0.5
        };

        dvec2(base_x, base_y)
    }

    fn overview_content_bounds(&self) -> (Vec2d, Vec2d) {
        let vp = self.effective_viewport_size();
        let max_w = self
            .sheets
            .iter()
            .map(|s| s.total_width(self.koma_gap))
            .fold(vp.x, f64::max);
        let total_h = (self.sheets.len().max(1) as f64) * Self::sheet_row_step(vp.y) - SHEET_GAP;
        (dvec2(0.0, 0.0), dvec2(max_w, total_h.max(vp.y)))
    }

    fn clamp_overview_pan(&mut self) {
        let s = self
            .overview
            .scale
            .clamp(MIN_OVERVIEW_SCALE, MAX_OVERVIEW_SCALE);
        let base = self.overview_base_camera(s);
        let (min_b, max_b) = self.overview_content_bounds();
        let cam_x = (base.x + self.overview.cam_pan_offset.x).clamp(min_b.x, max_b.x);
        let cam_y = (base.y + self.overview.cam_pan_offset.y).clamp(min_b.y, max_b.y);
        self.overview.cam_pan_offset = dvec2(cam_x - base.x, cam_y - base.y);
    }

    pub(super) fn zoom_overview_at(&mut self, next_scale: f64, abs: Vec2d) {
        let next_scale = next_scale.clamp(MIN_OVERVIEW_SCALE, MAX_OVERVIEW_SCALE);
        if (next_scale - self.overview.scale).abs() < 1e-5 {
            return;
        }
        let world_before = self.screen_to_world(abs);
        let vp = self.last_viewport;
        let vp_center = vp.pos + vp.size * 0.5;
        self.overview.scale = next_scale;
        let base = self.overview_base_camera(next_scale);
        let cam_x = world_before.x - (abs.x - vp_center.x) / next_scale;
        let cam_y = world_before.y - (abs.y - vp_center.y) / next_scale;
        self.overview.cam_pan_offset = dvec2(cam_x - base.x, cam_y - base.y);
        self.clamp_overview_pan();
        self.overview.cam_scale = self.overview.scale;
        let (_, _, tx_c, ty_c) = self.overview_camera_target();
        self.overview.cam_x = tx_c;
        self.overview.cam_y = ty_c;
    }

    pub(super) fn overview_camera_target(&self) -> (f64, f64, f64, f64) {
        let vp = self.effective_viewport_size();
        if self.mode != InputMode::Overview {
            let scroll_x = self.scroll_bars.get_scroll_pos().x;
            let cx_pos = scroll_x + vp.x * 0.5;
            let cy_pos = Self::sheet_y_top(self.active_sheet, vp.y) + vp.y * 0.5;
            return (0.0, 1.0, cx_pos, cy_pos);
        }

        let s = self
            .overview
            .scale
            .clamp(MIN_OVERVIEW_SCALE, MAX_OVERVIEW_SCALE);
        let base = self.overview_base_camera(s);

        (
            1.0,
            s,
            base.x + self.overview.cam_pan_offset.x,
            base.y + self.overview.cam_pan_offset.y,
        )
    }

    fn screen_to_world(&self, abs: Vec2d) -> Vec2d {
        let (s, tx, ty) = self.overview.last_transform;
        let inv = 1.0 / s.max(0.05);
        dvec2(
            (abs.x - tx) * inv - CANVAS_ORIGIN,
            (abs.y - ty) * inv - CANVAS_ORIGIN,
        )
    }

    fn compute_drop_target(&self, world: Vec2d) -> Option<(usize, usize)> {
        if self.sheets.is_empty() {
            return None;
        }
        let vp = self.effective_viewport_size();
        let step = Self::sheet_row_step(vp.y);
        let sheet_idx = ((world.y + SHEET_GAP * 0.5) / step)
            .floor()
            .clamp(0.0, (self.sheets.len() - 1) as f64) as usize;
        let sheet = &self.sheets[sheet_idx];
        let mut insert_idx = sheet.komas.len();
        for (bi, _) in sheet.komas.iter().enumerate() {
            let (sx, ex) = sheet.koma_x_span(bi, self.koma_gap);
            let mid_x = (sx + ex) * 0.5;
            if world.x < mid_x {
                insert_idx = bi;
                break;
            }
        }
        Some((sheet_idx, insert_idx))
    }

    pub(super) fn draw_overview_canvas(
        &mut self,
        cx: &mut Cx2d,
        scope: &mut Scope,
        walk: Walk,
    ) -> DrawStep {
        let viewport = cx.walk_turtle(walk);
        self.last_viewport = viewport;
        self.draw_overview_bg.draw_abs(cx, viewport);
        self.overview.koma_rects.clear();
        self.overview.sheet_rects.clear();

        if viewport.size.x <= 1.0 || viewport.size.y <= 1.0 {
            return DrawStep::done();
        }
        self.refresh_slot_widths(viewport.size.x);

        if !self.anim.animating && self.mode == InputMode::Overview {
            let (_, ts, tx_c, ty_c) = self.overview_camera_target();
            self.overview.cam_scale = ts;
            self.overview.cam_x = tx_c;
            self.overview.cam_y = ty_c;
        }

        let s = self.overview.cam_scale.max(0.05);
        let tx = viewport.pos.x + viewport.size.x * 0.5 - (self.overview.cam_x + CANVAS_ORIGIN) * s;
        let ty = viewport.pos.y + viewport.size.y * 0.5 - (self.overview.cam_y + CANVAS_ORIGIN) * s;
        self.overview.last_transform = (s, tx, ty);

        let local_clip = Rect {
            pos: dvec2((viewport.pos.x - tx) / s, (viewport.pos.y - ty) / s),
            size: viewport.size / s,
        };
        let visible_world = Rect {
            pos: local_clip.pos - dvec2(CANVAS_ORIGIN, CANVAS_ORIGIN),
            size: local_clip.size,
        };

        let mut draw_list = self
            .overview
            .draw_list
            .take()
            .unwrap_or_else(|| DrawList2d::new(cx));
        draw_list.begin_always(cx);
        cx.begin_unclipped_root_turtle(
            dvec2(CANVAS_ROOT_SIZE, CANVAS_ROOT_SIZE),
            Layout::flow_overlay(),
        );
        cx.push_clip_rect(local_clip);

        let koma_h = (viewport.size.y - 2.0 * self.koma_gap).max(160.0);
        let active_drop = self
            .overview
            .drag
            .as_ref()
            .filter(|d| d.active)
            .and_then(|d| d.drop_target);
        let hovered_id = self.overview.hovered_koma.as_ref();
        let overview_t = self.overview.t;
        let accent = self.draw_drop_bar.color;
        let border = self.overview_border;
        let header = self.overview_header;
        let selected_header = header * 0.8 + accent * 0.2;
        let hover_header = header * 0.9 + accent * 0.1;
        let hover_border = header * 0.5 + accent * 0.5;
        let koma_gap = self.koma_gap;
        let active_sheet = self.active_sheet;
        let mut painter = KomaPainter {
            mode: self.mode,
            theme_colors: self.theme_colors,
            accent_color: accent,
            koma_gap,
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
        let mut visible_web_ids = HashSet::new();

        for (sheet_idx, sheet) in self.sheets.iter().enumerate() {
            let sheet_y = Self::sheet_y_top(sheet_idx, viewport.size.y);
            if sheet_y + viewport.size.y + SHEET_LABEL_OFFSET_Y < visible_world.pos.y
                || sheet_y - SHEET_LABEL_OFFSET_Y > visible_world.pos.y + visible_world.size.y
            {
                continue;
            }

            let is_active_sheet = sheet_idx == active_sheet;
            let row_w = sheet.total_width(koma_gap).max(viewport.size.x);
            let sheet_world_rect = Rect {
                pos: dvec2(0.0, sheet_y),
                size: dvec2(row_w, viewport.size.y),
            };
            self.overview
                .sheet_rects
                .push((sheet_idx, sheet_world_rect));

            let sheet_local_rect = Rect {
                pos: dvec2(CANVAS_ORIGIN, CANVAS_ORIGIN + sheet_y),
                size: dvec2(row_w, viewport.size.y),
            };
            if is_active_sheet && overview_t > 0.05 {
                let frame = Rect {
                    pos: sheet_local_rect.pos - dvec2(4.0, 4.0),
                    size: sheet_local_rect.size + dvec2(8.0, 8.0),
                };
                painter.draw_border.color = accent;
                painter.draw_border.draw_abs(cx, frame);
            }
            self.draw_strip_bg.draw_abs(cx, sheet_local_rect);

            if overview_t > 0.05 {
                let label_pos = dvec2(
                    CANVAS_ORIGIN + 6.0,
                    CANVAS_ORIGIN + sheet_y - SHEET_LABEL_OFFSET_Y,
                );
                let label_text = if is_active_sheet {
                    format!("* {} ({} komas)", sheet.label, sheet.komas.len())
                } else {
                    format!("{} ({} komas)", sheet.label, sheet.komas.len())
                };
                self.draw_sheet_label.draw_walk(
                    cx,
                    Walk::fit().with_abs_pos(label_pos),
                    Align::default(),
                    &label_text,
                );
            }

            for (bi, slot) in sheet.komas.iter().enumerate() {
                let (bx, _) = sheet.koma_x_span(bi, koma_gap);
                if bx + slot.width < visible_world.pos.x
                    || bx > visible_world.pos.x + visible_world.size.x
                {
                    continue;
                }
                let koma_local_rect = Rect {
                    pos: dvec2(CANVAS_ORIGIN + bx, CANVAS_ORIGIN + sheet_y + koma_gap),
                    size: dvec2(slot.width, koma_h),
                };
                let koma_clip = intersect_rect(
                    local_clip,
                    Rect {
                        pos: koma_local_rect.pos - dvec2(5.0, 5.0),
                        size: koma_local_rect.size + dvec2(10.0, 10.0),
                    },
                );
                if koma_clip.size.x > 0.0 && koma_clip.size.y > 0.0 {
                    cx.push_clip_rect(koma_clip);
                    let koma_walk =
                        Walk::fixed(slot.width, koma_h).with_abs_pos(koma_local_rect.pos);
                    let is_hovered = hovered_id == Some(&slot.koma_id);
                    let is_selected = is_active_sheet && slot.focused;
                    let colors = if self.mode != InputMode::Overview {
                        painter.slot_colors(is_selected)
                    } else if is_selected {
                        (accent, selected_header)
                    } else if is_hovered {
                        (hover_border, hover_header)
                    } else {
                        (border, header)
                    };
                    let _ = painter.draw_koma(
                        cx,
                        scope,
                        slot,
                        koma_walk,
                        Some(KomaStyle {
                            highlight_glow: overview_t > 0.05 && (is_selected || is_hovered),
                            colors,
                        }),
                    );
                    if slot.content.is_web() {
                        visible_web_ids.insert(&slot.koma_id);
                    }
                    cx.pop_clip_rect();
                }
                self.overview.koma_rects.push(OverviewKomaHit {
                    sheet_idx,
                    koma_id: slot.koma_id.clone(),
                    world_rect: Rect {
                        pos: dvec2(bx, sheet_y + koma_gap),
                        size: dvec2(slot.width, koma_h),
                    },
                });
            }

            if let Some((td, ti)) = active_drop {
                if td == sheet_idx {
                    let gap_x = sheet.gap_x(ti, koma_gap);
                    let bar_rect = Rect {
                        pos: dvec2(
                            CANVAS_ORIGIN + gap_x - 3.0,
                            CANVAS_ORIGIN + sheet_y + koma_gap - 6.0,
                        ),
                        size: dvec2(6.0, koma_h + 12.0),
                    };
                    self.draw_drop_bar.draw_abs(cx, bar_rect);
                }
            }
        }

        cx.pop_clip_rect();
        cx.end_pass_sized_turtle_no_clip();
        draw_list.end(cx);

        for sheet in &self.sheets {
            for slot in &sheet.komas {
                if slot.content.is_web() && !visible_web_ids.contains(&slot.koma_id) {
                    if let Some(web) = self
                        .koma_widgets
                        .get(&slot.koma_id)
                        .and_then(KomaWidget::web)
                    {
                        web.set_hidden(cx, true);
                    }
                }
            }
        }

        let mut mat = Mat4f::default();
        mat.v[0] = s as f32;
        mat.v[5] = s as f32;
        mat.v[12] = tx as f32;
        mat.v[13] = ty as f32;
        draw_list.set_view_transform(cx, &mat);
        self.overview.draw_list = Some(draw_list);

        DrawStep::done()
    }

    pub(super) fn handle_overview_event(&mut self, cx: &mut Cx, event: &Event) {
        let area_rect = self.draw_overview_bg.area().rect(cx);
        match event {
            Event::MouseMove(me) => {
                if let Some(mut drag) = self.overview.drag.take() {
                    if !drag.active && (me.abs - drag.start_abs).length() > DRAG_THRESHOLD_PX {
                        drag.active = true;
                    }
                    if drag.active {
                        let world = self.screen_to_world(me.abs);
                        drag.drop_target = self.compute_drop_target(world);
                        self.redraw(cx);
                    }
                    self.overview.drag = Some(drag);
                    return;
                }
                if let Some(mut pan) = self.overview.bg_pan_drag.take() {
                    let delta = me.abs - pan.last_abs;
                    if !pan.moved && (me.abs - pan.start_abs).length() > DRAG_THRESHOLD_PX {
                        pan.moved = true;
                    }
                    if pan.moved {
                        let scale = self.overview.cam_scale.max(0.1);
                        self.overview.cam_pan_offset.x -= delta.x / scale;
                        self.overview.cam_pan_offset.y -= delta.y / scale;
                        self.clamp_overview_pan();
                        self.redraw(cx);
                    }
                    pan.last_abs = me.abs;
                    self.overview.bg_pan_drag = Some(pan);
                    return;
                }
                if area_rect.contains(me.abs) {
                    let world = self.screen_to_world(me.abs);
                    let next_hover = self
                        .overview
                        .koma_rects
                        .iter()
                        .find(|c| c.world_rect.contains(world))
                        .map(|c| c.koma_id.clone());
                    if next_hover != self.overview.hovered_koma {
                        self.overview.hovered_koma = next_hover;
                        self.redraw(cx);
                    }
                } else if self.overview.hovered_koma.take().is_some() {
                    self.redraw(cx);
                }
            }
            Event::MouseDown(me) if area_rect.contains(me.abs) => {
                let world = self.screen_to_world(me.abs);
                if me.button.is_secondary() {
                    self.overview.bg_pan_drag = Some(BgPanDrag {
                        kind: BgKind::Outer,
                        start_abs: me.abs,
                        last_abs: me.abs,
                        moved: false,
                    });
                    return;
                }
                if let Some(koma) = self
                    .overview
                    .koma_rects
                    .iter()
                    .find(|c| c.world_rect.contains(world))
                {
                    self.overview.drag = Some(OverviewDrag {
                        koma_id: koma.koma_id.clone(),
                        origin_sheet: koma.sheet_idx,
                        start_abs: me.abs,
                        active: false,
                        drop_target: None,
                    });
                    return;
                }
                let kind = self
                    .overview
                    .sheet_rects
                    .iter()
                    .find(|(_, r)| r.contains(world))
                    .map(|(di, _)| BgKind::Sheet(*di))
                    .unwrap_or(BgKind::Outer);
                self.overview.bg_pan_drag = Some(BgPanDrag {
                    kind,
                    start_abs: me.abs,
                    last_abs: me.abs,
                    moved: false,
                });
            }
            Event::MouseUp(me) => {
                if let Some(drag) = self.overview.drag.take() {
                    if drag.active {
                        if let Some((target_sheet, target_index)) = drag.drop_target {
                            cx.widget_action(
                                self.uid,
                                SheetStripAction::MoveKoma {
                                    koma_id: drag.koma_id,
                                    target_sheet,
                                    target_index,
                                },
                            );
                        }
                        self.redraw(cx);
                        return;
                    }
                    let world = self.screen_to_world(me.abs);
                    if let Some(hit) = self
                        .overview
                        .koma_rects
                        .iter()
                        .find(|c| c.world_rect.contains(world))
                    {
                        cx.widget_action(
                            self.uid,
                            SheetStripAction::EnterOverviewTarget {
                                sheet_idx: hit.sheet_idx,
                                koma_id: Some(hit.koma_id.clone()),
                            },
                        );
                    } else {
                        cx.widget_action(
                            self.uid,
                            SheetStripAction::EnterOverviewTarget {
                                sheet_idx: drag.origin_sheet,
                                koma_id: Some(drag.koma_id),
                            },
                        );
                    }
                    return;
                }
                if let Some(pan) = self.overview.bg_pan_drag.take() {
                    if !pan.moved {
                        match pan.kind {
                            BgKind::Sheet(sheet_idx) => {
                                cx.widget_action(
                                    self.uid,
                                    SheetStripAction::EnterOverviewTarget {
                                        sheet_idx,
                                        koma_id: None,
                                    },
                                );
                            }
                            BgKind::Outer => {
                                cx.widget_action(self.uid, SheetStripAction::ExitOverview);
                            }
                        }
                    }
                }
            }
            Event::Scroll(se) if area_rect.contains(se.abs) => {
                se.handled_x.set(true);
                se.handled_y.set(true);
                if se.modifiers.logo || se.modifiers.control {
                    let next_scale = self.overview.scale * (1.0 - se.scroll.y * 0.002);
                    self.zoom_overview_at(next_scale, se.abs);
                } else {
                    let s = self.overview.cam_scale.max(0.1);
                    self.overview.cam_pan_offset.x += se.scroll.x / s;
                    self.overview.cam_pan_offset.y += se.scroll.y / s;
                    self.clamp_overview_pan();
                }
                self.redraw(cx);
            }
            Event::Pinch(pinch)
                if pinch.phase != PinchPhase::End
                    && pinch.scale.is_finite()
                    && pinch.scale > 0.0 =>
            {
                if let Hit::FingerPinch(hit) = event.hits(cx, self.draw_overview_bg.area()) {
                    self.zoom_overview_at(self.overview.scale * pinch.scale, hit.abs);
                    self.redraw(cx);
                }
            }
            _ => {}
        }
    }
}
