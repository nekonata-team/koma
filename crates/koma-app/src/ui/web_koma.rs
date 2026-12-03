//! Makepad widget presenting a single Web Koma backed by `WebViewRuntime`.

use std::cell::RefCell;
use std::rc::Rc;

use koma_core::model::KomaId;
use makepad_browser_view::{cef_input, ViewOp};
use makepad_widgets::image::DrawImage;
use makepad_widgets::*;

use crate::runtime::web_views::WebViewRuntime;

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    mod.widgets.WebKomaBase = #(WebKoma::register_widget(vm))
    mod.widgets.WebKoma = set_type_default() do mod.widgets.WebKomaBase{
        width: Fill
        height: Fill
        draw_empty +: {
            color: #x101521
        }
        // CEF frame rings already contain premultiplied pixels.
        draw_bg +: {
            pixel: fn() {
                return self.get_color() * self.opacity
            }
        }
    }
}

#[derive(Clone, Debug, Default)]
pub enum WebKomaAction {
    #[default]
    None,
    Focused(KomaId),
}

#[derive(Script, ScriptHook, Widget)]
pub struct WebKoma {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[live]
    draw_bg: DrawImage,
    #[live]
    draw_empty: DrawColor,
    #[redraw]
    #[area]
    #[rust]
    area: Area,
    #[rust]
    shared_runtime: Option<Rc<RefCell<WebViewRuntime>>>,
    #[rust]
    koma_id: Option<KomaId>,
    #[rust]
    initial_url: String,
    #[rust]
    last_click_local: Option<Vec2d>,
    #[rust(1.0)]
    page_zoom: f64,
}

impl WebKoma {
    pub fn bind_shared(
        &mut self,
        runtime: Rc<RefCell<WebViewRuntime>>,
        koma_id: KomaId,
        initial_url: String,
        initial_zoom: f64,
    ) {
        self.shared_runtime = Some(runtime);
        self.koma_id = Some(koma_id);
        self.initial_url = initial_url;
        self.page_zoom = initial_zoom;
    }

    fn with_runtime<R>(&self, f: impl FnOnce(&mut WebViewRuntime) -> R) -> Option<R> {
        self.shared_runtime
            .as_ref()
            .map(|rt| f(&mut rt.borrow_mut()))
    }

    pub fn send_view_op(&self, cx: &mut Cx, op: ViewOp) -> bool {
        self.with_runtime(|rt| {
            let Some(id) = self.koma_id.as_ref().and_then(|id| rt.view_id(id)) else {
                return false;
            };
            rt.views_mut().send(id, op);
            rt.views_mut().service(cx);
            true
        }) == Some(true)
    }

    pub fn page_zoom(&self) -> f64 {
        self.page_zoom
    }

    pub fn set_page_zoom(&mut self, cx: &mut Cx, factor: f64, reset: bool) {
        if reset {
            if !self.send_view_op(cx, ViewOp::ResetZoom) {
                return;
            }
            if factor != 1.0 && !self.send_view_op(cx, ViewOp::PageZoom { factor }) {
                self.page_zoom = 1.0;
                return;
            }
            self.page_zoom = factor;
        } else if self.page_zoom != factor && self.send_view_op(cx, ViewOp::PageZoom { factor }) {
            self.page_zoom = factor;
        }
    }

    pub fn focus(&mut self, cx: &mut Cx) -> bool {
        let ready = self.area.is_valid(cx);
        cx.set_key_focus(self.area);
        self.with_runtime(|rt| rt.focus_koma(cx, self.koma_id.as_ref()));
        self.redraw(cx);
        ready
    }

    pub fn blur(&mut self, cx: &mut Cx) {
        if cx.has_key_focus(self.area) {
            cx.set_key_focus(Area::Empty);
            cx.hide_text_ime();
        }
        self.with_runtime(|rt| {
            if let Some(id) = self.koma_id.as_ref().and_then(|id| rt.view_id(id)) {
                rt.views_mut().send(id, ViewOp::Focus { on: false });
                rt.views_mut().service(cx);
            }
        });
    }

    pub fn has_input_focus(&self, cx: &Cx) -> bool {
        cx.has_key_focus(self.area)
    }
}

/// Computes pixel-1:1 draw size and UV scale so a stale frame during resize is clipped
/// instead of stretched across the new widget bounds.
fn frame_draw_geometry(
    rect_size: Vec2d,
    dpi: f64,
    frame_px: [u32; 2],
    alloc_px: [u32; 2],
) -> (Vec2d, Vec2f) {
    let dpi = dpi.max(1.0);
    let alloc_w = f64::from(alloc_px[0].max(1));
    let alloc_h = f64::from(alloc_px[1].max(1));
    let frame_w_px = f64::from(frame_px[0]);
    let frame_h_px = f64::from(frame_px[1]);
    let draw_w = rect_size.x.min(frame_w_px / dpi).max(0.0);
    let draw_h = rect_size.y.min(frame_h_px / dpi).max(0.0);
    let vis_w_px = (draw_w * dpi).min(frame_w_px);
    let vis_h_px = (draw_h * dpi).min(frame_h_px);
    (
        dvec2(draw_w, draw_h),
        vec2((vis_w_px / alloc_w) as f32, (vis_h_px / alloc_h) as f32),
    )
}

impl Widget for WebKoma {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        if let Event::Shutdown = event {
            return;
        }
        if matches!(event, Event::WindowGeomChange(_)) {
            self.redraw(cx);
        }

        if self
            .with_runtime(|rt| rt.pump_event(cx, event))
            .unwrap_or(false)
        {
            self.redraw(cx);
        }

        let Some(bid) = &self.koma_id else {
            return;
        };
        let Some(view_id) = self.with_runtime(|rt| rt.view_id(bid)).flatten() else {
            return;
        };

        let area = self.area;
        if !area.is_valid(cx) {
            return;
        }
        let rect = area.rect(cx);
        let hit = event.hits_with_capture_overload(cx, area, true);

        match &hit {
            Hit::KeyFocus(_) => {
                self.with_runtime(|rt| rt.focus_koma(cx, Some(bid)));
                self.redraw(cx);
            }
            Hit::KeyFocusLost(kf) => {
                if kf.focus == Area::Empty {
                    cx.hide_text_ime();
                }
                self.with_runtime(|rt| {
                    rt.views_mut().send(view_id, ViewOp::CaptureLost);
                    rt.views_mut().send(view_id, ViewOp::Focus { on: false });
                });
            }
            Hit::FingerDown(e) => {
                self.last_click_local = Some(e.abs - rect.pos);
                cx.set_key_focus(area);
                self.with_runtime(|rt| rt.focus_koma(cx, Some(bid)));
                cx.widget_action(self.uid, WebKomaAction::Focused(bid.clone()));
                self.redraw(cx);
            }
            _ => {}
        }

        match &hit {
            Hit::FingerHoverOut(e) => {
                let at = e.abs - rect.pos;
                self.with_runtime(|rt| {
                    rt.views_mut().send(
                        view_id,
                        ViewOp::MouseMove {
                            x: at.x.round() as i32,
                            y: at.y.round() as i32,
                            modifiers: cef_input::cef_modifiers(e.modifiers, MouseButton::empty()),
                            leave: true,
                        },
                    );
                });
            }
            Hit::FingerUp(e) if e.cancelled => {
                self.with_runtime(|rt| {
                    rt.views_mut().send(view_id, ViewOp::CaptureLost);
                });
            }
            Hit::FingerScroll(scroll) if matches!(event, Event::Scroll(_)) => {
                if let Event::Scroll(ev) = event {
                    let mut s = scroll.clone();
                    if ev.handled_x.replace(true) {
                        s.scroll.x = 0.0;
                    }
                    if ev.handled_y.replace(true) {
                        s.scroll.y = 0.0;
                    }
                    self.with_runtime(|rt| {
                        rt.views_mut()
                            .forward_hit(cx, view_id, &Hit::FingerScroll(s), |abs| {
                                Some(abs - rect.pos)
                            });
                    });
                }
            }
            _ => {
                self.with_runtime(|rt| {
                    rt.views_mut()
                        .forward_hit(cx, view_id, &hit, |abs| Some(abs - rect.pos));
                });
            }
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        self.draw_content(cx, walk, true, None);
        DrawStep::done()
    }
}

impl WebKoma {
    pub(super) fn draw_in_sheet(&mut self, cx: &mut Cx2d, walk: Walk, paint: bool) {
        // A horizontally scrolled-out widget can still receive keyboard input.
        let visible = paint || self.has_input_focus(cx);
        self.draw_content(cx, walk, paint, Some(visible));
    }

    fn draw_content(&mut self, cx: &mut Cx2d, walk: Walk, paint: bool, visible: Option<bool>) {
        let rect = cx.walk_turtle_with_area(&mut self.area, walk);
        let dpi = cx.current_dpi_factor();
        let bid = self.koma_id.as_ref();

        let shown = bid.and_then(|bid| {
            self.with_runtime(|rt| {
                if rect.size.x > 0.0 && rect.size.y > 0.0 {
                    rt.ensure_koma(
                        cx,
                        bid,
                        &self.initial_url,
                        visible.unwrap_or(true),
                        rect.size,
                        dpi,
                    );
                    rt.set_koma_size(cx, bid, rect.size, dpi);
                    if let Some(visible) = visible {
                        rt.set_koma_hidden(cx, bid, !visible);
                    }
                }
                if paint {
                    rt.koma_frame(bid)
                } else {
                    None
                }
            })
            .flatten()
        });

        if paint {
            self.draw_empty.draw_abs(cx, rect);
        }
        match shown {
            Some(frame) if frame.info.width > 0 && frame.info.height > 0 => {
                let (draw_size, image_scale) = frame_draw_geometry(
                    rect.size,
                    dpi,
                    [frame.info.width, frame.info.height],
                    frame.alloc,
                );
                if draw_size.x > 0.0 && draw_size.y > 0.0 {
                    self.draw_bg.image_scale = image_scale;
                    self.draw_bg.draw_vars.set_texture(0, &frame.texture);
                    self.draw_bg.opacity = 1.0;
                    self.draw_bg.draw_abs(
                        cx,
                        Rect {
                            pos: rect.pos,
                            size: draw_size,
                        },
                    );
                }
            }
            _ if paint => {
                self.draw_bg.image_scale = vec2(1.0, 1.0);
                self.draw_bg.draw_vars.empty_texture(0);
                self.draw_bg.opacity = 0.0;
            }
            _ => {}
        }
        if self.has_input_focus(cx) {
            let ime_caret =
                bid.and_then(|bid| self.with_runtime(|rt| rt.koma_ime_caret(bid)).flatten());
            let raw_pos = match ime_caret {
                Some((x, y, _w, h)) => dvec2(x as f64, (y + h.max(16)) as f64),
                None => self.last_click_local.unwrap_or_else(|| dvec2(16.0, 24.0)),
            };
            let pos = dvec2(
                raw_pos.x.clamp(0.0, rect.size.x.max(1.0)),
                raw_pos.y.clamp(0.0, rect.size.y.max(1.0)),
            );
            cx.show_text_ime(self.area, pos);
        }
        cx.add_nav_stop(self.area, NavRole::TextInput, Inset::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_draw_geometry_clips_instead_of_stretching_on_resize() {
        // Exact match: 400x300 pt @ 2x = 800x600 px inside 1024x768 ring texture.
        let (size, scale) = frame_draw_geometry(dvec2(400.0, 300.0), 2.0, [800, 600], [1024, 768]);
        assert_eq!(size, dvec2(400.0, 300.0));
        assert!((scale.x - 800.0 / 1024.0).abs() < 1e-6);
        assert!((scale.y - 600.0 / 768.0).abs() < 1e-6);

        // Widget grew wider before new frame arrived: keep frame's own 400pt width.
        let (size, scale) = frame_draw_geometry(dvec2(520.0, 300.0), 2.0, [800, 600], [1024, 768]);
        assert_eq!(size, dvec2(400.0, 300.0));
        assert!((scale.x - 800.0 / 1024.0).abs() < 1e-6);
        assert!((scale.y - 600.0 / 768.0).abs() < 1e-6);

        // Widget shrank narrower before new frame arrived: clip to 250pt (500px).
        let (size, scale) = frame_draw_geometry(dvec2(250.0, 200.0), 2.0, [800, 600], [1024, 768]);
        assert_eq!(size, dvec2(250.0, 200.0));
        assert!((scale.x - 500.0 / 1024.0).abs() < 1e-6);
        assert!((scale.y - 400.0 / 768.0).abs() < 1e-6);
    }
}
