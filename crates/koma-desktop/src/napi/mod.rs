#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string bindings require owned String"
)]

mod profile;
mod terminal;

use crate::{contract, platform};
use napi::{Env, Error, JsUnknown, Result};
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
