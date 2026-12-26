//! Pure Rust Web bridge helpers shared with the Electron desktop host:
//! local HTML URL validation, Koma API gating, and notification payload verification.

use std::collections::HashMap;

use koma_core::model::KomaId;
use koma_ipc::protocol::{IpcPayload, IpcResponse, WebReadData, WebSnapshotData};
use koma_ipc::WEB_DOM_JS;
use serde::Deserialize;

const WEB_READ_JS: &str = include_str!("../assets/WebRead.js");

const NOTIFICATION_MARK: &str = "__KOMA_WEB_NOTIFICATION__:";
const MAX_NOTIFICATION_PAYLOAD_BYTES: usize = 4_096;

pub use koma_core::input::is_local_html_url;

/// Validates that enabling Koma API is only allowed on local `.html` / `.htm` URLs.
pub fn validate_koma_api_url(enabled: bool, url: &str) -> Result<(), String> {
    if enabled && !is_local_html_url(url) {
        return Err("--koma-api requires a local .html or .htm file".into());
    }
    Ok(())
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct KomaApiEntry {
    enabled: bool,
    permitted_url: Option<String>,
}

/// Tracks per-Koma Koma API permission and revokes it upon navigation away from the permitted URL.
#[derive(Debug, Default)]
pub struct KomaApiGate {
    entries: HashMap<KomaId, KomaApiEntry>,
}

impl KomaApiGate {
    pub fn enable(&mut self, koma_id: &KomaId, url: &str) -> Result<(), String> {
        validate_koma_api_url(true, url)?;
        self.entries.insert(
            koma_id.clone(),
            KomaApiEntry {
                enabled: true,
                permitted_url: Some(url.to_owned()),
            },
        );
        Ok(())
    }

    pub fn disable(&mut self, koma_id: &KomaId) {
        self.entries.remove(koma_id);
    }

    /// Revokes Koma API permission if the main frame navigates away from the permitted URL.
    pub fn on_navigate(&mut self, koma_id: &KomaId, new_url: &str) {
        if let Some(entry) = self.entries.get(koma_id) {
            if entry.permitted_url.as_deref() != Some(new_url) {
                self.entries.remove(koma_id);
            }
        }
    }

    /// Returns `true` only when called from the main frame of a Koma whose current URL
    /// matches the explicitly permitted local HTML URL.
    pub fn can_invoke(&self, koma_id: &KomaId, current_url: &str, is_main_frame: bool) -> bool {
        if !is_main_frame || !is_local_html_url(current_url) {
            return false;
        }
        self.entries.get(koma_id).is_some_and(|entry| {
            entry.enabled && entry.permitted_url.as_deref() == Some(current_url)
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebNotificationPayload {
    pub koma_id: KomaId,
    pub title: String,
    pub body: String,
}

#[derive(Deserialize)]
struct RawNotificationMessage {
    origin: String,
    title: String,
    #[serde(default)]
    body: Option<String>,
}

/// Parses and validates a Web Notification console payload against the view token,
/// top-level frame requirement, and `http(s)` origin.
pub fn parse_web_notification_line(
    koma_id: &KomaId,
    token: &str,
    current_url: &str,
    is_main_frame: bool,
    line: &str,
) -> Option<WebNotificationPayload> {
    if !is_main_frame || token.is_empty() {
        return None;
    }
    let payload = line
        .strip_prefix(NOTIFICATION_MARK)?
        .strip_prefix(token)?
        .strip_prefix(':')?;
    if payload.len() > MAX_NOTIFICATION_PAYLOAD_BYTES {
        return None;
    }
    let msg: RawNotificationMessage = serde_json::from_str(payload).ok()?;
    let (raw_scheme, rest) = current_url.split_once("://")?;
    let scheme = raw_scheme.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "https" | "http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    let raw_host = authority
        .rsplit('@')
        .next()
        .filter(|host| !host.is_empty())?;
    let host_lower = raw_host.to_ascii_lowercase();
    let default_port = if scheme == "https" { ":443" } else { ":80" };
    let host = host_lower.strip_suffix(default_port).unwrap_or(&host_lower);
    if msg.origin != format!("{scheme}://{host}") {
        return None;
    }
    let title = clean_notification_text(&msg.title, 120);
    let body = clean_notification_text(msg.body.as_deref().unwrap_or(""), 360);
    Some(WebNotificationPayload {
        koma_id: koma_id.clone(),
        title: if title.is_empty() {
            host.into()
        } else {
            format!("{host} — {title}")
        },
        body,
    })
}

fn clean_notification_text(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

pub fn js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '<' => out.push_str("\\u003c"),
            '>' => out.push_str("\\u003e"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Builds a semicolon-free IIFE wrapping `WebDOM.js` for Web page evaluation.
pub fn build_koma_snapshot_expr(within: Option<&str>, full: bool) -> String {
    let scope = within.map(js_string).unwrap_or_else(|| "null".into());
    let interactive_only = if full { "false" } else { "true" };
    format!(
        "(() => {{\n{WEB_DOM_JS}\nreturn window.__komaWebDOM.komaSnapshot({scope}, undefined, {interactive_only});\n}})()"
    )
}

pub fn build_koma_read_expr(within: Option<&str>) -> String {
    let scope = within.map(js_string).unwrap_or_else(|| "null".into());
    format!(
        "(() => {{\nif (!window.__komaWebDOM) {{\n{WEB_DOM_JS}\n}}\nif (!globalThis.komaWebRead) {{\n{WEB_READ_JS}\n}}\ntry {{\n  const r = globalThis.komaWebRead.read({scope});\n  return {{ ok: true, markdown: r.markdown, title: r.title, url: r.url }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

pub fn build_koma_text_expr() -> String {
    format!(
        "(() => {{\nif (!globalThis.komaWebRead) {{\n{WEB_READ_JS}\n}}\ntry {{\n  return {{ ok: true, text: globalThis.komaWebRead.text() }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

pub fn build_koma_click_expr(target: &str) -> String {
    let t = js_string(target);
    format!(
        "(() => {{\nif (!window.__komaWebDOM) {{\n{WEB_DOM_JS}\n}}\ntry {{\n  const el = window.__komaWebDOM.komaResolveTarget({t});\n  if (!el) return {{ ok: false, error: 'Target not found: ' + {t} }};\n  el.scrollIntoView({{ block: 'center', inline: 'center' }});\n  el.click();\n  return {{ ok: true }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

pub fn build_koma_fill_expr(target: &str, text: &str) -> String {
    let t = js_string(target);
    let v = js_string(text);
    format!(
        "(() => {{\nif (!window.__komaWebDOM) {{\n{WEB_DOM_JS}\n}}\ntry {{\n  const el = window.__komaWebDOM.komaResolveTarget({t});\n  if (!el) return {{ ok: false, error: 'Target not found: ' + {t} }};\n  el.focus();\n  window.__komaWebDOM.komaSetValue(el, {v});\n  window.__komaWebDOM.komaDispatchInput(el);\n  return {{ ok: true }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

pub fn build_koma_press_expr(key: &str) -> String {
    let k = js_string(key);
    format!(
        "(() => {{\ntry {{\n  const parts = {k}.split('+').map(s => s.trim()).filter(Boolean);\n  if (!parts.length) return {{ ok: false, error: 'Key must not be empty' }};\n  const rawKey = parts.pop();\n  const mods = {{ ctrlKey: false, altKey: false, shiftKey: false, metaKey: false }};\n  for (const m of parts) {{\n    const low = m.toLowerCase();\n    if (low === 'ctrl' || low === 'control') mods.ctrlKey = true;\n    else if (low === 'alt' || low === 'opt' || low === 'option') mods.altKey = true;\n    else if (low === 'shift') mods.shiftKey = true;\n    else if (low === 'meta' || low === 'cmd' || low === 'super') mods.metaKey = true;\n    else return {{ ok: false, error: 'Unknown modifier: ' + m }};\n  }}\n  const keyMap = {{ enter: 'Enter', esc: 'Escape', escape: 'Escape', tab: 'Tab', space: ' ', backspace: 'Backspace', delete: 'Delete', home: 'Home', end: 'End', pageup: 'PageUp', pagedown: 'PageDown', arrowup: 'ArrowUp', arrowdown: 'ArrowDown', arrowleft: 'ArrowLeft', arrowright: 'ArrowRight', up: 'ArrowUp', down: 'ArrowDown', left: 'ArrowLeft', right: 'ArrowRight' }};\n  const key = keyMap[rawKey.toLowerCase()] ?? rawKey;\n  const el = document.activeElement || document.body || document.documentElement;\n  if (!el) return {{ ok: false, error: 'No active element' }};\n  const init = {{ key, bubbles: true, cancelable: true, ...mods }};\n  const notCancelled = el.dispatchEvent(new KeyboardEvent('keydown', init));\n  if (notCancelled && key === 'Enter' && !mods.ctrlKey && !mods.altKey && !mods.metaKey) {{\n    if (el.tagName === 'INPUT' && el.form) {{\n      el.form.requestSubmit ? el.form.requestSubmit() : el.form.submit();\n    }} else if (el.tagName === 'A' || el.tagName === 'BUTTON' || el.getAttribute('role') === 'button') {{\n      el.click();\n    }}\n  }}\n  el.dispatchEvent(new KeyboardEvent('keyup', init));\n  return {{ ok: true }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

pub fn build_koma_scroll_expr(target: &str) -> String {
    let t = js_string(target.trim());
    format!(
        "(() => {{\nif (!window.__komaWebDOM) {{\n{WEB_DOM_JS}\n}}\ntry {{\n  const raw = {t};\n  const low = raw.toLowerCase();\n  if (!raw || low === 'down') {{ window.scrollBy(0, Math.round(window.innerHeight * 0.8)); return {{ ok: true }}; }}\n  if (low === 'up') {{ window.scrollBy(0, -Math.round(window.innerHeight * 0.8)); return {{ ok: true }}; }}\n  if (low === 'top') {{ window.scrollTo(0, 0); return {{ ok: true }}; }}\n  if (low === 'bottom') {{ window.scrollTo(0, document.documentElement.scrollHeight); return {{ ok: true }}; }}\n  if (/^[+-]?\\d+$/.test(raw)) {{ window.scrollBy(0, Number(raw)); return {{ ok: true }}; }}\n  const el = window.__komaWebDOM.komaResolveTarget(raw);\n  if (!el) return {{ ok: false, error: 'Scroll target not found: ' + raw }};\n  el.scrollIntoView({{ block: 'center', inline: 'center' }});\n  return {{ ok: true }};\n}} catch (e) {{\n  return {{ ok: false, error: String(e && e.message ? e.message : e) }};\n}}\n}})()"
    )
}

#[derive(Deserialize)]
struct SnapshotResult {
    ok: bool,
    snapshot: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct ReadResult {
    ok: bool,
    markdown: Option<String>,
    title: Option<String>,
    url: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct TextResult {
    ok: bool,
    text: Option<String>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct ActionResult {
    ok: bool,
    error: Option<String>,
}

pub fn parse_snapshot_response(koma_id: KomaId, val: &str) -> IpcResponse {
    match serde_json::from_str::<SnapshotResult>(val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::WebSnapshot(WebSnapshotData {
            koma_id: koma_id.into_string(),
            snapshot: res.snapshot,
        })),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Snapshot failed".into())),
        Err(e) => IpcResponse::err(format!("Snapshot parse failed: {e:?}")),
    }
}

pub fn parse_read_response(koma_id: KomaId, val: &str) -> IpcResponse {
    match serde_json::from_str::<ReadResult>(val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::WebRead(WebReadData {
            koma_id: koma_id.into_string(),
            markdown: res.markdown,
            title: res.title,
            url: res.url,
        })),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Read failed".into())),
        Err(e) => IpcResponse::err(format!("Read parse failed: {e:?}")),
    }
}

pub fn parse_text_response(koma_id: KomaId, val: &str) -> IpcResponse {
    match serde_json::from_str::<TextResult>(val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::Text {
            koma_id: koma_id.into_string(),
            text: res.text.unwrap_or_default(),
        }),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Text failed".into())),
        Err(e) => IpcResponse::err(format!("Text parse failed: {e:?}")),
    }
}

pub fn parse_action_response(koma_id: KomaId, val: &str) -> IpcResponse {
    match serde_json::from_str::<ActionResult>(val) {
        Ok(res) if res.ok => IpcResponse::Ok(IpcPayload::KomaId {
            koma_id: koma_id.into_string(),
        }),
        Ok(res) => IpcResponse::err(res.error.unwrap_or_else(|| "Action failed".into())),
        Err(e) => IpcResponse::err(format!("Action parse failed: {e:?}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_html_url_validation_rejects_remote_and_non_html() {
        assert!(is_local_html_url("file:///tmp/dashboard.html"));
        assert!(is_local_html_url("FILE:///tmp/index.HTM?tab=1#top"));
        assert!(!is_local_html_url("https://example.com/index.html"));
        assert!(!is_local_html_url("file:///tmp/secret.txt"));
        assert!(validate_koma_api_url(true, "https://example.com/").is_err());
        assert!(validate_koma_api_url(false, "https://example.com/").is_ok());
    }

    #[test]
    fn koma_api_gate_rejects_unpermitted_subframe_and_post_navigation() {
        let mut gate = KomaApiGate::default();
        let id = KomaId::from("web-1");
        let allowed = "file:///tmp/allowed.html";
        let other = "file:///tmp/other.html";

        assert!(!gate.can_invoke(&id, allowed, true));

        gate.enable(&id, allowed).unwrap();
        assert!(gate.can_invoke(&id, allowed, true));
        assert!(!gate.can_invoke(&id, allowed, false));
        assert!(!gate.can_invoke(&id, other, true));

        gate.on_navigate(&id, other);
        assert!(!gate.can_invoke(&id, other, true));
        assert!(!gate.can_invoke(&id, allowed, true));
    }

    #[test]
    fn notification_parser_enforces_token_frame_and_origin() {
        let id = KomaId::from("web-1");
        let token = "0123456789abcdef0123456789abcdef";
        let payload = r#"{"origin":"https://app.test:8443","title":"Done\u000a","body":"OK"}"#;
        let line = format!("{NOTIFICATION_MARK}{token}:{payload}");
        let url = "https://user@app.test:8443/page";

        assert!(parse_web_notification_line(&id, "wrong", url, true, &line).is_none());
        assert!(parse_web_notification_line(&id, token, url, false, &line).is_none());
        assert!(
            parse_web_notification_line(&id, token, "https://evil.test/", true, &line).is_none()
        );
        assert!(
            parse_web_notification_line(&id, token, "file:///tmp/a.html", true, &line).is_none()
        );

        let parsed = parse_web_notification_line(&id, token, url, true, &line).unwrap();
        assert_eq!(parsed.title, "app.test:8443 — Done");
        assert_eq!(parsed.body, "OK");

        let no_body_line = format!(
            r#"{NOTIFICATION_MARK}{token}:{{"origin":"https://app.test:8443","title":"Alert"}}"#
        );
        let parsed_no_body =
            parse_web_notification_line(&id, token, url, true, &no_body_line).unwrap();
        assert_eq!(parsed_no_body.body, "");

        let default_port_line = format!(
            r#"{NOTIFICATION_MARK}{token}:{{"origin":"https://app.test","title":"Hi","body":""}}"#
        );
        let parsed_default_port = parse_web_notification_line(
            &id,
            token,
            "HTTPS://App.Test:443/page",
            true,
            &default_port_line,
        )
        .unwrap();
        assert_eq!(parsed_default_port.title, "app.test — Hi");
    }
}
