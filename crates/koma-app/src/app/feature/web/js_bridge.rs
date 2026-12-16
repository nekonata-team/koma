//! JavaScript bridge assets, IIFE expression builders, and JSON result parsers for `WebViewRuntime`.

use koma_app::data::config::DEFAULT_VIMIUM_HINT_CHARACTERS;
use koma_core::model::{KomaId, VimiumOverride};
use koma_ipc::WEB_DOM_JS;
use makepad_micro_serde::*;

const WEB_READ_JS: &str = include_str!("../../../../assets/WebRead.js");
const WEB_NAVIGATION_JS: &str = include_str!("../../../../assets/WebNavigation.js");
const KOMA_API_JS: &str = include_str!("../../../../assets/KomaAPI.js");
const WEB_NAV_MARK: &str = "__KOMA_WEB_NAV__:";
const KOMA_API_MARK: &str = "__KOMA_API__:";

pub fn generate_bridge_token() -> Result<String, getrandom::Error> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes)?;
    Ok(format!("{:032x}", u128::from_ne_bytes(bytes)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebNavEvent {
    pub koma_id: KomaId,
    pub action: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub focused: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KomaApiEvent {
    FocusKoma {
        caller_koma_id: KomaId,
        target_koma_id: KomaId,
    },
    ShowToast {
        caller_koma_id: KomaId,
        message: String,
        severity: String,
    },
}

#[derive(DeJson)]
struct KomaApiMessage {
    action: String,
    #[rename(komaId)]
    koma_id: Option<String>,
    message: Option<String>,
    severity: Option<String>,
}

#[derive(DeJson)]
struct WebNavMessage {
    action: String,
    url: Option<String>,
    title: Option<String>,
    focused: Option<bool>,
}

pub fn format_markdown_link(title: Option<&str>, url: &str) -> String {
    let normalized: String = title
        .unwrap_or_default()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let label = if normalized.is_empty() {
        url.to_owned()
    } else {
        normalized.replace('[', "\\[").replace(']', "\\]")
    };
    format!("[{label}]({url})")
}

fn js_string(s: &str) -> String {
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

/// Builds a semicolon-free IIFE wrapping `WebDOM.js` for `cef.evaluate_javascript`.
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

pub fn build_koma_api_inject_expr(token: &str) -> String {
    let prefix = js_string(&format!("{KOMA_API_MARK}{token}:"));
    format!(
        "(() => {{\nif (window.top !== window) return false;\nconst emit = console.debug.bind(console);\nconst stringify = JSON.stringify;\nconst prefix = {prefix};\nconst komaAPITransport = {{ postMessage(msg) {{ emit(prefix + stringify(msg)); return Promise.resolve(); }} }};\n{KOMA_API_JS}\nreturn true;\n}})()"
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebNavigationConfig {
    pub enabled: bool,
    pub ignored_hosts: Vec<String>,
    pub hint_characters: String,
}

impl Default for WebNavigationConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            ignored_hosts: Vec::new(),
            hint_characters: DEFAULT_VIMIUM_HINT_CHARACTERS.to_string(),
        }
    }
}

fn web_navigation_configure_call(
    config: &WebNavigationConfig,
    vimium_override: VimiumOverride,
) -> String {
    let hosts = config
        .ignored_hosts
        .iter()
        .map(|h| js_string(h))
        .collect::<Vec<_>>()
        .join(",");
    let (paused, force_enabled) = match vimium_override {
        VimiumOverride::Disabled => (true, false),
        VimiumOverride::Enabled => (false, true),
        VimiumOverride::Inherit => (false, false),
    };
    let alphabet = js_string(&config.hint_characters);
    format!(
        "window.__komaWebNavigation?.configure({{ enabled: {}, alphabet: {alphabet}, reduceMotion: false, ignoredHosts: [{hosts}], paused: {paused}, forceEnabled: {force_enabled} }});",
        config.enabled
    )
}

pub fn build_web_navigation_configure_expr(
    config: &WebNavigationConfig,
    vimium_override: VimiumOverride,
) -> String {
    let configure = web_navigation_configure_call(config, vimium_override);
    format!("(() => {{\n{configure}\nreturn true;\n}})()")
}

pub fn build_web_navigation_inject_expr(
    token: &str,
    config: &WebNavigationConfig,
    vimium_override: VimiumOverride,
) -> String {
    let prefix = js_string(&format!("{WEB_NAV_MARK}{token}:"));
    let configure = web_navigation_configure_call(config, vimium_override);
    format!(
        "(() => {{\nif (window.top !== window) return false;\nconst emit = console.debug.bind(console);\nconst stringify = JSON.stringify;\nconst prefix = {prefix};\nglobalThis.__komaWebNavTransport = {{ postMessage(msg) {{ emit(prefix + stringify(msg)); }} }};\n{WEB_NAVIGATION_JS}\n{configure}\nreturn true;\n}})()"
    )
}

pub fn parse_web_nav_console_line(
    koma_id: &KomaId,
    token: &str,
    line: &str,
) -> Option<WebNavEvent> {
    if token.is_empty() {
        return None;
    }
    let payload = line
        .strip_prefix(WEB_NAV_MARK)?
        .strip_prefix(token)?
        .strip_prefix(':')?;
    parse_web_nav_event(koma_id, payload)
}

pub fn parse_koma_api_console_line(
    koma_id: &KomaId,
    token: &str,
    line: &str,
) -> Option<KomaApiEvent> {
    if token.is_empty() {
        return None;
    }
    let payload = line
        .strip_prefix(KOMA_API_MARK)?
        .strip_prefix(token)?
        .strip_prefix(':')?;
    parse_koma_api_event(koma_id, payload)
}

fn parse_web_nav_event(koma_id: &KomaId, payload: &str) -> Option<WebNavEvent> {
    let msg = WebNavMessage::deserialize_json(payload).ok()?;
    Some(WebNavEvent {
        koma_id: koma_id.clone(),
        action: msg.action,
        url: msg.url,
        title: msg.title,
        focused: msg.focused,
    })
}

fn parse_koma_api_event(koma_id: &KomaId, payload: &str) -> Option<KomaApiEvent> {
    let msg = KomaApiMessage::deserialize_json(payload).ok()?;
    match msg.action.as_str() {
        "koma.focus" => msg.koma_id.map(|target| KomaApiEvent::FocusKoma {
            caller_koma_id: koma_id.clone(),
            target_koma_id: target.into(),
        }),
        "toast.show" => {
            msg.message
                .filter(|m| !m.trim().is_empty())
                .map(|message| KomaApiEvent::ShowToast {
                    caller_koma_id: koma_id.clone(),
                    message,
                    severity: msg.severity.unwrap_or_else(|| "info".into()),
                })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vimium_override_sets_navigation_flags() {
        for (setting, paused, forced) in [
            (VimiumOverride::Inherit, false, false),
            (VimiumOverride::Enabled, false, true),
            (VimiumOverride::Disabled, true, false),
        ] {
            let script =
                build_web_navigation_configure_expr(&WebNavigationConfig::default(), setting);
            assert!(script.contains(&format!("paused: {paused}")));
            assert!(script.contains(&format!("forceEnabled: {forced}")));
        }
    }

    #[test]
    fn snapshot_expr_has_no_trailing_semicolon() {
        let expr = build_koma_snapshot_expr(None, false);
        let trimmed = expr.trim();
        assert!(!trimmed.ends_with(';'));
        assert!(trimmed.starts_with("(() => {"));
        assert!(trimmed.ends_with("})()"));
        assert!(trimmed.contains("komaSnapshot(null, undefined, true)"));

        let scoped = build_koma_snapshot_expr(Some("main"), true);
        assert!(scoped.contains("komaSnapshot(\"main\", undefined, false)"));

        for expr in [
            build_koma_read_expr(Some("@e1")),
            build_koma_text_expr(),
            build_koma_click_expr("#btn"),
            build_koma_fill_expr("input", "hello\nworld"),
            build_koma_press_expr("Enter"),
            build_koma_scroll_expr("down"),
            build_koma_api_inject_expr("0123456789abcdef0123456789abcdef"),
            build_web_navigation_inject_expr(
                "0123456789abcdef0123456789abcdef",
                &WebNavigationConfig::default(),
                VimiumOverride::Inherit,
            ),
            build_web_navigation_configure_expr(
                &WebNavigationConfig::default(),
                VimiumOverride::Disabled,
            ),
        ] {
            let t = expr.trim();
            assert!(!t.ends_with(';'));
            assert!(t.starts_with("(() => {"));
            assert!(t.ends_with("})()"));
        }
    }

    #[test]
    fn inject_scripts_enforce_top_window_and_embed_token_prefix() {
        let token = generate_bridge_token().unwrap();
        assert_eq!(token.len(), 32);
        assert!(token.chars().all(|c| c.is_ascii_hexdigit()));

        let nav = build_web_navigation_inject_expr(
            &token,
            &WebNavigationConfig::default(),
            VimiumOverride::Inherit,
        );
        assert!(nav.contains("if (window.top !== window) return false;"));
        assert!(nav.contains(&format!("\"__KOMA_WEB_NAV__:{token}:\"")));
        assert!(nav.contains(&format!("alphabet: \"{DEFAULT_VIMIUM_HINT_CHARACTERS}\"")));

        let api = build_koma_api_inject_expr(&token);
        assert!(api.contains("if (window.top !== window) return false;"));
        assert!(api.contains(&format!("\"__KOMA_API__:{token}:\"")));
    }

    #[test]
    fn bridge_token_auth_rejects_forged_or_mismatched_console_lines() {
        let token = generate_bridge_token().unwrap();
        let other = generate_bridge_token().unwrap();
        assert_ne!(token, other);

        let koma_id = KomaId::from("koma-1");

        let nav_payload = r#"{"action":"openKoma","url":"https://example.test/"}"#;
        let nav_valid = format!("__KOMA_WEB_NAV__:{token}:{nav_payload}");
        let nav_forged = format!("__KOMA_WEB_NAV__:{nav_payload}");
        let nav_wrong = format!("__KOMA_WEB_NAV__:{other}:{nav_payload}");
        assert_eq!(
            parse_web_nav_console_line(&koma_id, &token, &nav_valid),
            Some(WebNavEvent {
                koma_id: koma_id.clone(),
                action: "openKoma".into(),
                url: Some("https://example.test/".into()),
                title: None,
                focused: None,
            })
        );
        assert!(parse_web_nav_console_line(&koma_id, &token, &nav_forged).is_none());
        assert!(parse_web_nav_console_line(&koma_id, &token, &nav_wrong).is_none());
        assert!(parse_web_nav_console_line(&koma_id, "", &nav_forged).is_none());

        let api_payload = r#"{"action":"koma.focus","komaId":"koma-2"}"#;
        let api_valid = format!("__KOMA_API__:{token}:{api_payload}");
        let api_forged = format!("__KOMA_API__:{api_payload}");
        let api_wrong = format!("__KOMA_API__:{other}:{api_payload}");
        assert_eq!(
            parse_koma_api_console_line(&koma_id, &token, &api_valid),
            Some(KomaApiEvent::FocusKoma {
                caller_koma_id: koma_id.clone(),
                target_koma_id: KomaId::from("koma-2"),
            })
        );
        assert!(parse_koma_api_console_line(&koma_id, &token, &api_forged).is_none());
        assert!(parse_koma_api_console_line(&koma_id, &token, &api_wrong).is_none());
        assert!(parse_koma_api_console_line(&koma_id, "", &api_forged).is_none());
    }

    #[test]
    fn parses_copy_markdown_link_and_formats_label() {
        let token = generate_bridge_token().unwrap();
        let koma_id = KomaId::from("koma-1");
        let payload = r#"{"action":"copyMarkdownLink","title":"Example [Page]\n Title ","url":"https://example.test/"}"#;
        let line = format!("__KOMA_WEB_NAV__:{token}:{payload}");
        let ev = parse_web_nav_console_line(&koma_id, &token, &line).unwrap();
        assert_eq!(ev.action, "copyMarkdownLink");
        assert_eq!(
            format_markdown_link(ev.title.as_deref(), ev.url.as_deref().unwrap()),
            "[Example \\[Page\\] Title](https://example.test/)"
        );
        assert_eq!(
            format_markdown_link(Some("   "), "https://example.test/"),
            "[https://example.test/](https://example.test/)"
        );

        let cmd_payload =
            r#"{"action":"commandOpenKoma","url":"https://example.test/next","focused":true}"#;
        let cmd_line = format!("__KOMA_WEB_NAV__:{token}:{cmd_payload}");
        let cmd_ev = parse_web_nav_console_line(&koma_id, &token, &cmd_line).unwrap();
        assert_eq!(cmd_ev.action, "commandOpenKoma");
        assert_eq!(cmd_ev.focused, Some(true));
    }
}
