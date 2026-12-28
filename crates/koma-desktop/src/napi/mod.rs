#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string bindings require owned String"
)]

mod profile;
mod terminal;

use crate::{contract, platform};
use napi::bindgen_prelude::Uint8Array;
use napi::{Env, Error, JsObject, JsUnknown, Result};
use napi_derive::napi;

#[napi(ts_return_type = "DesktopInfo")]
pub fn desktop_info(env: Env) -> Result<JsUnknown> {
    env.to_js_value(&contract::desktop_info(platform::platform_name()))
}

#[napi(ts_return_type = "PingResult")]
pub fn ping(env: Env, message: String) -> Result<JsUnknown> {
    env.to_js_value(&contract::ping(&message).map_err(Error::from_reason)?)
}

#[napi(ts_return_type = "ValidateIdResult")]
pub fn validate_profile_id(env: Env, raw: String) -> Result<JsUnknown> {
    env.to_js_value(&contract::validate_profile_id(&raw))
}

#[napi(ts_return_type = "ValidateIdResult")]
pub fn validate_koma_id(env: Env, raw: String) -> Result<JsUnknown> {
    env.to_js_value(&contract::validate_koma_id(&raw))
}

#[napi]
pub fn install_alt_scroll_monitor(native_view_handle: Uint8Array) -> bool {
    platform::alt_scroll::install(native_view_handle.as_ref())
}

#[napi]
pub fn set_alt_scroll_monitor_enabled(enabled: bool) {
    platform::alt_scroll::set_enabled(enabled);
}

#[napi(ts_return_type = "Promise<number | null>")]
pub fn next_alt_scroll_delta(env: Env) -> Result<JsObject> {
    let (deferred, promise) = env.create_deferred()?;
    platform::alt_scroll::next_delta(move |delta| {
        deferred.resolve(move |env| env.to_js_value(&delta));
    });
    Ok(promise)
}

#[napi]
pub fn uninstall_alt_scroll_monitor() {
    platform::alt_scroll::uninstall();
}
