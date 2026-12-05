//! CEF `BrowserViews` runtime controller shared across Sheets, Komas, and IPC requests.

use std::collections::HashMap;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use koma_core::model::KomaId;
use koma_ipc::protocol::{IpcPayload, IpcResponse, WebKomaData, WebScriptTargetData};
use makepad_browser_view::{
    AuthRequestEvent, BrowserViews, DownloadRequestEvent, DownloadUpdateEvent, FileDialogEvent,
    JsDialogEvent, RingShown, SitePermissionEvent, ViewId, ViewOp,
};
use makepad_widgets::*;

use super::web_notifications::{NotificationBridge, WebNotification};

mod devtools;
mod js_bridge;

pub use js_bridge::{
    build_koma_api_inject_expr, build_koma_click_expr, build_koma_fill_expr, build_koma_press_expr,
    build_koma_read_expr, build_koma_scroll_expr, build_koma_snapshot_expr, build_koma_text_expr,
    build_web_navigation_inject_expr, KomaApiEvent, WebNavEvent,
};
use js_bridge::{
    generate_bridge_token, parse_action_response, parse_koma_api_console_line, parse_read_response,
    parse_snapshot_response, parse_text_response, parse_web_nav_console_line,
};

const SCRIPT_TARGET_WAIT: Duration = Duration::from_secs(8);
const LOAD_WAIT: Duration = Duration::from_secs(8);

enum PendingEval {
    Raw {
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    },
    Snapshot {
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    },
    Read {
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    },
    Text {
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    },
    Action {
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    },
}

impl PendingEval {
    fn koma_id(&self) -> &KomaId {
        match self {
            Self::Raw { koma_id, .. }
            | Self::Snapshot { koma_id, .. }
            | Self::Read { koma_id, .. }
            | Self::Text { koma_id, .. }
            | Self::Action { koma_id, .. } => koma_id,
        }
    }

    fn fail(self, msg: impl Into<String>) {
        let reply = match self {
            Self::Raw { reply, .. }
            | Self::Snapshot { reply, .. }
            | Self::Read { reply, .. }
            | Self::Text { reply, .. }
            | Self::Action { reply, .. } => reply,
        };
        let _ = reply.send(IpcResponse::err(msg));
    }
}

pub fn should_record_url_change(last: Option<&str>, next: &str) -> bool {
    !next.is_empty() && next != "about:blank" && last != Some(next)
}

struct PendingScriptTarget {
    koma_id: KomaId,
    started: Instant,
    reply: mpsc::SyncSender<IpcResponse>,
}

struct PendingLoad {
    koma_id: KomaId,
    start_epoch: u64,
    seen_loading: bool,
    started: Instant,
    fallback_url: Option<String>,
    is_reload: bool,
    reply: mpsc::SyncSender<IpcResponse>,
}

fn load_wait_step(seen_loading: &mut bool, start_epoch: u64, loading: bool, epoch: u64) -> bool {
    if loading {
        *seen_loading = true;
        return false;
    }
    *seen_loading || epoch > start_epoch
}

#[derive(Default)]
struct KomaViewState {
    size: Option<(Vec2d, f64)>,
    hidden: Option<bool>,
    koma_api_enabled: bool,
    koma_api_injected_url: Option<String>,
    adopted_popup: bool,
    load_scripts_epoch: Option<u64>,
    last_observed_url: Option<String>,
    #[cfg(feature = "bench")]
    bench_frame: Option<(u64, u64, Instant)>,
    #[cfg(feature = "bench")]
    bench_resize: Option<(u64, Instant, u32)>,
}

#[derive(Default)]
pub struct PendingWebEvents {
    pub popups: Vec<String>,
    pub popup_views: Vec<(ViewId, String)>,
    pub external_urls: Vec<String>,
    pub file_dialogs: Vec<(ViewId, FileDialogEvent)>,
    pub download_requests: Vec<(ViewId, DownloadRequestEvent)>,
    pub download_updates: Vec<DownloadUpdateEvent>,
    pub js_dialogs: Vec<(ViewId, JsDialogEvent)>,
    pub auth_requests: Vec<(ViewId, AuthRequestEvent)>,
    pub permission_requests: Vec<(ViewId, SitePermissionEvent)>,
    pub closed_komas: Vec<KomaId>,
    pub koma_api: Vec<KomaApiEvent>,
    pub web_nav: Vec<WebNavEvent>,
    pub web_notifications: Vec<WebNotification>,
    pub url_changes: Vec<(KomaId, String)>,
}

pub struct WebViewRuntime {
    views: BrowserViews,
    koma_to_view: HashMap<KomaId, ViewId>,
    view_to_koma: HashMap<ViewId, KomaId>,
    koma_states: HashMap<KomaId, KomaViewState>,
    focused_koma: Option<KomaId>,
    pending_evals: HashMap<u64, PendingEval>,
    pending_script_targets: Vec<PendingScriptTarget>,
    pending_loads: Vec<PendingLoad>,
    pending: PendingWebEvents,
    notification_bridges: HashMap<ViewId, NotificationBridge>,
    bridge_tokens: HashMap<ViewId, String>,
    default_page_zoom: f64,
    last_size: Option<(Vec2d, f64)>,
    last_event: Option<(u64, bool)>,
}

impl WebViewRuntime {
    pub fn new(profile_dir: std::path::PathBuf) -> Self {
        Self {
            views: BrowserViews::new_with_profile_dir(profile_dir),
            koma_to_view: HashMap::new(),
            view_to_koma: HashMap::new(),
            koma_states: HashMap::new(),
            focused_koma: None,
            pending_evals: HashMap::new(),
            pending_script_targets: Vec::new(),
            pending_loads: Vec::new(),
            pending: PendingWebEvents::default(),
            notification_bridges: HashMap::new(),
            bridge_tokens: HashMap::new(),
            default_page_zoom: 1.0,
            last_size: None,
            last_event: None,
        }
    }

    pub fn set_default_page_zoom(&mut self, factor: f64) {
        self.default_page_zoom = factor;
    }

    pub fn view_count(&self) -> usize {
        self.koma_to_view.len()
    }

    pub fn open_extra_koma(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        url: &str,
    ) -> Result<usize, String> {
        let (size, dpi) = self.last_size.unwrap_or((dvec2(640.0, 680.0), 2.0));
        self.ensure_koma(cx, koma_id, url, false, size, dpi)
            .ok_or_else(|| format!("Failed to open extra koma: {koma_id}"))?;
        Ok(self.koma_to_view.len())
    }

    pub fn commit_text(&mut self, cx: &mut Cx, koma_id: &KomaId, text: &str) -> Result<(), String> {
        let id = self
            .koma_to_view
            .get(koma_id)
            .copied()
            .ok_or_else(|| format!("Web view not open: {koma_id}"))?;
        self.views.send(id, ViewOp::Focus { on: true });
        self.views.send(
            id,
            ViewOp::Text {
                text: text.to_string(),
            },
        );
        self.views.service(cx);
        Ok(())
    }

    pub fn views_mut(&mut self) -> &mut BrowserViews {
        &mut self.views
    }

    pub fn view_id(&self, koma_id: &KomaId) -> Option<ViewId> {
        self.koma_to_view.get(koma_id).copied()
    }

    pub fn focused_view_id(&self) -> Option<ViewId> {
        self.focused_koma
            .as_ref()
            .and_then(|id| self.koma_to_view.get(id).copied())
    }

    fn new_view_bridges() -> (Option<NotificationBridge>, Option<String>) {
        let bridge = NotificationBridge::new()
            .map_err(|err| {
                eprintln!("Could not initialize Web notifications: {err}");
            })
            .ok();
        let token = generate_bridge_token()
            .map_err(|err| {
                eprintln!("Could not initialize JS bridge token: {err}");
            })
            .ok();
        (bridge, token)
    }

    #[allow(clippy::too_many_arguments)]
    fn register_view(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        id: ViewId,
        url: &str,
        visible: bool,
        size: Vec2d,
        dpi: f64,
        bridge: Option<NotificationBridge>,
        token: Option<String>,
    ) {
        if let Some(bridge) = bridge {
            self.notification_bridges.insert(id, bridge);
        }
        if let Some(token) = token {
            self.bridge_tokens.insert(id, token);
        }
        self.koma_to_view.insert(koma_id.clone(), id);
        self.view_to_koma.insert(id, koma_id.clone());
        let state = self.koma_states.entry(koma_id.clone()).or_default();
        state.size = Some((size, dpi));
        state.hidden = Some(!visible);
        state.last_observed_url = Some(url.to_string());
        self.views.set_size(id, size, dpi);
        self.views.send(id, ViewOp::Hidden { on: !visible });
        if self.default_page_zoom != 1.0 {
            self.views.send(
                id,
                ViewOp::PageZoom {
                    factor: self.default_page_zoom,
                },
            );
        }
        self.views.service(cx);
    }

    pub fn ensure_koma(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        url: &str,
        visible: bool,
        size: Vec2d,
        dpi: f64,
    ) -> Option<ViewId> {
        if let Some(id) = self.koma_to_view.get(koma_id).copied() {
            return Some(id);
        }
        let (bridge, token) = Self::new_view_bridges();
        let mut document_script = String::new();
        if let Some(bridge) = bridge.as_ref() {
            document_script.push_str(&bridge.script());
            document_script.push('\n');
        }
        if let Some(token) = token.as_deref() {
            document_script.push_str(&build_web_navigation_inject_expr(token));
            document_script.push(';');
        }
        let id =
            self.views
                .open_with_document_script(url, true, 0xffff_ffff, Some(document_script))?;
        self.last_size = Some((size, dpi));
        self.register_view(cx, koma_id, id, url, visible, size, dpi, bridge, token);
        Some(id)
    }

    pub fn close_koma(&mut self, cx: &mut Cx, koma_id: &KomaId) {
        self.pending_script_targets.retain(|pending| {
            if &pending.koma_id != koma_id {
                return true;
            }
            let _ = pending
                .reply
                .send(IpcResponse::err(format!("Web Koma closed: {koma_id}")));
            false
        });
        self.pending_loads.retain(|pending| {
            if &pending.koma_id != koma_id {
                return true;
            }
            let _ = pending
                .reply
                .send(IpcResponse::err(format!("Web Koma closed: {koma_id}")));
            false
        });
        let eval_ids: Vec<u64> = self
            .pending_evals
            .iter()
            .filter(|(_, pending)| pending.koma_id() == koma_id)
            .map(|(&eval_id, _)| eval_id)
            .collect();
        for eval_id in eval_ids {
            if let Some(pending) = self.pending_evals.remove(&eval_id) {
                pending.fail(format!("Web Koma closed: {koma_id}"));
            }
        }
        let Some(id) = self.koma_to_view.remove(koma_id) else {
            return;
        };
        self.view_to_koma.remove(&id);
        self.notification_bridges.remove(&id);
        self.bridge_tokens.remove(&id);
        self.koma_states.remove(koma_id);
        if self.focused_koma.as_ref() == Some(koma_id) {
            self.focused_koma = None;
        }
        self.views.close(id);
        self.views.service(cx);
    }

    fn script_target(&self, koma_id: &KomaId) -> Option<IpcResponse> {
        let state = self.views.state(self.view_id(koma_id)?)?;
        if let Some(error) = &state.error {
            return Some(IpcResponse::err(error));
        }
        Some(match state.devtools_target.as_ref()? {
            Ok(target_id) => IpcResponse::Ok(IpcPayload::WebScriptTarget(WebScriptTargetData {
                koma_id: koma_id.to_string(),
                port: self.views.devtools_port()?,
                target_id: target_id.clone(),
            })),
            Err(err) => IpcResponse::err(err),
        })
    }

    pub fn script_target_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        if let Some(response) = self.script_target(&koma_id) {
            let _ = reply.send(response);
        } else {
            cx.start_timeout(SCRIPT_TARGET_WAIT.as_secs_f64());
            self.pending_script_targets.push(PendingScriptTarget {
                koma_id,
                started: Instant::now(),
                reply,
            });
        }
    }

    pub fn wait_for_load_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: KomaId,
        fallback_url: Option<String>,
        is_reload: bool,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let state = self.view_id(&koma_id).and_then(|id| self.views.state(id));
        let start_epoch = state.map_or(0, |s| s.navigation_epoch);
        let seen_loading = !is_reload || state.is_some_and(|s| s.loading);
        cx.start_timeout(LOAD_WAIT.as_secs_f64());
        self.pending_loads.push(PendingLoad {
            koma_id,
            start_epoch,
            seen_loading,
            started: Instant::now(),
            fallback_url,
            is_reload,
            reply,
        });
    }

    pub fn set_koma_hidden(&mut self, cx: &mut Cx, koma_id: &KomaId, hidden: bool) {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return;
        };
        let state = self.koma_states.entry(koma_id.clone()).or_default();
        if state.hidden == Some(hidden) {
            return;
        }
        state.hidden = Some(hidden);
        if hidden {
            self.views.send(id, ViewOp::Focus { on: false });
        }
        self.views.send(id, ViewOp::Hidden { on: hidden });
        self.views.service(cx);
    }

    pub fn set_koma_size(&mut self, cx: &mut Cx, koma_id: &KomaId, size: Vec2d, dpi: f64) {
        self.last_size = Some((size, dpi));
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return;
        };
        let state = self.koma_states.entry(koma_id.clone()).or_default();
        if let Some((prev_size, prev_dpi)) = state.size {
            if (prev_size.x - size.x).abs() < 0.5
                && (prev_size.y - size.y).abs() < 0.5
                && (prev_dpi - dpi).abs() < 0.001
            {
                return;
            }
        }
        state.size = Some((size, dpi));
        #[cfg(feature = "bench")]
        if let Some(capture_id) = crate::bench::active_id(crate::bench::Metric::WebResize) {
            let expected_px_w = (size.x * dpi).round().max(1.0) as u32;
            state.bench_resize = Some((capture_id, Instant::now(), expected_px_w));
        }
        self.views.set_size(id, size, dpi);
        self.views.service(cx);
    }

    pub fn focus_koma(&mut self, cx: &mut Cx, koma_id: Option<&KomaId>) {
        if self.focused_koma.as_ref() == koma_id {
            if let Some(id) = koma_id.and_then(|b| self.koma_to_view.get(b).copied()) {
                self.views.send(id, ViewOp::Focus { on: true });
                self.views.service(cx);
            }
            return;
        }
        if let Some(prev_id) = self.focused_view_id() {
            self.views.send(prev_id, ViewOp::Focus { on: false });
        }
        self.focused_koma = koma_id.cloned();
        if let Some(next_id) = self.focused_view_id() {
            self.views.send(next_id, ViewOp::Focus { on: true });
        }
        self.views.service(cx);
    }

    pub fn navigate(&mut self, cx: &mut Cx, koma_id: &KomaId, url: &str) -> bool {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return false;
        };
        self.views.send(
            id,
            ViewOp::Navigate {
                url: url.to_string(),
            },
        );
        self.views.service(cx);
        true
    }

    pub fn reload(&mut self, cx: &mut Cx, koma_id: &KomaId) -> bool {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return false;
        };
        self.views.send(id, ViewOp::Reload);
        self.views.service(cx);
        true
    }

    pub fn go_back(&mut self, cx: &mut Cx, koma_id: &KomaId) -> bool {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return false;
        };
        self.views.send(id, ViewOp::Back);
        self.views.service(cx);
        true
    }

    pub fn go_forward(&mut self, cx: &mut Cx, koma_id: &KomaId) -> bool {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            return false;
        };
        self.views.send(id, ViewOp::Forward);
        self.views.service(cx);
        true
    }

    pub fn koma_frame(&self, koma_id: &KomaId) -> Option<RingShown> {
        self.koma_to_view
            .get(koma_id)
            .copied()
            .and_then(|id| self.views.frame(id))
    }

    pub fn koma_url_title(&self, koma_id: &KomaId) -> Option<(String, String)> {
        let id = self.koma_to_view.get(koma_id).copied()?;
        let state = self.views.state(id)?;
        Some((state.url.clone(), state.title.clone()))
    }

    pub fn drain_events(&mut self) -> PendingWebEvents {
        std::mem::take(&mut self.pending)
    }

    pub fn resolve_file_dialog(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        request_id: u64,
        paths: Option<Vec<String>>,
    ) {
        self.views
            .send(view_id, ViewOp::FileDialogResult { request_id, paths });
        self.views.service(cx);
    }

    pub fn resolve_download(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        download_id: u32,
        save_path: Option<String>,
    ) {
        self.views.send(
            view_id,
            ViewOp::DownloadResult {
                download_id,
                save_path,
            },
        );
        self.views.service(cx);
    }

    pub fn resolve_js_dialog(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        request_id: u64,
        accept: bool,
        user_input: String,
    ) {
        self.views.send(
            view_id,
            ViewOp::JsDialogResult {
                request_id,
                accept,
                user_input,
            },
        );
        self.views.service(cx);
    }

    pub fn resolve_auth_request(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        request_id: u64,
        username: Option<String>,
        password: String,
    ) {
        self.views.send(
            view_id,
            ViewOp::AuthResult {
                request_id,
                username,
                password,
            },
        );
        self.views.service(cx);
    }

    pub fn resolve_permission_request(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        request_id: u64,
        granted: bool,
    ) {
        self.views.send(
            view_id,
            ViewOp::PermissionResult {
                request_id,
                granted,
            },
        );
        self.views.service(cx);
    }

    pub fn take_context_menus(
        &mut self,
        view_id: ViewId,
    ) -> Vec<makepad_browser_view::ContextMenuEvent> {
        self.views.take_context_menus(view_id)
    }

    pub fn resolve_context_menu(
        &mut self,
        cx: &mut Cx,
        view_id: ViewId,
        request_id: u64,
        command_id: Option<i32>,
    ) {
        self.views.send(
            view_id,
            ViewOp::ContextMenuResult {
                request_id,
                command_id,
            },
        );
        self.views.service(cx);
    }

    pub fn bind_popup_view(&mut self, cx: &mut Cx, koma_id: &KomaId, view_id: ViewId, url: &str) {
        let (size, dpi) = self.last_size.unwrap_or((dvec2(640.0, 680.0), 2.0));
        let (bridge, token) = Self::new_view_bridges();
        let nav_script = token.as_deref().map(build_web_navigation_inject_expr);
        self.register_view(cx, koma_id, view_id, url, true, size, dpi, bridge, token);
        self.koma_states
            .entry(koma_id.clone())
            .or_default()
            .adopted_popup = true;
        if let Some(expr) = nav_script {
            self.views.evaluate(view_id, &expr);
        }
        self.views.service(cx);
    }

    pub fn set_koma_api_enabled(&mut self, cx: &mut Cx, koma_id: &KomaId, enabled: bool) {
        let state = self.koma_states.entry(koma_id.clone()).or_default();
        state.koma_api_enabled = enabled;
        if !enabled {
            state.koma_api_injected_url = None;
            if let Some(id) = self.koma_to_view.get(koma_id).copied() {
                self.views.send(id, ViewOp::Reload);
                self.views.service(cx);
            }
        }
    }

    fn start_ipc_eval(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        expr: &str,
        make_pending: impl FnOnce(KomaId, mpsc::SyncSender<IpcResponse>) -> PendingEval,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let Some(id) = self.koma_to_view.get(koma_id).copied() else {
            let _ = reply.send(IpcResponse::err(format!("Web view not open: {koma_id}")));
            return;
        };
        let eval_id = self.views.evaluate(id, expr);
        self.pending_evals
            .insert(eval_id, make_pending(koma_id.clone(), reply));
        self.views.service(cx);
    }

    pub fn eval_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        expr: &str,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let clean = expr.trim().trim_end_matches(';');
        self.start_ipc_eval(
            cx,
            koma_id,
            clean,
            |b, r| PendingEval::Raw {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn snapshot_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        within: Option<&str>,
        full: bool,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_snapshot_expr(within, full);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Snapshot {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn read_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        within: Option<&str>,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_read_expr(within);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Read {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn text_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_text_expr();
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Text {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn click_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        target: &str,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_click_expr(target);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Action {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn fill_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        target: &str,
        text: &str,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_fill_expr(target, text);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Action {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn press_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        key: &str,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_press_expr(key);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Action {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    pub fn scroll_for_ipc(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        target: &str,
        reply: mpsc::SyncSender<IpcResponse>,
    ) {
        let expr = build_koma_scroll_expr(target);
        self.start_ipc_eval(
            cx,
            koma_id,
            &expr,
            |b, r| PendingEval::Action {
                koma_id: b,
                reply: r,
            },
            reply,
        );
    }

    /// Pumps `BrowserViews` at most once per `cx.event_id()` even when multiple widgets share this runtime.
    pub fn pump_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        let event_id = cx.event_id();
        if let Some((last_id, last_changed)) = self.last_event {
            if last_id == event_id {
                return last_changed;
            }
        }

        #[cfg(feature = "bench")]
        let started = crate::bench::measure(crate::bench::Metric::WebPump);
        let mut changed = self.views.handle_event(cx, event);
        let ids: Vec<ViewId> = self.view_to_koma.keys().copied().collect();

        for id in ids {
            let koma_id_opt = self.view_to_koma.get(&id).cloned();
            if let Some(koma_id) = &koma_id_opt {
                if let Some((loading, url, epoch)) = self
                    .views
                    .state(id)
                    .map(|s| (s.loading, s.url.clone(), s.navigation_epoch))
                {
                    if !loading && !url.is_empty() {
                        let state = self.koma_states.entry(koma_id.clone()).or_default();
                        if should_record_url_change(state.last_observed_url.as_deref(), &url) {
                            state.last_observed_url = Some(url.clone());
                            self.pending
                                .url_changes
                                .push((koma_id.clone(), url.clone()));
                            changed = true;
                        }
                        if state.load_scripts_epoch != Some(epoch) {
                            state.load_scripts_epoch = Some(epoch);
                            // Adopted popups have no registered document-start script.
                            if let Some(bridge) = self
                                .notification_bridges
                                .get(&id)
                                .filter(|_| state.adopted_popup)
                            {
                                let script = bridge.script();
                                self.views.evaluate(id, script.trim_end_matches(';'));
                            }
                            if let Some(token) = self.bridge_tokens.get(&id) {
                                let expr = build_web_navigation_inject_expr(token);
                                self.views.evaluate(id, &expr);
                            }
                            self.views.service(cx);
                        }
                        if state.koma_api_enabled
                            && is_local_html_url(&url)
                            && state.koma_api_injected_url.as_deref() != Some(url.as_str())
                        {
                            if let Some(token) = self.bridge_tokens.get(&id) {
                                state.koma_api_injected_url = Some(url);
                                let expr = build_koma_api_inject_expr(token);
                                self.views.evaluate(id, &expr);
                                self.views.service(cx);
                            }
                        }
                    }
                }
            }
            let console = self.views.take_console(id);
            let notification_source = self
                .notification_bridges
                .get(&id)
                .zip(koma_id_opt.as_ref())
                .zip(self.views.state(id));
            let bridge_source = self.bridge_tokens.get(&id).zip(koma_id_opt.as_ref());
            for line in console {
                if let Some(notification) =
                    notification_source.and_then(|((bridge, koma), state)| {
                        bridge.receive(koma, &state.url, &line.message)
                    })
                {
                    self.pending.web_notifications.push(notification);
                    continue;
                }
                if let Some((token, koma_id)) = bridge_source {
                    if let Some(ev) = parse_web_nav_console_line(koma_id, token, &line.message) {
                        self.pending.web_nav.push(ev);
                        changed = true;
                        continue;
                    }
                    let api_allowed = self
                        .koma_states
                        .get(koma_id)
                        .is_some_and(|s| s.koma_api_enabled)
                        && self
                            .views
                            .state(id)
                            .is_some_and(|s| is_local_html_url(&s.url));
                    if api_allowed {
                        if let Some(ev) = parse_koma_api_console_line(koma_id, token, &line.message)
                        {
                            self.pending.koma_api.push(ev);
                            changed = true;
                            continue;
                        }
                    }
                }
            }
            for (eval_id, result) in self.views.take_evaluations(id) {
                match (self.pending_evals.remove(&eval_id), result) {
                    (Some(PendingEval::Raw { koma_id, reply }), Ok(val)) => {
                        let _ = reply.send(IpcResponse::Ok(IpcPayload::WebEval {
                            koma_id: koma_id.into_string(),
                            value: val,
                        }));
                    }
                    (Some(PendingEval::Snapshot { koma_id, reply }), Ok(val)) => {
                        let _ = reply.send(parse_snapshot_response(koma_id, &val));
                    }
                    (Some(PendingEval::Read { koma_id, reply }), Ok(val)) => {
                        let _ = reply.send(parse_read_response(koma_id, &val));
                    }
                    (Some(PendingEval::Text { koma_id, reply }), Ok(val)) => {
                        let _ = reply.send(parse_text_response(koma_id, &val));
                    }
                    (Some(PendingEval::Action { koma_id, reply }), Ok(val)) => {
                        let _ = reply.send(parse_action_response(koma_id, &val));
                    }
                    (Some(pending), Err(err)) => {
                        pending.fail(err);
                    }
                    (_, Ok(_)) => {}
                    (_, Err(err)) => {
                        eprintln!("[koma:web] eval {eval_id}: {err}");
                    }
                }
            }
            let popups = self.views.take_popups(id);
            if !popups.is_empty() {
                self.pending.popups.extend(popups);
                changed = true;
            }
            let popup_views = self.views.take_popup_views(id);
            if !popup_views.is_empty() {
                self.pending.popup_views.extend(popup_views);
                changed = true;
            }
            let external_urls = self.views.take_external_urls(id);
            if !external_urls.is_empty() {
                self.pending.external_urls.extend(external_urls);
                changed = true;
            }
            let file_dialogs = self.views.take_file_dialogs(id);
            if !file_dialogs.is_empty() {
                self.pending
                    .file_dialogs
                    .extend(file_dialogs.into_iter().map(|req| (id, req)));
                changed = true;
            }
            let download_requests = self.views.take_download_requests(id);
            if !download_requests.is_empty() {
                self.pending
                    .download_requests
                    .extend(download_requests.into_iter().map(|req| (id, req)));
                changed = true;
            }
            let download_updates = self.views.take_download_updates(id);
            if !download_updates.is_empty() {
                self.pending.download_updates.extend(download_updates);
                changed = true;
            }
            let js_dialogs = self.views.take_js_dialogs(id);
            if !js_dialogs.is_empty() {
                self.pending
                    .js_dialogs
                    .extend(js_dialogs.into_iter().map(|req| (id, req)));
                changed = true;
            }
            let auth_requests = self.views.take_auth_requests(id);
            if !auth_requests.is_empty() {
                self.pending
                    .auth_requests
                    .extend(auth_requests.into_iter().map(|req| (id, req)));
                changed = true;
            }
            let permission_requests = self.views.take_permission_requests(id);
            if !permission_requests.is_empty() {
                self.pending
                    .permission_requests
                    .extend(permission_requests.into_iter().map(|req| (id, req)));
                changed = true;
            }
            if self.views.take_closed(id) {
                if let Some(koma_id) = self.view_to_koma.get(&id).cloned() {
                    self.pending.closed_komas.push(koma_id);
                    changed = true;
                }
            }
        }

        if !self.pending_script_targets.is_empty() {
            let mut requests = std::mem::take(&mut self.pending_script_targets);
            requests.retain(|pending| {
                let response = self.script_target(&pending.koma_id).or_else(|| {
                    (pending.started.elapsed() >= SCRIPT_TARGET_WAIT).then(|| {
                        IpcResponse::err(format!("DevTools target not ready: {}", pending.koma_id))
                    })
                });
                let Some(response) = response else {
                    return true;
                };
                let _ = pending.reply.send(response);
                false
            });
            self.pending_script_targets = requests;
        }
        if !self.pending_loads.is_empty() {
            let mut requests = std::mem::take(&mut self.pending_loads);
            requests.retain_mut(|pending| {
                let response = self
                    .view_id(&pending.koma_id)
                    .and_then(|id| self.views.state(id))
                    .and_then(|state| {
                        if let Some(error) = &state.error {
                            return Some(IpcResponse::err(error));
                        }
                        if !load_wait_step(
                            &mut pending.seen_loading,
                            pending.start_epoch,
                            state.loading,
                            state.navigation_epoch,
                        ) {
                            return None;
                        }
                        if pending.is_reload {
                            Some(IpcResponse::Ok(IpcPayload::KomaId {
                                koma_id: pending.koma_id.to_string(),
                            }))
                        } else {
                            let url = if !state.url.is_empty() {
                                Some(state.url.clone())
                            } else {
                                pending.fallback_url.clone()
                            };
                            Some(IpcResponse::Ok(IpcPayload::WebKoma(WebKomaData {
                                koma_id: pending.koma_id.to_string(),
                                url,
                            })))
                        }
                    })
                    .or_else(|| {
                        (pending.started.elapsed() >= LOAD_WAIT).then(|| {
                            IpcResponse::err(format!(
                                "Timed out waiting for page load: {}",
                                pending.koma_id
                            ))
                        })
                    });
                let Some(response) = response else {
                    return true;
                };
                let _ = pending.reply.send(response);
                false
            });
            self.pending_loads = requests;
        }
        self.last_event = Some((event_id, changed));
        #[cfg(feature = "bench")]
        self.record_bench_frames();
        #[cfg(feature = "bench")]
        if let Some(started) = started {
            crate::bench::record(started.elapsed(), u64::from(changed));
        }
        changed
    }

    #[cfg(feature = "bench")]
    fn record_bench_frames(&mut self) {
        let frame_cap = crate::bench::active_id(crate::bench::Metric::WebFrame);
        let resize_cap = crate::bench::active_id(crate::bench::Metric::WebResize);
        if frame_cap.is_none() && resize_cap.is_none() {
            return;
        }
        let now = Instant::now();
        for (&id, koma_id) in &self.view_to_koma {
            let Some(shown) = self.views.frame(id) else {
                continue;
            };
            let state = self.koma_states.entry(koma_id.clone()).or_default();
            if let Some(cap) = frame_cap {
                match state.bench_frame {
                    Some((prev_cap, prev_seq, prev_at)) if prev_cap == cap => {
                        if shown.info.seq != prev_seq {
                            crate::bench::record(now.duration_since(prev_at), shown.info.seq);
                            state.bench_frame = Some((cap, shown.info.seq, now));
                        }
                    }
                    _ => {
                        state.bench_frame = Some((cap, shown.info.seq, now));
                    }
                }
            }
            if let Some(cap) = resize_cap {
                if let Some((req_cap, started, expected_w)) = state.bench_resize {
                    if req_cap == cap && shown.info.width.abs_diff(expected_w) <= 2 {
                        crate::bench::record(started.elapsed(), u64::from(shown.info.width));
                        state.bench_resize = None;
                    }
                }
            }
        }
    }

    pub fn shutdown(&mut self, cx: &mut Cx) {
        self.views.shutdown(cx);
        self.koma_to_view.clear();
        self.view_to_koma.clear();
        self.koma_states.clear();
        self.notification_bridges.clear();
        self.bridge_tokens.clear();
        for (_, pending) in self.pending_evals.drain() {
            pending.fail("Browser host is shutting down");
        }
        for pending in self.pending_script_targets.drain(..) {
            let _ = pending
                .reply
                .send(IpcResponse::err("Browser host is shutting down"));
        }
        for pending in self.pending_loads.drain(..) {
            let _ = pending
                .reply
                .send(IpcResponse::err("Browser host is shutting down"));
        }
        self.pending = PendingWebEvents::default();
    }

    pub fn koma_ime_caret(&self, koma_id: &KomaId) -> Option<(i32, i32, i32, i32)> {
        let id = self.koma_to_view.get(koma_id).copied()?;
        self.views.state(id)?.ime_caret
    }
}

pub fn is_local_html_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path_part = lower.split(['?', '#']).next().unwrap_or("");
    lower.starts_with("file://") && (path_part.ends_with(".html") || path_part.ends_with(".htm"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_local_html_url_matches_file_html_only() {
        assert!(is_local_html_url("file:///tmp/report.html"));
        assert!(is_local_html_url("FILE:///tmp/index.HTM?x=1"));
        assert!(!is_local_html_url("https://example.com/a.html"));
        assert!(!is_local_html_url("file:///tmp/data.json"));
    }

    #[test]
    fn url_change_ignores_blank_and_unchanged_urls() {
        assert!(!should_record_url_change(None, ""));
        assert!(!should_record_url_change(None, "about:blank"));
        assert!(!should_record_url_change(
            Some("https://example.com/"),
            "https://example.com/"
        ));
        assert!(should_record_url_change(
            Some("https://example.com/"),
            "https://example.com/next"
        ));
    }

    #[test]
    fn load_wait_step_handles_reload_and_fast_epoch_advance() {
        let mut seen = false;
        assert!(!load_wait_step(&mut seen, 3, false, 3));
        assert!(!seen);
        assert!(!load_wait_step(&mut seen, 3, true, 3));
        assert!(seen);
        assert!(load_wait_step(&mut seen, 3, false, 4));

        let mut fast = false;
        assert!(load_wait_step(&mut fast, 3, false, 4));

        let mut created = true;
        assert!(!load_wait_step(&mut created, 0, true, 0));
        assert!(load_wait_step(&mut created, 0, false, 1));
    }
}
