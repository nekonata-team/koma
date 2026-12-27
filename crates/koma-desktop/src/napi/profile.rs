#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string/struct bindings require owned values"
)]

use crate::desktop_types::{
    DesktopCommand, DesktopIpcReply, DesktopStartOptions, WebNotificationResult,
};
use napi::{Env, Error, JsObject, JsUnknown, Result};
use napi_derive::napi;

use crate::profile_lifecycle;

#[napi(
    ts_args_type = "options: DesktopStartOptions",
    ts_return_type = "DesktopStartResult"
)]
pub fn start_desktop_session(env: Env, options: JsUnknown) -> Result<JsUnknown> {
    let options: DesktopStartOptions = env.from_js_value(options)?;
    let res = profile_lifecycle::start_session(options).map_err(Error::from_reason)?;
    env.to_js_value(&res)
}

#[napi(ts_return_type = "DesktopEventBatch")]
pub fn poll_desktop_events(env: Env, session_id: String) -> Result<JsUnknown> {
    let batch = profile_lifecycle::poll_events(&session_id).map_err(Error::from_reason)?;
    env.to_js_value(&batch)
}

#[napi(ts_args_type = "sessionId: string, reply: DesktopIpcReply")]
pub fn resolve_desktop_ipc_request(env: Env, session_id: String, reply: JsUnknown) -> Result<bool> {
    let reply: DesktopIpcReply = env.from_js_value(reply)?;
    profile_lifecycle::resolve_ipc_request(
        &session_id,
        reply.request_id,
        reply.ok,
        reply.value,
        reply.secondary,
        reply.error,
    )
    .map_err(Error::from_reason)
}

#[napi(ts_return_type = "DesktopConfigSnapshot")]
pub fn reload_desktop_config(
    env: Env,
    session_id: String,
    host_dark: Option<bool>,
) -> Result<JsUnknown> {
    let cfg =
        profile_lifecycle::reload_config(&session_id, host_dark).map_err(Error::from_reason)?;
    env.to_js_value(&cfg)
}

#[napi(ts_return_type = "DesktopWorkspaceSnapshot")]
pub fn get_desktop_workspace(env: Env, session_id: String) -> Result<JsUnknown> {
    let ws = profile_lifecycle::get_workspace(&session_id).map_err(Error::from_reason)?;
    env.to_js_value(&ws)
}

#[napi(ts_return_type = "DesktopPaletteCandidate[]")]
pub fn get_desktop_palette_candidates(
    env: Env,
    session_id: String,
    query: String,
    profiles: bool,
) -> Result<JsUnknown> {
    let items = profile_lifecycle::palette_candidates(&session_id, &query, profiles)
        .map_err(Error::from_reason)?;
    env.to_js_value(&items)
}

#[napi(ts_return_type = "Promise<void>")]
pub fn open_desktop_workspace(
    env: Env,
    session_id: String,
    action: String,
    raw: Option<String>,
) -> Result<JsObject> {
    let (deferred, promise) = env.create_deferred()?;
    profile_lifecycle::open_workspace(&session_id, &action, raw.as_deref(), move |result| {
        match result {
            Ok(()) => deferred.resolve(|_| Ok(())),
            Err(err) => deferred.reject(Error::from_reason(err)),
        }
    });
    Ok(promise)
}

#[napi(
    ts_args_type = "sessionId: string, req: DesktopCommand",
    ts_return_type = "DesktopCommandResult"
)]
pub fn execute_desktop_command(env: Env, session_id: String, req: JsUnknown) -> Result<JsUnknown> {
    let cmd: DesktopCommand = env.from_js_value(req)?;
    let res = profile_lifecycle::execute_command(&session_id, cmd).map_err(Error::from_reason)?;
    env.to_js_value(&res)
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
pub fn build_desktop_search_url(engine: String, query: String) -> Result<String> {
    use koma_core::input::{search_engine_url, SearchEngine};

    let engine = SearchEngine::parse(&engine).map_err(Error::from_reason)?;
    Ok(search_engine_url(engine, &query))
}

#[napi]
pub fn is_local_html_url(url: String) -> bool {
    koma_core::input::is_local_html_url(&url)
}

#[napi]
pub fn is_supported_navigation_scheme(url: String) -> bool {
    koma_core::input::is_supported_navigation_scheme(&url)
}

#[napi]
pub fn is_external_app_url(url: String) -> bool {
    koma_core::input::is_external_app_url(&url)
}

#[napi(ts_return_type = "WebNotificationResult | null")]
pub fn parse_web_notification_line(
    env: Env,
    koma_id: String,
    token: String,
    current_url: String,
    is_main_frame: bool,
    line: String,
) -> Result<JsUnknown> {
    let koma_id = koma_core::model::KomaId::from(koma_id);
    let result = koma_app::web_bridge::parse_web_notification_line(
        &koma_id,
        &token,
        &current_url,
        is_main_frame,
        &line,
    )
    .map(|payload| WebNotificationResult {
        koma_id: payload.koma_id.into_string(),
        title: payload.title,
        body: payload.body,
    });
    env.to_js_value(&result)
}

#[napi]
pub fn update_desktop_web_url(session_id: String, koma_id: String, url: String) -> Result<bool> {
    profile_lifecycle::update_web_url(&session_id, &koma_id, &url).map_err(Error::from_reason)
}

#[napi]
pub fn shutdown_desktop_session(session_id: String) -> bool {
    profile_lifecycle::shutdown_session(&session_id)
}
