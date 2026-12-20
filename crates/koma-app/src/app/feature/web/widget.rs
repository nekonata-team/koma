//! Makepad widget presenting a single Web Koma backed by `WebViewRuntime`.

use std::cell::RefCell;
use std::rc::Rc;

use koma_core::model::KomaId;
use makepad_browser_view::{cef_input, protocol::ContextMenuItem, ViewOp};
use makepad_widgets::image::DrawImage;
use makepad_widgets::radial_menu::{RadialAction, RadialMenu, RadialNode};
use makepad_widgets::tooltip::{Tooltip, TooltipAnchor, TooltipPosition};
use makepad_widgets::*;

use super::views::WebViewRuntime;

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    mod.widgets.WebKomaBase = #(WebKoma::register_widget(vm))
    mod.widgets.WebKoma = set_type_default() do mod.widgets.WebKomaBase{
        width: Fill
        height: Fill
        radial_menu: mod.widgets.RadialMenu{
            width: Fit
            height: Fit
            trigger: RadialTrigger.Manual
            look: RadialLook.Frosted
        }
        tooltip: mod.widgets.Tooltip{
            content +: {
                padding: Inset{left: 6 right: 6 top: 3 bottom: 3}
                draw_bg +: {
                    color: #x181e29
                    border_color: #x303848
                    border_size: 0.5
                    radius: 3.0
                }
                tooltip_label +: {
                    width: Fit
                    draw_text +: {
                        color: #xe6edf3
                        text_style: theme.font_regular{font_size: 9.0}
                    }
                }
            }
        }
        draw_empty +: {
            color: #x101521
        }
        draw_loading_bar +: {
            color: theme.color_primary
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
    Command(KomaId, KomaMenuCommand),
}

/// Koma-level actions offered by the radial menu's `Koma` group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KomaMenuCommand {
    Close,
    Duplicate,
    CopyUrl,
}

impl KomaMenuCommand {
    const ALL: [(Self, &'static str, &'static str); 3] = [
        (Self::Close, "koma:close", "Close"),
        (Self::Duplicate, "koma:duplicate", "Duplicate"),
        (Self::CopyUrl, "koma:copy_url", "Copy URL"),
    ];

    fn from_key(key: &str) -> Option<Self> {
        let leaf = key.rsplit('/').next()?;
        Self::ALL
            .iter()
            .find(|(_, k, _)| *k == leaf)
            .map(|(c, ..)| *c)
    }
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
    #[live]
    draw_loading_bar: DrawColor,
    #[live]
    radial_menu: RadialMenu,
    #[live]
    tooltip: Tooltip,
    #[redraw]
    #[area]
    #[rust]
    area: Area,
    #[rust]
    shared_runtime: Option<Rc<RefCell<WebViewRuntime>>>,
    #[rust]
    koma_id: Option<KomaId>,
    #[rust]
    url: String,
    #[rust]
    active_drag_source: bool,
    #[rust]
    drag_allowed_ops: u32,
    #[rust]
    last_drag_pos: Option<Vec2d>,
    #[rust]
    last_pointer_abs: Option<Vec2d>,
    #[rust]
    last_tooltip_text: String,
    #[rust]
    last_click_local: Option<Vec2d>,
    #[rust(1.0)]
    page_zoom: f64,
    #[rust]
    context_menu_request_id: Option<u64>,
}

impl WebKoma {
    pub fn bind_shared(
        &mut self,
        runtime: Rc<RefCell<WebViewRuntime>>,
        koma_id: KomaId,
        url: String,
        initial_zoom: f64,
    ) {
        self.shared_runtime = Some(runtime);
        self.koma_id = Some(koma_id);
        self.url = url;
        self.page_zoom = initial_zoom;
    }

    fn with_runtime<R>(&self, f: impl FnOnce(&mut WebViewRuntime) -> R) -> Option<R> {
        self.shared_runtime
            .as_ref()
            .map(|rt| f(&mut rt.borrow_mut()))
    }

    fn send_view_op(&self, cx: &mut Cx, op: ViewOp) -> bool {
        self.with_runtime(|rt| {
            let Some(id) = self.koma_id.as_ref().and_then(|id| rt.view_id(id)) else {
                return false;
            };
            rt.send_view_op(cx, id, op);
            true
        }) == Some(true)
    }

    pub fn ensure_started(&self, cx: &mut Cx, size: Vec2d) {
        if let Some(bid) = self.koma_id.as_ref() {
            self.with_runtime(|rt| {
                rt.ensure_koma(cx, bid, &self.url, false, size, 2.0);
            });
        }
    }

    pub fn set_hidden(&self, cx: &mut Cx, hidden: bool) {
        if let Some(bid) = self.koma_id.as_ref() {
            self.with_runtime(|rt| rt.set_koma_hidden(cx, bid, hidden));
        }
    }

    pub fn current_url(&self) -> Option<String> {
        let bid = self.koma_id.as_ref()?;
        self.with_runtime(|rt| rt.koma_url_title(bid).map(|(u, _)| u))
            .flatten()
            .filter(|u| !u.is_empty())
    }

    pub fn begin_pinch(&self, cx: &mut Cx, local: Vec2d) -> bool {
        self.send_view_op(
            cx,
            ViewOp::BeginVisualPinch {
                x: local.x,
                y: local.y,
            },
        )
    }

    pub fn update_pinch(&self, cx: &mut Cx, scale: f64) -> bool {
        self.send_view_op(cx, ViewOp::UpdateVisualPinch { scale })
    }

    pub fn end_pinch(&self, cx: &mut Cx) -> bool {
        self.send_view_op(cx, ViewOp::EndVisualPinch)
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

    fn dismiss_context_menu(&mut self, cx: &mut Cx) {
        self.radial_menu.close(cx);
        if let Some(request_id) = self.context_menu_request_id.take() {
            self.with_runtime(|rt| {
                if let Some(id) = self.koma_id.as_ref().and_then(|id| rt.view_id(id)) {
                    rt.resolve_context_menu(cx, id, request_id, None);
                }
            });
        }
    }

    pub fn blur(&mut self, cx: &mut Cx) {
        let had_menu = self.radial_menu.is_open();
        self.dismiss_context_menu(cx);
        let had_focus = cx.has_key_focus(self.area) || had_menu;
        if had_focus {
            cx.set_key_focus(Area::Empty);
            cx.hide_text_ime();
        }
        if let Some(bid) = self.koma_id.as_ref() {
            self.with_runtime(|rt| rt.blur_koma(cx, bid, had_focus));
        }
    }

    pub fn has_input_focus(&self, cx: &Cx) -> bool {
        cx.has_key_focus(self.area) || self.radial_menu.is_open()
    }
}

fn radial_leaf(item: &ContextMenuItem, label_override: Option<&str>) -> RadialNode {
    RadialNode::new(
        &format!("cmd:{}", item.command_id),
        label_override.unwrap_or(&item.label),
    )
    .enabled(item.enabled)
}

fn build_radial_menu_items(items: &[ContextMenuItem]) -> Vec<RadialNode> {
    let mut primary = Vec::new();
    let mut link_nodes = Vec::new();
    let mut image_nodes = Vec::new();
    let mut more_nodes = Vec::new();

    for item in items {
        if item.is_separator || !item.enabled {
            continue;
        }
        match item.label.as_str() {
            "Open Link in New Koma" => link_nodes.push(radial_leaf(item, Some("New Koma"))),
            "Copy Link Address" => link_nodes.push(radial_leaf(item, Some("Copy URL"))),
            "Open Image in New Koma" => image_nodes.push(radial_leaf(item, Some("New Koma"))),
            "Save Image As..." => image_nodes.push(radial_leaf(item, Some("Save As..."))),
            "Copy Image Address" => image_nodes.push(radial_leaf(item, Some("Copy URL"))),
            "Back" | "Forward" | "Reload" | "Cut" | "Copy" | "Paste" => {
                primary.push(radial_leaf(item, None));
            }
            "View Page Source" => more_nodes.push(radial_leaf(item, Some("Source"))),
            _ => match item.command_id {
                100 | 101 | 102 | 112 | 113 | 114 => primary.push(radial_leaf(item, None)),
                132 => more_nodes.push(radial_leaf(item, Some("Source"))),
                _ => more_nodes.push(radial_leaf(item, None)),
            },
        }
    }

    if !link_nodes.is_empty() {
        primary.push(RadialNode::new("group:link", "Link").children(link_nodes));
    }
    if !image_nodes.is_empty() {
        primary.push(RadialNode::new("group:image", "Image").children(image_nodes));
    }
    if more_nodes.len() == 1 && primary.len() < 7 {
        primary.extend(more_nodes);
    } else if !more_nodes.is_empty() {
        primary.push(RadialNode::new("group:more", "More").children(more_nodes));
    }
    primary.push(
        RadialNode::new("group:koma", "Koma").children(
            KomaMenuCommand::ALL
                .iter()
                .map(|(_, key, label)| RadialNode::new(key, label))
                .collect(),
        ),
    );
    primary
}

fn parse_radial_command_id(key: &str) -> Option<i32> {
    key.rsplit('/').next()?.strip_prefix("cmd:")?.parse().ok()
}

const LOADING_BAR_HEIGHT: f64 = 3.0;
const LOADING_BAR_MIN_PROGRESS: f64 = 0.08;

fn loading_bar_rect(rect: Rect, progress: f64) -> Option<Rect> {
    if rect.size.x <= 0.0 || rect.size.y <= 0.0 {
        return None;
    }
    let ratio = if progress.is_finite() {
        progress.clamp(LOADING_BAR_MIN_PROGRESS, 1.0)
    } else {
        LOADING_BAR_MIN_PROGRESS
    };
    Some(Rect {
        pos: rect.pos,
        size: dvec2(rect.size.x * ratio, LOADING_BAR_HEIGHT.min(rect.size.y)),
    })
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
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if let Event::Shutdown = event {
            return;
        }
        if matches!(event, Event::WindowGeomChange(_)) {
            self.redraw(cx);
        }

        let Some(bid) = self.koma_id.clone() else {
            return;
        };
        let Some(view_id) = self.with_runtime(|rt| rt.view_id(&bid)).flatten() else {
            return;
        };

        self.tooltip.handle_event(cx, event, scope);

        if let Some(drag) = self
            .with_runtime(|rt| rt.take_start_drags(view_id).pop())
            .flatten()
        {
            self.active_drag_source = true;
            self.drag_allowed_ops = drag.allowed_ops;
            self.last_drag_pos = Some(dvec2(f64::from(drag.x), f64::from(drag.y)));
            let label = drag.text.or(drag.url).unwrap_or_default();
            cx.start_dragging(vec![DragItem::String {
                value: label,
                internal_id: Some(LiveId(view_id.0)),
            }]);
        }

        if let Some(new_menu) = self
            .with_runtime(|rt| rt.take_context_menus(view_id).pop())
            .flatten()
        {
            if let Some(prev_id) = self.context_menu_request_id.replace(new_menu.request_id) {
                self.with_runtime(|rt| rt.resolve_context_menu(cx, view_id, prev_id, None));
            }
            let items = build_radial_menu_items(&new_menu.items);
            let at = self.area.rect(cx).pos + dvec2(f64::from(new_menu.x), f64::from(new_menu.y));
            self.radial_menu.set_items(cx, items);
            self.radial_menu.open_at(cx, at);
            self.redraw(cx);
        }

        let menu_uid = self.radial_menu.widget_uid();
        let actions = cx.capture_actions(|cx| {
            self.radial_menu
                .handle_event(cx, event, &mut Scope::empty());
        });

        if let Some(request_id) = self.context_menu_request_id {
            if let Some(action) = actions.find_widget_action(menu_uid) {
                match action.cast::<RadialAction>() {
                    RadialAction::Picked(pick) => {
                        self.context_menu_request_id = None;
                        let cmd = parse_radial_command_id(&pick.key);
                        // Resolve CEF first: a Koma command such as Close destroys this widget.
                        self.with_runtime(|rt| {
                            rt.resolve_context_menu(cx, view_id, request_id, cmd);
                        });
                        if let Some(command) = KomaMenuCommand::from_key(&pick.key) {
                            cx.widget_action(self.uid, WebKomaAction::Command(bid, command));
                        }
                        return;
                    }
                    RadialAction::Cancelled => {
                        self.context_menu_request_id = None;
                        self.with_runtime(|rt| {
                            rt.resolve_context_menu(cx, view_id, request_id, None);
                        });
                        // KeyFocusLost was skipped while the menu held focus, so blur CEF when
                        // cancellation came from focus moving elsewhere or the window deactivating.
                        let lost_focus = match event {
                            Event::KeyFocus(kf) if kf.focus != self.area => {
                                if kf.focus == Area::Empty {
                                    cx.hide_text_ime();
                                }
                                true
                            }
                            Event::WindowLostFocus(_) | Event::Pause | Event::Background => true,
                            _ => false,
                        };
                        if lost_focus {
                            self.with_runtime(|rt| {
                                rt.queue_view_op(view_id, ViewOp::CaptureLost);
                                rt.queue_view_op(view_id, ViewOp::Focus { on: false });
                            });
                        }
                        return;
                    }
                    _ => {}
                }
            }
            if self.radial_menu.is_open()
                && matches!(
                    event,
                    Event::MouseDown(_)
                        | Event::MouseUp(_)
                        | Event::MouseMove(_)
                        | Event::Scroll(_)
                        | Event::KeyDown(_)
                )
            {
                return;
            }
        }

        let area = self.area;
        if !area.is_valid(cx) {
            return;
        }
        let rect = area.rect(cx);
        if self.handle_drag_event(cx, event, area, rect, view_id) {
            return;
        }
        let hit = event.hits_with_capture_overload(cx, area, true);

        match &hit {
            Hit::KeyFocus(_) => {
                self.with_runtime(|rt| rt.focus_koma(cx, Some(&bid)));
                self.redraw(cx);
            }
            Hit::KeyFocusLost(kf)
                if self.context_menu_request_id.is_none() && !self.radial_menu.is_open() =>
            {
                if kf.focus == Area::Empty {
                    cx.hide_text_ime();
                }
                self.with_runtime(|rt| {
                    rt.queue_view_op(view_id, ViewOp::CaptureLost);
                    rt.queue_view_op(view_id, ViewOp::Focus { on: false });
                });
            }
            Hit::FingerDown(e) => {
                self.last_click_local = Some(e.abs - rect.pos);
                cx.set_key_focus(area);
                self.with_runtime(|rt| rt.focus_koma(cx, Some(&bid)));
                cx.widget_action(self.uid, WebKomaAction::Focused(bid));
                self.redraw(cx);
            }
            _ => {}
        }

        match &hit {
            Hit::FingerHoverIn(e) | Hit::FingerHoverOver(e) => {
                self.last_pointer_abs = Some(e.abs);
                if !self.active_drag_source {
                    self.with_runtime(|rt| {
                        rt.forward_hit(cx, view_id, &hit, |abs| Some(abs - rect.pos));
                    });
                }
            }
            Hit::FingerHoverOut(e) => {
                self.last_pointer_abs = None;
                self.tooltip.hide(cx);
                self.last_tooltip_text.clear();
                if matches!(event, Event::MouseMove(e) if e.handled.get().is_empty()) {
                    cx.set_cursor(MouseCursor::Default);
                }
                let at = e.abs - rect.pos;
                self.with_runtime(|rt| {
                    rt.queue_view_op(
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
                    rt.queue_view_op(view_id, ViewOp::CaptureLost);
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
                        rt.forward_hit(cx, view_id, &Hit::FingerScroll(s), |abs| {
                            Some(abs - rect.pos)
                        });
                    });
                }
            }
            _ => {
                if !self.active_drag_source {
                    self.with_runtime(|rt| {
                        rt.forward_hit(cx, view_id, &hit, |abs| Some(abs - rect.pos));
                    });
                }
                if cx.fingers.is_area_hovered(area)
                    && !matches!(event, Event::MouseMove(_))
                    && !self.radial_menu.is_open()
                    && self.context_menu_request_id.is_none()
                {
                    if let Some((cursor, tip)) =
                        self.with_runtime(|rt| (rt.view_cursor(view_id), rt.view_tooltip(view_id)))
                    {
                        if cx.mouse_cursor() != cursor {
                            cx.set_cursor(cursor);
                        }
                        if tip != self.last_tooltip_text {
                            self.last_tooltip_text = tip;
                            if self.last_tooltip_text.is_empty() {
                                self.tooltip.hide(cx);
                            } else {
                                self.tooltip.set_text(cx, &self.last_tooltip_text);
                                let pos = self.last_pointer_abs.unwrap_or(rect.pos);
                                self.tooltip.show_anchored(
                                    cx,
                                    TooltipAnchor {
                                        rect: Rect {
                                            pos,
                                            size: dvec2(1.0, 18.0),
                                        },
                                        side: TooltipPosition::Bottom,
                                        gap: 4.0,
                                        natural_width: None,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        self.draw_content(cx, walk, true, None);
        DrawStep::done()
    }
}

impl WebKoma {
    fn drag_op_to_response(op: u32) -> DragResponse {
        if op & 1 != 0 {
            DragResponse::Copy
        } else if op & 16 != 0 {
            DragResponse::Move
        } else if op & 2 != 0 {
            DragResponse::Link
        } else {
            DragResponse::None
        }
    }

    fn handle_drag_event(
        &mut self,
        cx: &mut Cx,
        event: &Event,
        area: Area,
        rect: Rect,
        view_id: makepad_browser_view::ViewId,
    ) -> bool {
        if matches!(event, Event::DragEnd) {
            if self.active_drag_source {
                self.active_drag_source = false;
                let (x, y) = self
                    .last_drag_pos
                    .take()
                    .map_or((0, 0), |p| (p.x.round() as i32, p.y.round() as i32));
                let op = self
                    .with_runtime(|rt| rt.view_drag_operation(view_id))
                    .unwrap_or(0);
                self.with_runtime(|rt| {
                    rt.queue_view_op(view_id, ViewOp::DragSourceEnded { x, y, op });
                });
            }
            return false;
        }

        match event.drag_hits(cx, area) {
            DragHit::Drag(e) => {
                let at = e.abs - rect.pos;
                let x = at.x.round() as i32;
                let y = at.y.round() as i32;
                let modifiers = cef_input::cef_modifiers(e.modifiers, MouseButton::empty());
                match e.state {
                    DragState::In => {
                        let from_page = e.items.iter().any(|item| {
                            matches!(
                                item,
                                DragItem::String { internal_id: Some(id), .. }
                                    if *id == LiveId(view_id.0)
                            )
                        });
                        let mut files = Vec::new();
                        let mut text = None;
                        let mut url = None;
                        if !from_page {
                            for item in e.items.iter() {
                                match item {
                                    DragItem::FilePath { path, .. } => files.push(path.clone()),
                                    DragItem::String { value, .. } => {
                                        if value.starts_with("http://")
                                            || value.starts_with("https://")
                                        {
                                            url.get_or_insert_with(|| value.clone());
                                        } else {
                                            text.get_or_insert_with(|| value.clone());
                                        }
                                    }
                                    DragItem::VirtualFile(_) => {}
                                }
                            }
                        }
                        let allowed_ops = if from_page {
                            self.drag_allowed_ops
                        } else {
                            u32::MAX
                        };
                        self.last_drag_pos = Some(at);
                        self.with_runtime(|rt| {
                            rt.queue_view_op(
                                view_id,
                                ViewOp::DragEnter {
                                    x,
                                    y,
                                    modifiers,
                                    allowed_ops,
                                    files,
                                    text,
                                    url,
                                    from_page,
                                },
                            );
                        });
                        if let Ok(mut lock) = e.response.lock() {
                            *lock = DragResponse::Copy;
                        }
                    }
                    DragState::Over => {
                        let allowed_ops = if self.active_drag_source {
                            self.drag_allowed_ops
                        } else {
                            u32::MAX
                        };
                        self.last_drag_pos = Some(at);
                        self.with_runtime(|rt| {
                            rt.queue_view_op(
                                view_id,
                                ViewOp::DragOver {
                                    x,
                                    y,
                                    modifiers,
                                    allowed_ops,
                                },
                            );
                        });
                        let op = self
                            .with_runtime(|rt| rt.view_drag_operation(view_id))
                            .unwrap_or(0);
                        let resp = Self::drag_op_to_response(op);
                        if let Ok(mut lock) = e.response.lock() {
                            *lock = if resp == DragResponse::None && !self.active_drag_source {
                                DragResponse::Copy
                            } else {
                                resp
                            };
                        }
                    }
                    DragState::Out => {
                        self.with_runtime(|rt| {
                            rt.queue_view_op(view_id, ViewOp::DragLeave);
                        });
                    }
                }
                true
            }
            DragHit::Drop(e) => {
                let at = e.abs - rect.pos;
                let x = at.x.round() as i32;
                let y = at.y.round() as i32;
                let modifiers = cef_input::cef_modifiers(e.modifiers, MouseButton::empty());
                self.last_drag_pos = Some(at);
                self.with_runtime(|rt| {
                    rt.queue_view_op(view_id, ViewOp::DragDrop { x, y, modifiers });
                });
                true
            }
            DragHit::DragEnd | DragHit::NoHit => false,
        }
    }

    pub(crate) fn draw_in_sheet(&mut self, cx: &mut Cx2d, walk: Walk, paint: bool) {
        // A horizontally scrolled-out widget can still receive keyboard input.
        let visible = paint || self.has_input_focus(cx);
        self.draw_content(cx, walk, paint, Some(visible));
    }

    fn draw_content(&mut self, cx: &mut Cx2d, walk: Walk, paint: bool, visible: Option<bool>) {
        let rect = cx.walk_turtle_with_area(&mut self.area, walk);
        let dpi = cx.current_dpi_factor();
        let bid = self.koma_id.as_ref();

        let (shown, loading_progress) = bid
            .and_then(|bid| {
                self.with_runtime(|rt| {
                    if rect.size.x > 0.0 && rect.size.y > 0.0 {
                        rt.ensure_koma(cx, bid, &self.url, visible.unwrap_or(true), rect.size, dpi);
                        rt.set_koma_size(cx, bid, rect.size, dpi);
                        if let Some(visible) = visible {
                            rt.set_koma_hidden(cx, bid, !visible);
                        }
                    }
                    if paint {
                        (rt.koma_frame(bid), rt.koma_loading_progress(bid))
                    } else {
                        (None, None)
                    }
                })
            })
            .unwrap_or((None, None));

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
        if cx.has_key_focus(self.area) {
            let ime_caret =
                bid.and_then(|bid| self.with_runtime(|rt| rt.koma_ime_caret(bid)).flatten());
            let raw_pos = match ime_caret {
                Some((x, y, _w, h)) => dvec2(f64::from(x), f64::from(y + h.max(16))),
                None => self.last_click_local.unwrap_or_else(|| dvec2(16.0, 24.0)),
            };
            let pos = dvec2(
                raw_pos.x.clamp(0.0, rect.size.x.max(1.0)),
                raw_pos.y.clamp(0.0, rect.size.y.max(1.0)),
            );
            cx.show_text_ime(self.area, pos);
        }
        cx.add_nav_stop(self.area, NavRole::TextInput, Inset::default());

        if paint {
            if let Some(bar_rect) = loading_progress.and_then(|p| loading_bar_rect(rect, p)) {
                self.draw_loading_bar.draw_abs(cx, bar_rect);
            }
            let _ = self.tooltip.draw_walk(cx, &mut Scope::empty(), Walk::fit());
            let _ = self
                .radial_menu
                .draw_walk(cx, &mut Scope::empty(), Walk::fit());
        }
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

    #[test]
    fn build_radial_menu_groups_link_image_and_more_items() {
        let item = |command_id, label: &str, enabled| ContextMenuItem {
            command_id,
            label: label.to_string(),
            enabled,
            is_separator: false,
        };
        let nodes = build_radial_menu_items(&[
            item(26500, "Open Link in New Koma", true),
            item(26501, "Copy Link Address", true),
            item(100, "Back", false),
            item(102, "Reload", true),
            item(132, "View Page Source", true),
        ]);
        let keys: Vec<&str> = nodes.iter().map(|n| n.key.as_str()).collect();
        assert_eq!(keys, vec!["cmd:102", "group:link", "cmd:132", "group:koma"]);
        assert_eq!(
            KomaMenuCommand::from_key("group:koma/koma:close"),
            Some(KomaMenuCommand::Close)
        );
        assert_eq!(KomaMenuCommand::from_key("cmd:102"), None);
        assert_eq!(parse_radial_command_id("group:link/cmd:26500"), Some(26500));
        assert_eq!(parse_radial_command_id("cmd:102"), Some(102));
        assert_eq!(parse_radial_command_id("group:link"), None);
    }

    #[test]
    fn loading_bar_rect_clamps_progress_and_skips_empty_bounds() {
        assert_eq!(
            loading_bar_rect(
                Rect {
                    pos: dvec2(10.0, 20.0),
                    size: dvec2(0.0, 100.0)
                },
                0.5
            ),
            None
        );
        assert_eq!(
            loading_bar_rect(
                Rect {
                    pos: dvec2(10.0, 20.0),
                    size: dvec2(200.0, 100.0)
                },
                0.0
            ),
            Some(Rect {
                pos: dvec2(10.0, 20.0),
                size: dvec2(16.0, 3.0)
            })
        );
        assert_eq!(
            loading_bar_rect(
                Rect {
                    pos: dvec2(10.0, 20.0),
                    size: dvec2(200.0, 100.0)
                },
                0.5
            ),
            Some(Rect {
                pos: dvec2(10.0, 20.0),
                size: dvec2(100.0, 3.0)
            })
        );
        assert_eq!(
            loading_bar_rect(
                Rect {
                    pos: dvec2(10.0, 20.0),
                    size: dvec2(200.0, 2.0)
                },
                1.5
            ),
            Some(Rect {
                pos: dvec2(10.0, 20.0),
                size: dvec2(200.0, 2.0)
            })
        );
    }
}
