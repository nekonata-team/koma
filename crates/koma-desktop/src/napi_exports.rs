#![expect(
    clippy::needless_pass_by_value,
    reason = "napi-derive JS string bindings require owned String"
)]

use napi::{Error, Result};
use napi_derive::napi;

use crate::{contract, platform};

#[napi(object)]
pub struct DesktopInfo {
    pub app_name: String,
    pub version: String,
    pub protocol_version: u32,
    pub platform: String,
    pub default_gap: f64,
    pub default_radius: f64,
}

#[napi(object)]
pub struct PingResult {
    pub echo: String,
    pub protocol_version: u32,
}

#[napi(object)]
pub struct ValidateIdResult {
    pub valid: bool,
    pub normalized: Option<String>,
    pub reason: Option<String>,
}

#[napi]
pub fn desktop_info() -> DesktopInfo {
    let info = contract::desktop_info(platform::platform_name());
    DesktopInfo {
        app_name: info.app_name,
        version: info.version,
        protocol_version: info.protocol_version,
        platform: info.platform,
        default_gap: info.default_gap,
        default_radius: info.default_radius,
    }
}

#[napi]
pub fn ping(message: String) -> Result<PingResult> {
    let result = contract::ping(&message).map_err(Error::from_reason)?;
    Ok(PingResult {
        echo: result.echo,
        protocol_version: result.protocol_version,
    })
}

#[napi]
pub fn validate_profile_id(raw: String) -> ValidateIdResult {
    let result = contract::validate_profile_id(&raw);
    ValidateIdResult {
        valid: result.valid,
        normalized: result.normalized,
        reason: result.reason,
    }
}

#[napi]
pub fn validate_koma_id(raw: String) -> ValidateIdResult {
    let result = contract::validate_koma_id(&raw);
    ValidateIdResult {
        valid: result.valid,
        normalized: result.normalized,
        reason: result.reason,
    }
}
