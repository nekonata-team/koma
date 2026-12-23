#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string/struct bindings require owned values"
)]

use koma_app::profile::{
    DesktopCommandRequest, DesktopConfigSnapshot, DesktopStartOptions, DesktopTerminalLaunch,
    DesktopWorkspaceSnapshot,
};
use napi::{Env, Error, Result};
use napi_derive::napi;

use crate::profile_lifecycle;

#[napi(object)]
pub struct JsDesktopStartOptions {
    pub app_path: Option<String>,
    pub profile: Option<String>,
    pub private: Option<bool>,
    pub create_profile: Option<bool>,
    pub state_dir: Option<String>,
    pub config_path: Option<String>,
    pub socket_path: Option<String>,
    pub host_dark: Option<bool>,
}

#[napi(object)]
pub struct JsDesktopWorkspaceShortcut {
    pub chord: String,
    pub action: String,
}

#[napi(object)]
pub struct JsDesktopConfigSnapshot {
    pub default_gap: f64,
    pub default_radius: f64,
    #[napi(ts_type = "'never' | 'on-overflow' | 'always'")]
    pub center_focused: String,
    pub width_step: f64,
    pub width_presets: Vec<f64>,
    pub web_zoom: f64,
    #[napi(ts_type = "'duckduckgo' | 'google' | 'brave'")]
    pub web_search_engine: String,
    #[napi(ts_type = "'dark' | 'light' | 'system'")]
    pub theme_appearance: String,
    pub theme_accent: Option<String>,
    pub vimium_enabled: bool,
    pub vimium_ignored_hosts: Vec<String>,
    pub vimium_hint_characters: String,
    pub workspace_shortcuts: Vec<JsDesktopWorkspaceShortcut>,
    pub koma_shortcuts: Vec<JsDesktopWorkspaceShortcut>,
    pub overview_shortcuts: Vec<JsDesktopWorkspaceShortcut>,
    pub terminal_shell: Option<String>,
    pub terminal_copy_on_select: bool,
    pub terminal_font_family: Vec<String>,
    pub terminal_font_family_bold: Vec<String>,
    pub terminal_bold_weight: Option<f64>,
    pub terminal_font_size: f64,
    pub terminal_cell_height_scale: f64,
    pub terminal_cell_height_pixels: f64,
    pub terminal_ligatures: bool,
    pub shortcut_help: Vec<String>,
}

fn to_js_shortcuts(
    shortcuts: Vec<koma_app::profile::DesktopWorkspaceShortcut>,
) -> Vec<JsDesktopWorkspaceShortcut> {
    shortcuts
        .into_iter()
        .map(|binding| JsDesktopWorkspaceShortcut {
            chord: binding.chord,
            action: binding.action.to_owned(),
        })
        .collect()
}

fn to_js_config(cfg: DesktopConfigSnapshot) -> JsDesktopConfigSnapshot {
    JsDesktopConfigSnapshot {
        default_gap: cfg.default_gap,
        default_radius: cfg.default_radius,
        center_focused: cfg.center_focused,
        width_step: cfg.width_step,
        width_presets: cfg.width_presets,
        web_zoom: cfg.web_zoom,
        web_search_engine: cfg.web_search_engine,
        theme_appearance: cfg.theme_appearance,
        theme_accent: cfg.theme_accent,
        vimium_enabled: cfg.vimium_enabled,
        vimium_ignored_hosts: cfg.vimium_ignored_hosts,
        vimium_hint_characters: cfg.vimium_hint_characters,
        workspace_shortcuts: to_js_shortcuts(cfg.workspace_shortcuts),
        koma_shortcuts: to_js_shortcuts(cfg.koma_shortcuts),
        overview_shortcuts: to_js_shortcuts(cfg.overview_shortcuts),
        terminal_shell: cfg.terminal_shell,
        terminal_copy_on_select: cfg.terminal_copy_on_select,
        terminal_font_family: cfg.terminal_font_family,
        terminal_font_family_bold: cfg.terminal_font_family_bold,
        terminal_bold_weight: cfg.terminal_bold_weight,
        terminal_font_size: cfg.terminal_font_size,
        terminal_cell_height_scale: cfg.terminal_cell_height_scale,
        terminal_cell_height_pixels: cfg.terminal_cell_height_pixels,
        terminal_ligatures: cfg.terminal_ligatures,
        shortcut_help: cfg.shortcut_help,
    }
}

#[napi(object)]
pub struct JsDesktopKomaSnapshot {
    pub id: String,
    pub label: String,
    #[napi(ts_type = "'terminal' | 'web'")]
    pub kind: String,
    pub detail: String,
    pub header_primary: String,
    pub header_secondary: String,
    #[napi(ts_type = "'fixed' | 'proportional'")]
    pub width_kind: String,
    pub width_value: f64,
    pub maximized: bool,
    pub vimium_override: Option<bool>,
    pub koma_api_enabled: bool,
}

#[napi(object)]
pub struct JsDesktopSheetSnapshot {
    pub id: String,
    pub label: String,
    #[napi(ts_type = "string | null")]
    pub focused_koma_id: Option<String>,
    pub komas: Vec<JsDesktopKomaSnapshot>,
}

#[napi(object)]
pub struct JsDesktopSheetPresetSnapshot {
    pub name: String,
    pub komas: Vec<String>,
    pub personal: bool,
}

#[napi(object)]
pub struct JsDesktopDrawerItemSnapshot {
    pub id: String,
    pub label: String,
    #[napi(ts_type = "'terminal' | 'web'")]
    pub kind: String,
    pub detail: String,
}

#[napi(object)]
pub struct JsDesktopNotificationSnapshot {
    pub id: String,
    pub koma_id: String,
    pub title: String,
    pub body: String,
    pub unread: bool,
    pub source_exists: bool,
    pub source_context: Option<String>,
}

#[napi(object)]
pub struct JsDesktopStatusSnapshot {
    pub koma_id: String,
    pub sheet_id: String,
    pub sheet_label: String,
    pub koma_label: String,
    pub detail: String,
    pub id: String,
    #[napi(ts_type = "'idle' | 'working' | 'blocked' | 'done' | 'error'")]
    pub state: String,
    #[napi(ts_type = "'none' | 'permission' | 'question' | 'auth'")]
    pub kind: String,
    pub progress: Option<u32>,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[napi(object)]
pub struct JsDesktopPaletteCandidate {
    pub label: String,
    #[napi(
        ts_type = "'open' | 'open-input' | 'prefill' | 'apply-preset' | 'focus-koma' | 'switch-profile' | 'run'"
    )]
    pub action_kind: String,
    pub payload: String,
}

#[napi(object)]
pub struct JsDesktopWorkspaceSnapshot {
    #[napi(ts_type = "'content-input' | 'koma-mode' | 'overview'")]
    pub mode: String,
    pub active_sheet_index: u32,
    pub sheets: Vec<JsDesktopSheetSnapshot>,
    pub presets: Vec<JsDesktopSheetPresetSnapshot>,
    pub drawer: Vec<JsDesktopDrawerItemSnapshot>,
    pub notifications: Vec<JsDesktopNotificationSnapshot>,
    pub unread_notification_count: u32,
    pub statuses: Vec<JsDesktopStatusSnapshot>,
    pub config: JsDesktopConfigSnapshot,
}

#[napi(object)]
pub struct JsDesktopConfirmCloseSheet {
    pub sheet_id: String,
    pub label: String,
    pub koma_count: u32,
}

#[napi(object)]
pub struct JsDesktopCommandRequest {
    pub op: String,
    pub index: Option<u32>,
    pub delta: Option<i32>,
    pub wrap: Option<bool>,
    pub label: Option<String>,
    pub focus: Option<bool>,
    pub sheet_id: Option<String>,
    pub name: Option<String>,
    pub force: Option<bool>,
    pub koma_id: Option<String>,
    pub target_sheet_id: Option<String>,
    pub target_index: Option<u32>,
    pub width: Option<f64>,
    pub step: Option<i32>,
    pub usable_width: Option<f64>,
    pub prefer_left: Option<bool>,
    pub kind: Option<String>,
    pub target: Option<String>,
    pub notification_id: Option<String>,
    pub unread: Option<bool>,
    pub mode: Option<String>,
    pub status_id: Option<String>,
    pub status_state: Option<String>,
    pub status_kind: Option<String>,
    pub status_progress: Option<u32>,
    pub status_app: Option<String>,
    pub status_title: Option<String>,
    pub vimium_override: Option<bool>,
    pub status_message: Option<String>,
}

#[napi(object)]
pub struct JsDesktopCommandResult {
    pub created_koma_id: Option<String>,
    pub snapshot: JsDesktopWorkspaceSnapshot,
    pub toast: Option<String>,
    pub confirm_close_sheet: Option<JsDesktopConfirmCloseSheet>,
    pub terminal_launches: Vec<JsDesktopTerminalLaunch>,
}

fn to_js_workspace(ws: DesktopWorkspaceSnapshot) -> JsDesktopWorkspaceSnapshot {
    JsDesktopWorkspaceSnapshot {
        mode: ws.mode,
        active_sheet_index: u32::try_from(ws.active_sheet_index).unwrap_or(0),
        sheets: ws
            .sheets
            .into_iter()
            .map(|sheet| JsDesktopSheetSnapshot {
                id: sheet.id,
                label: sheet.label,
                focused_koma_id: sheet.focused_koma_id,
                komas: sheet
                    .komas
                    .into_iter()
                    .map(|k| JsDesktopKomaSnapshot {
                        id: k.id,
                        label: k.label,
                        kind: k.kind,
                        detail: k.detail,
                        header_primary: k.header_primary,
                        header_secondary: k.header_secondary,
                        width_kind: k.width_kind,
                        width_value: k.width_value,
                        maximized: k.maximized,
                        vimium_override: k.vimium_override,
                        koma_api_enabled: k.koma_api_enabled,
                    })
                    .collect(),
            })
            .collect(),
        presets: ws
            .presets
            .into_iter()
            .map(|p| JsDesktopSheetPresetSnapshot {
                name: p.name,
                komas: p.komas,
                personal: p.personal,
            })
            .collect(),
        drawer: ws
            .drawer
            .into_iter()
            .map(|d| JsDesktopDrawerItemSnapshot {
                id: d.id,
                label: d.label,
                kind: d.kind,
                detail: d.detail,
            })
            .collect(),
        notifications: ws
            .notifications
            .into_iter()
            .map(|n| JsDesktopNotificationSnapshot {
                id: n.id,
                koma_id: n.koma_id,
                title: n.title,
                body: n.body,
                unread: n.unread,
                source_exists: n.source_exists,
                source_context: n.source_context,
            })
            .collect(),
        unread_notification_count: u32::try_from(ws.unread_notification_count).unwrap_or(u32::MAX),
        statuses: ws
            .statuses
            .into_iter()
            .map(|s| JsDesktopStatusSnapshot {
                koma_id: s.koma_id,
                sheet_id: s.sheet_id,
                sheet_label: s.sheet_label,
                koma_label: s.koma_label,
                detail: s.detail,
                id: s.id,
                state: s.state,
                kind: s.kind,
                progress: s.progress.map(u32::from),
                app: s.app,
                title: s.title,
                message: s.message,
            })
            .collect(),
        config: to_js_config(ws.config),
    }
}

#[napi(object)]
pub struct JsDesktopTerminalLaunch {
    pub koma_id: String,
    pub cwd: Option<String>,
    pub command: Option<String>,
}

impl From<DesktopTerminalLaunch> for JsDesktopTerminalLaunch {
    fn from(terminal: DesktopTerminalLaunch) -> Self {
        Self {
            koma_id: terminal.koma_id,
            cwd: terminal.cwd,
            command: terminal.command,
        }
    }
}

#[napi(object)]
pub struct JsDesktopStartResult {
    #[napi(ts_type = "'started' | 'delegated'")]
    pub status: String,
    pub session_id: String,
    pub is_private: bool,
    pub profile_id: Option<String>,
    pub state_dir: Option<String>,
    pub user_data_dir: String,
    pub web_partition: String,
    pub socket_path: String,
    pub warnings: Vec<String>,
    pub config: JsDesktopConfigSnapshot,
    pub restored_terminals: Vec<JsDesktopTerminalLaunch>,
}

#[napi(object)]
pub struct JsDesktopTerminalIpcRequest {
    pub request_id: u32,
    pub op: String,
    pub koma_id: String,
    pub cwd: Option<String>,
    pub text: Option<String>,
    pub lines: Option<u32>,
    pub path: Option<String>,
}

#[napi(object)]
pub struct JsDesktopWebIpcRequest {
    pub request_id: u32,
    pub op: String,
    pub koma_id: String,
    pub url: Option<String>,
    pub script: Option<String>,
    pub target: Option<String>,
    pub text: Option<String>,
    pub within: Option<String>,
    pub full: bool,
    pub wait: bool,
    pub koma_api: Option<bool>,
}

#[napi(object)]
pub struct JsDesktopIpcReply {
    pub request_id: u32,
    pub ok: bool,
    pub value: Option<String>,
    pub secondary: Option<String>,
    pub error: Option<String>,
}

#[napi(object)]
pub struct JsDesktopEventBatch {
    pub focus_window: bool,
    pub state_changed: bool,
    pub config_reloaded: bool,
    pub toast: Option<String>,
    pub handled_requests: u32,
    pub terminal_launches: Vec<JsDesktopTerminalLaunch>,
    pub terminal_requests: Vec<JsDesktopTerminalIpcRequest>,
    pub web_requests: Vec<JsDesktopWebIpcRequest>,
}

#[napi]
pub fn start_desktop_session(options: JsDesktopStartOptions) -> Result<JsDesktopStartResult> {
    let res = profile_lifecycle::start_session(DesktopStartOptions {
        app_path: options.app_path,
        profile: options.profile,
        private: options.private.unwrap_or(false),
        create_profile: options.create_profile.unwrap_or(false),
        state_dir: options.state_dir,
        config_path: options.config_path,
        socket_path: options.socket_path,
        host_dark: options.host_dark,
    })
    .map_err(Error::from_reason)?;

    Ok(JsDesktopStartResult {
        status: res.status,
        session_id: res.session_id,
        is_private: res.is_private,
        profile_id: res.profile_id,
        state_dir: res.state_dir,
        user_data_dir: res.user_data_dir,
        web_partition: res.web_partition,
        socket_path: res.socket_path,
        warnings: res.warnings,
        config: to_js_config(res.config),
        restored_terminals: res.restored_terminals.into_iter().map(Into::into).collect(),
    })
}

#[napi]
pub fn poll_desktop_events(session_id: String) -> Result<JsDesktopEventBatch> {
    let batch = profile_lifecycle::poll_events(&session_id).map_err(Error::from_reason)?;
    Ok(JsDesktopEventBatch {
        focus_window: batch.focus_window,
        state_changed: batch.state_changed,
        config_reloaded: batch.config_reloaded,
        toast: batch.toast,
        handled_requests: u32::try_from(batch.handled_requests).unwrap_or(u32::MAX),
        terminal_launches: batch
            .terminal_launches
            .into_iter()
            .map(Into::into)
            .collect(),
        terminal_requests: batch
            .terminal_requests
            .into_iter()
            .map(|r| JsDesktopTerminalIpcRequest {
                request_id: u32::try_from(r.request_id).unwrap_or(u32::MAX),
                op: r.op,
                koma_id: r.koma_id,
                cwd: r.cwd,
                text: r.text,
                lines: r.lines,
                path: r.path,
            })
            .collect(),
        web_requests: batch
            .web_requests
            .into_iter()
            .map(|r| JsDesktopWebIpcRequest {
                request_id: u32::try_from(r.request_id).unwrap_or(u32::MAX),
                op: r.op,
                koma_id: r.koma_id,
                url: r.url,
                script: r.script,
                target: r.target,
                text: r.text,
                within: r.within,
                full: r.full,
                wait: r.wait,
                koma_api: r.koma_api,
            })
            .collect(),
    })
}

#[napi]
pub fn resolve_desktop_ipc_request(session_id: String, reply: JsDesktopIpcReply) -> Result<bool> {
    profile_lifecycle::resolve_ipc_request(
        &session_id,
        u64::from(reply.request_id),
        reply.ok,
        reply.value,
        reply.secondary,
        reply.error,
    )
    .map_err(Error::from_reason)
}

#[napi]
pub fn reload_desktop_config(
    session_id: String,
    host_dark: Option<bool>,
) -> Result<JsDesktopConfigSnapshot> {
    let cfg =
        profile_lifecycle::reload_config(&session_id, host_dark).map_err(Error::from_reason)?;
    Ok(to_js_config(cfg))
}

#[napi]
pub fn get_desktop_workspace(session_id: String) -> Result<JsDesktopWorkspaceSnapshot> {
    let ws = profile_lifecycle::get_workspace(&session_id).map_err(Error::from_reason)?;
    Ok(to_js_workspace(ws))
}

#[napi]
pub fn get_desktop_palette_candidates(
    session_id: String,
    query: String,
    profiles: bool,
) -> Result<Vec<JsDesktopPaletteCandidate>> {
    let items = profile_lifecycle::palette_candidates(&session_id, &query, profiles)
        .map_err(Error::from_reason)?;
    Ok(items
        .into_iter()
        .map(|item| JsDesktopPaletteCandidate {
            label: item.label,
            action_kind: item.action_kind,
            payload: item.payload,
        })
        .collect())
}

#[napi(ts_return_type = "Promise<void>")]
pub fn open_desktop_workspace(
    env: Env,
    session_id: String,
    action: String,
    raw: Option<String>,
) -> Result<napi::JsObject> {
    let (deferred, promise) = env.create_deferred()?;
    profile_lifecycle::open_workspace(&session_id, &action, raw.as_deref(), move |result| {
        match result {
            Ok(()) => deferred.resolve(|_| Ok(())),
            Err(err) => deferred.reject(Error::from_reason(err)),
        }
    });
    Ok(promise)
}

#[napi]
pub fn execute_desktop_command(
    session_id: String,
    req: JsDesktopCommandRequest,
) -> Result<JsDesktopCommandResult> {
    let res = profile_lifecycle::execute_command(
        &session_id,
        DesktopCommandRequest {
            op: req.op,
            index: req.index.map(|v| v as usize),
            delta: req.delta.map(|v| v as isize),
            wrap: req.wrap,
            label: req.label,
            focus: req.focus,
            sheet_id: req.sheet_id,
            name: req.name,
            force: req.force,
            koma_id: req.koma_id,
            target_sheet_id: req.target_sheet_id,
            target_index: req.target_index.map(|v| v as usize),
            width: req.width,
            step: req.step.map(|v| v as isize),
            usable_width: req.usable_width,
            prefer_left: req.prefer_left,
            kind: req.kind,
            target: req.target,
            notification_id: req.notification_id,
            unread: req.unread,
            mode: req.mode,
            status_id: req.status_id,
            status_state: req.status_state,
            status_kind: req.status_kind,
            status_progress: req.status_progress.and_then(|v| u8::try_from(v).ok()),
            status_app: req.status_app,
            status_title: req.status_title,
            status_message: req.status_message,
            vimium_override: req.vimium_override,
        },
    )
    .map_err(Error::from_reason)?;

    Ok(JsDesktopCommandResult {
        created_koma_id: res.created_koma_id,
        snapshot: to_js_workspace(res.snapshot),
        toast: res.toast,
        terminal_launches: res.terminal_launches.into_iter().map(Into::into).collect(),
        confirm_close_sheet: res.confirm_close_sheet.map(|c| JsDesktopConfirmCloseSheet {
            sheet_id: c.sheet_id,
            label: c.label,
            koma_count: u32::try_from(c.koma_count).unwrap_or(u32::MAX),
        }),
    })
}

#[napi]
pub fn resolve_desktop_web_url(input: String, engine: String) -> Result<String> {
    use koma_core::input::{resolve_web_url_with_engine, SearchEngine};

    let engine = SearchEngine::parse(&engine).map_err(Error::from_reason)?;
    resolve_web_url_with_engine(&input, koma_app::koma_header::home_dir(), engine)
        .map(|(url, _)| url)
        .map_err(Error::from_reason)
}

#[napi]
pub fn update_desktop_web_url(session_id: String, koma_id: String, url: String) -> Result<bool> {
    profile_lifecycle::update_web_url(&session_id, &koma_id, &url).map_err(Error::from_reason)
}

#[napi]
pub fn shutdown_desktop_session(session_id: String) -> bool {
    profile_lifecycle::shutdown_session(&session_id)
}
