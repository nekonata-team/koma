//! CEF `BrowserViews` runtime controller shared across Sheets, Komas, and IPC requests.

use std::collections::HashMap;
#[cfg(feature = "bench")]
use std::time::Instant;

use koma_core::model::{Koma, KomaContent, KomaId, VimiumOverride};
use makepad_browser_view::{
    AuthRequestEvent, BrowserViews, DownloadRequestEvent, DownloadUpdateEvent, FileDialogEvent,
    JsDialogEvent, PopupRequest, PopupView, RingShown, SitePermissionEvent, ViewId, ViewOp,
};
use makepad_widgets::*;

use crate::runtime::browser_requests::{BrowserRequests, LoadKind, ScriptTarget};

use super::notifications::{NotificationBridge, WebNotification};

mod devtools;

pub use super::js_bridge::KomaApiEvent;
use super::js_bridge::{
    build_koma_api_inject_expr, build_web_navigation_configure_expr,
    build_web_navigation_inject_expr, generate_bridge_token, parse_koma_api_console_line,
    parse_web_nav_console_line, WebNavEvent, WebNavigationConfig,
};

pub fn should_record_url_change(last: Option<&str>, next: &str) -> bool {
    !next.is_empty() && next != "about:blank" && last != Some(next)
}

#[derive(Default)]
struct KomaViewState {
    size: Option<(Vec2d, f64)>,
    hidden: Option<bool>,
    koma_api_enabled: bool,
    koma_api_injected_url: Option<String>,
    vimium_override: VimiumOverride,
    adopted_popup: bool,
    load_scripts_epoch: Option<u64>,
    last_observed_url: Option<String>,
    error_reported: bool,
    #[cfg(feature = "bench")]
    bench_frame: Option<(u64, u64, Instant)>,
    #[cfg(feature = "bench")]
    bench_resize: Option<(u64, Instant, u32)>,
}

#[derive(Default)]
pub struct PendingWebEvents {
    pub popups: Vec<PopupRequest>,
    pub popup_views: Vec<PopupView>,
    pub external_urls: Vec<String>,
    pub file_dialogs: Vec<(ViewId, FileDialogEvent)>,
    pub download_requests: Vec<(ViewId, DownloadRequestEvent)>,
    pub download_updates: Vec<DownloadUpdateEvent>,
    pub js_dialogs: Vec<(ViewId, JsDialogEvent)>,
    pub auth_requests: Vec<(ViewId, AuthRequestEvent)>,
    pub permission_requests: Vec<(ViewId, SitePermissionEvent)>,
    pub closed_komas: Vec<KomaId>,
    pub view_errors: Vec<(KomaId, String)>,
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
    requests: BrowserRequests,
    pending: PendingWebEvents,
    notification_bridges: HashMap<ViewId, NotificationBridge>,
    bridge_tokens: HashMap<ViewId, String>,
    default_page_zoom: f64,
    web_nav_config: WebNavigationConfig,
    last_size: Option<(Vec2d, f64)>,
}

struct ViewRegistration<'a> {
    id: ViewId,
    url: &'a str,
    visible: bool,
    size: Vec2d,
    dpi: f64,
    bridge: Option<NotificationBridge>,
    token: Option<String>,
}

impl WebViewRuntime {
    pub fn new(profile_dir: std::path::PathBuf) -> Self {
        Self {
            views: BrowserViews::new_with_profile_dir(profile_dir),
            koma_to_view: HashMap::new(),
            view_to_koma: HashMap::new(),
            koma_states: HashMap::new(),
            focused_koma: None,
            requests: BrowserRequests::default(),
            pending: PendingWebEvents::default(),
            notification_bridges: HashMap::new(),
            bridge_tokens: HashMap::new(),
            default_page_zoom: 1.0,
            web_nav_config: WebNavigationConfig::default(),
            last_size: None,
        }
    }

    pub fn set_default_page_zoom(&mut self, factor: f64) {
        self.default_page_zoom = factor;
    }

    pub fn set_web_navigation_config(
        &mut self,
        cx: &mut Cx,
        enabled: bool,
        ignored_hosts: Vec<String>,
        hint_characters: String,
    ) {
        let next = WebNavigationConfig {
            enabled,
            ignored_hosts,
            hint_characters,
        };
        if self.web_nav_config == next {
            return;
        }
        self.web_nav_config = next;
        let ids: Vec<(KomaId, ViewId)> = self
            .koma_to_view
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect();
        for (koma_id, view_id) in &ids {
            let override_val = self.vimium_override(koma_id);
            let expr = build_web_navigation_configure_expr(&self.web_nav_config, override_val);
            self.views.evaluate(*view_id, &expr);
        }
        if !ids.is_empty() {
            self.views.service(cx);
        }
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

    pub(super) fn send_view_op(&mut self, cx: &mut Cx, view: ViewId, op: ViewOp) {
        self.views.send(view, op);
        self.views.service(cx);
    }

    pub(super) fn queue_view_op(&mut self, view: ViewId, op: ViewOp) {
        self.views.send(view, op);
    }

    pub(super) fn forward_hit(
        &mut self,
        cx: &mut Cx,
        view: ViewId,
        hit: &Hit,
        local: impl Fn(Vec2d) -> Option<Vec2d>,
    ) {
        self.views.forward_hit(cx, view, hit, local);
    }

    pub(super) fn view_cursor(&self, view: ViewId) -> MouseCursor {
        self.views
            .state(view)
            .map_or(MouseCursor::Default, |state| state.cursor)
    }

    pub(super) fn view_tooltip(&self, view: ViewId) -> String {
        self.views
            .state(view)
            .map(|state| state.tooltip.clone())
            .unwrap_or_default()
    }

    pub(super) fn view_drag_operation(&self, view: ViewId) -> u32 {
        self.views
            .state(view)
            .map_or(0, |state| state.drag_operation)
    }

    pub(super) fn take_start_drags(
        &mut self,
        view_id: ViewId,
    ) -> Vec<makepad_browser_view::StartDragEvent> {
        self.views.take_start_drags(view_id)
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

    fn build_document_script(
        &self,
        bridge: Option<&NotificationBridge>,
        token: Option<&str>,
        vimium_override: VimiumOverride,
    ) -> String {
        let mut script = String::new();
        if let Some(bridge) = bridge {
            script.push_str(&bridge.script());
            script.push('\n');
        }
        if let Some(token) = token {
            script.push_str(&build_web_navigation_inject_expr(
                token,
                &self.web_nav_config,
                vimium_override,
            ));
            script.push(';');
        }
        script
    }

    fn send_popup_document_script(&mut self, id: ViewId) {
        const POPUP_TOKEN_PLACEHOLDER: &str = "__MAKEPAD_POPUP_TOKEN__";
        let popup_bridge = NotificationBridge::from_token(POPUP_TOKEN_PLACEHOLDER);
        let popup_script = self.build_document_script(
            Some(&popup_bridge),
            Some(POPUP_TOKEN_PLACEHOLDER),
            VimiumOverride::Inherit,
        );
        self.views.send(
            id,
            ViewOp::SetPopupDocumentScript {
                script: Some(popup_script),
            },
        );
    }

    fn register_view(&mut self, cx: &mut Cx, koma_id: &KomaId, view: ViewRegistration<'_>) {
        let ViewRegistration {
            id,
            url,
            visible,
            size,
            dpi,
            bridge,
            token,
        } = view;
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
        self.send_popup_document_script(id);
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
        let vimium_override = self.vimium_override(koma_id);
        let document_script =
            self.build_document_script(bridge.as_ref(), token.as_deref(), vimium_override);
        let id =
            self.views
                .open_with_document_script(url, true, 0xffff_ffff, Some(document_script))?;
        self.last_size = Some((size, dpi));
        self.register_view(
            cx,
            koma_id,
            ViewRegistration {
                id,
                url,
                visible,
                size,
                dpi,
                bridge,
                token,
            },
        );
        Some(id)
    }

    pub fn close_koma(&mut self, cx: &mut Cx, koma_id: &KomaId) {
        self.requests.cancel_koma(koma_id);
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

    pub(super) fn wait_for_script_target(
        &mut self,
        cx: &mut Cx,
        koma_id: KomaId,
        complete: impl FnOnce(Result<ScriptTarget, String>) + 'static,
    ) {
        let view = self.view_id(&koma_id);
        self.requests
            .wait_for_script_target(cx, &self.views, koma_id, view, complete);
    }

    pub(super) fn wait_for_load(
        &mut self,
        cx: &mut Cx,
        koma_id: KomaId,
        kind: LoadKind,
        complete: impl FnOnce(Result<Option<String>, String>) + 'static,
    ) {
        let view = self.view_id(&koma_id);
        self.requests
            .wait_for_load(cx, &self.views, koma_id, view, kind, complete);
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

    pub(super) fn blur_koma(&mut self, cx: &mut Cx, koma_id: &KomaId, force: bool) {
        let was_focused = self.focused_koma.as_ref() == Some(koma_id);
        if was_focused {
            self.focused_koma = None;
        }
        if !was_focused && !force {
            return;
        }
        if let Some(id) = self.koma_to_view.get(koma_id).copied() {
            self.views.send(id, ViewOp::Focus { on: false });
            self.views.service(cx);
        }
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

    pub fn koma_loading_progress(&self, koma_id: &KomaId) -> Option<f64> {
        let id = self.koma_to_view.get(koma_id).copied()?;
        let state = self.views.state(id)?;
        state
            .loading
            .then_some(state.loading_progress.clamp(0.0, 1.0))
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

    pub fn bind_popup_view(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        view_id: ViewId,
        url: &str,
        popup_token: Option<String>,
    ) {
        let (size, dpi) = self.last_size.unwrap_or((dvec2(640.0, 680.0), 2.0));
        let (bridge, token) = match popup_token {
            Some(token) => (Some(NotificationBridge::from_token(&token)), Some(token)),
            None => Self::new_view_bridges(),
        };
        let vimium_override = self.vimium_override(koma_id);
        let nav_script = token
            .as_deref()
            .map(|t| build_web_navigation_inject_expr(t, &self.web_nav_config, vimium_override));
        self.register_view(
            cx,
            koma_id,
            ViewRegistration {
                id: view_id,
                url,
                visible: true,
                size,
                dpi,
                bridge,
                token,
            },
        );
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

    pub fn restore_web_settings(&mut self, cx: &mut Cx, koma: &Koma) {
        if let KomaContent::Web {
            koma_api_enabled,
            vimium_override,
            ..
        } = koma.content
        {
            if koma_api_enabled {
                self.set_koma_api_enabled(cx, &koma.id, true);
            }
            if vimium_override != VimiumOverride::Inherit {
                self.set_vimium_override(cx, &koma.id, vimium_override);
            }
        }
    }

    fn vimium_override(&self, koma_id: &KomaId) -> VimiumOverride {
        self.koma_states
            .get(koma_id)
            .map_or(VimiumOverride::Inherit, |s| s.vimium_override)
    }

    pub fn set_vimium_override(&mut self, cx: &mut Cx, koma_id: &KomaId, value: VimiumOverride) {
        let state = self.koma_states.entry(koma_id.clone()).or_default();
        state.vimium_override = value;
        if let Some(id) = self.koma_to_view.get(koma_id).copied() {
            let expr = build_web_navigation_configure_expr(&self.web_nav_config, value);
            self.views.evaluate(id, &expr);
            self.views.service(cx);
        }
    }

    pub(super) fn evaluate(
        &mut self,
        cx: &mut Cx,
        koma_id: &KomaId,
        expr: &str,
        complete: impl FnOnce(Result<String, String>) + 'static,
    ) {
        let view = self.view_id(koma_id);
        self.requests
            .evaluate(cx, &mut self.views, koma_id, view, expr, complete);
    }

    pub fn pump_event(&mut self, cx: &mut Cx, event: &Event) -> bool {
        #[cfg(feature = "bench")]
        let started = crate::bench::measure(crate::bench::Metric::WebPump);
        let mut changed = self.views.handle_event(cx, event);
        let ids: Vec<ViewId> = self.view_to_koma.keys().copied().collect();

        for id in ids {
            let koma_id_opt = self.view_to_koma.get(&id).cloned();
            if let Some(koma_id) = &koma_id_opt {
                if let Some(err) = self.views.state(id).and_then(|s| s.error.clone()) {
                    let state = self.koma_states.entry(koma_id.clone()).or_default();
                    if !state.error_reported {
                        state.error_reported = true;
                        self.pending.view_errors.push((koma_id.clone(), err));
                        changed = true;
                    }
                }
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
                                let expr = build_web_navigation_inject_expr(
                                    token,
                                    &self.web_nav_config,
                                    state.vimium_override,
                                );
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
                self.requests.complete_evaluation(eval_id, result);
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

        self.requests
            .poll(&self.views, |id| self.koma_to_view.get(id).copied());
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
        self.requests.shutdown();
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
}
