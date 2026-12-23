use koma_app::data::config::Config;
use koma_core::model::{KomaId, ProfileId};

pub const PROTOCOL_VERSION: u32 = 1;
pub const MAX_PING_LEN: usize = 1024;
pub const MAX_KOMA_ID_LEN: usize = 64;

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopInfo {
    pub app_name: String,
    pub version: String,
    pub protocol_version: u32,
    pub platform: String,
    pub default_gap: f64,
    pub default_radius: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PingResult {
    pub echo: String,
    pub protocol_version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ValidateIdResult {
    pub valid: bool,
    pub normalized: Option<String>,
    pub reason: Option<String>,
}

pub fn desktop_info(platform: &str) -> DesktopInfo {
    let defaults = Config::default();
    DesktopInfo {
        app_name: "Koma".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        protocol_version: PROTOCOL_VERSION,
        platform: platform.to_owned(),
        default_gap: defaults.koma_gap,
        default_radius: defaults.koma_radius,
    }
}

pub fn ping(message: &str) -> Result<PingResult, String> {
    if message.is_empty() {
        return Err("ping message must not be empty".to_owned());
    }
    if message.len() > MAX_PING_LEN {
        return Err(format!(
            "ping message exceeds max length of {MAX_PING_LEN} bytes"
        ));
    }
    Ok(PingResult {
        echo: message.to_owned(),
        protocol_version: PROTOCOL_VERSION,
    })
}

pub fn validate_profile_id(raw: &str) -> ValidateIdResult {
    match ProfileId::parse(raw) {
        Ok(id) => ValidateIdResult {
            valid: true,
            normalized: Some(id.as_str().to_owned()),
            reason: None,
        },
        Err(reason) => ValidateIdResult {
            valid: false,
            normalized: None,
            reason: Some(reason),
        },
    }
}

pub fn validate_koma_id(raw: &str) -> ValidateIdResult {
    let trimmed = raw.trim();
    let valid = (1..=MAX_KOMA_ID_LEN).contains(&trimmed.len())
        && trimmed.as_bytes()[0].is_ascii_alphanumeric()
        && trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if valid {
        let id = KomaId::from(trimmed);
        ValidateIdResult {
            valid: true,
            normalized: Some(id.into_string()),
            reason: None,
        }
    } else {
        ValidateIdResult {
            valid: false,
            normalized: None,
            reason: Some(
                "KomaId must be 1–64 ASCII letters, digits, hyphens, or underscores, starting with a letter or digit"
                    .to_owned(),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_info_reports_protocol_and_version() {
        let info = desktop_info("macos");
        assert_eq!(info.app_name, "Koma");
        assert_eq!(info.protocol_version, PROTOCOL_VERSION);
        assert_eq!(info.platform, "macos");
        assert!(!info.version.is_empty());
    }

    #[test]
    fn ping_rejects_empty_and_oversized_messages() {
        assert!(ping("").is_err());
        let too_long = "a".repeat(MAX_PING_LEN + 1);
        assert!(ping(&too_long).is_err());
        let ok = ping("hello").expect("valid ping should succeed");
        assert_eq!(ok.echo, "hello");
        assert_eq!(ok.protocol_version, PROTOCOL_VERSION);
    }

    #[test]
    fn validate_profile_id_uses_koma_core_rules() {
        let ok = validate_profile_id(" Work-1 ");
        assert!(ok.valid);
        assert_eq!(ok.normalized.as_deref(), Some("work-1"));

        let bad = validate_profile_id("private");
        assert!(!bad.valid);
        assert!(bad.reason.is_some());
    }

    #[test]
    fn validate_koma_id_enforces_safe_identifier_format() {
        let ok = validate_koma_id("koma_1-abc");
        assert!(ok.valid);
        assert_eq!(ok.normalized.as_deref(), Some("koma_1-abc"));

        for invalid in ["", "../etc", "koma id", "-leading", &"x".repeat(65)] {
            let res = validate_koma_id(invalid);
            assert!(!res.valid, "expected '{invalid}' to be rejected");
        }
    }
}
