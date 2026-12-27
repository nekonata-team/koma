//! Omnibox / Open Koma input parser (pure Rust, UI-free).

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Brave,
}

impl SearchEngine {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "duckduckgo" => Ok(Self::DuckDuckGo),
            "google" => Ok(Self::Google),
            "brave" => Ok(Self::Brave),
            other => Err(format!(
                "Unknown search_engine '{other}' (expected: duckduckgo, google, brave)"
            )),
        }
    }

    pub fn search_url(self, encoded_query: &str) -> String {
        match self {
            Self::DuckDuckGo => format!("https://duckduckgo.com/?q={encoded_query}"),
            Self::Google => format!("https://www.google.com/search?q={encoded_query}"),
            Self::Brave => format!("https://search.brave.com/search?q={encoded_query}"),
        }
    }
}

pub fn search_engine_url(engine: SearchEngine, query: &str) -> String {
    let encoded = percent_encode(query, false);
    engine.search_url(&encoded)
}

fn is_local_file_url(url: &str) -> bool {
    let Some((scheme, path)) = url.split_once("://") else {
        return false;
    };
    let Some((host, path)) = path.split_once('/') else {
        return false;
    };
    scheme.eq_ignore_ascii_case("file")
        && (host.is_empty() || host.eq_ignore_ascii_case("localhost"))
        && !path.starts_with(['/', '\\'])
}

/// Only local HTML documents are eligible for the opt-in Koma API.
pub fn is_local_html_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let path_part = lower.split(['?', '#']).next().unwrap_or("");
    is_local_file_url(url) && (path_part.ends_with(".html") || path_part.ends_with(".htm"))
}

const SUPPORTED_NAVIGATION_SCHEMES: &[&str] =
    &["http", "https", "about", "data", "blob", "view-source"];

const BLOCKED_EXTERNAL_SCHEMES: &[&str] = &[
    "http",
    "https",
    "file",
    "javascript",
    "vbscript",
    "data",
    "blob",
    "filesystem",
    "about",
    "chrome",
    "chrome-extension",
    "devtools",
    "electron",
    "view-source",
    "ws",
    "wss",
];

fn extract_rfc3986_scheme(s: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = s.split_once(':')?;
    let mut bytes = scheme.bytes();
    let first = bytes.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    if !bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.')) {
        return None;
    }
    Some((scheme, rest))
}

pub fn is_supported_navigation_scheme(raw_url: &str) -> bool {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() || trimmed == "about:blank" || trimmed == "about:srcdoc" {
        return true;
    }
    if is_local_file_url(trimmed) {
        return true;
    }
    let Some((scheme, rest)) = extract_rfc3986_scheme(trimmed) else {
        return false;
    };
    let lower = scheme.to_ascii_lowercase();
    if !SUPPORTED_NAVIGATION_SCHEMES.contains(&lower.as_str()) {
        return false;
    }
    if matches!(lower.as_str(), "http" | "https") {
        let Some(after) = rest.strip_prefix("//") else {
            return false;
        };
        let authority = after.split(['/', '?', '#']).next().unwrap_or("");
        return !authority.is_empty()
            && !authority
                .chars()
                .any(|c| c.is_whitespace() || c.is_control());
    }
    true
}

pub fn is_external_app_url(url: &str) -> bool {
    if url.is_empty() || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    let Some((scheme, _)) = extract_rfc3986_scheme(url) else {
        return false;
    };
    let lower = scheme.to_ascii_lowercase();
    !BLOCKED_EXTERNAL_SCHEMES.contains(&lower.as_str())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum KomaInput {
    Terminal {
        cwd: Option<String>,
        command: Option<String>,
    },
    Web {
        url: String,
        label: String,
    },
}

pub fn expand_tilde(path: &str, home_dir: Option<&str>) -> String {
    let Some(home) = home_dir.filter(|h| !h.is_empty()) else {
        return path.to_string();
    };
    let home = home.trim_end_matches('/');
    if path == "~" {
        home.to_string()
    } else if let Some(rest) = path.strip_prefix("~/") {
        format!("{home}/{rest}")
    } else {
        path.to_string()
    }
}

pub fn parse_run_command(raw: &str) -> Result<Option<&str>, String> {
    let trimmed = raw.trim();
    let Some(rest) = trimmed.strip_prefix(":run") else {
        return Ok(None);
    };
    if !rest.is_empty() && !rest.chars().next().is_some_and(char::is_whitespace) {
        return Ok(None);
    }
    let cmd = rest.trim();
    if cmd.is_empty() {
        return Err("Missing command for :run".into());
    }
    Ok(Some(cmd))
}

pub fn parse_open_koma_input(raw: &str, home_dir: Option<&str>) -> Result<KomaInput, String> {
    parse_open_koma_input_with_engine(raw, home_dir, SearchEngine::default())
}

pub fn parse_open_koma_input_with_engine(
    raw: &str,
    home_dir: Option<&str>,
    engine: SearchEngine,
) -> Result<KomaInput, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty input".into());
    }

    if parse_run_command(trimmed)?.is_some() {
        return Err(":run cannot open a Koma".into());
    }

    if let Some((cwd, command)) = parse_terminal_command(trimmed, home_dir) {
        return Ok(KomaInput::Terminal { cwd, command });
    }

    let (url, label) = resolve_web_url_with_engine(trimmed, home_dir, engine)?;
    Ok(KomaInput::Web { url, label })
}

pub fn resolve_web_url(raw: &str, home_dir: Option<&str>) -> Result<(String, String), String> {
    resolve_web_url_with_engine(raw, home_dir, SearchEngine::default())
}

pub fn resolve_web_url_with_engine(
    raw: &str,
    home_dir: Option<&str>,
    engine: SearchEngine,
) -> Result<(String, String), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Empty URL".into());
    }

    if has_explicit_scheme(trimmed) {
        if !is_supported_navigation_scheme(trimmed) && !is_external_app_url(trimmed) {
            return Err("Invalid URL or unsupported protocol".into());
        }
        let url = trimmed.to_string();
        let label = derive_url_label(&url);
        return Ok((url, label));
    }

    if matches!(
        trimmed.as_bytes(),
        [b'A'..=b'Z' | b'a'..=b'z', b':', b'/' | b'\\', ..]
    ) {
        let path = percent_encode(&trimmed[2..].replace('\\', "/"), true);
        let url = format!("file:///{}:{path}", &trimmed[..1]);
        let label = derive_url_label(&url);
        return Ok((url, label));
    }

    if trimmed == "~" || trimmed.starts_with("~/") || trimmed.starts_with('/') {
        let expanded = expand_tilde(trimmed, home_dir);
        let encoded_path = percent_encode(&expanded, true);
        let url = format!("file://{encoded_path}");
        let label = derive_url_label(&url);
        return Ok((url, label));
    }

    if !trimmed.chars().any(char::is_whitespace) {
        if let Some((host, has_port)) = extract_host_and_port(trimmed) {
            if is_probable_host(&host, has_port) {
                let scheme = if is_local_host(&host) || has_port {
                    "http"
                } else {
                    "https"
                };
                let url = format!("{scheme}://{trimmed}");
                let label = derive_url_label(&url);
                return Ok((url, label));
            }
        }
    }

    let encoded = percent_encode(trimmed, false);
    let url = engine.search_url(&encoded);
    let label = truncate_label(trimmed, 24);
    Ok((url, label))
}

pub fn derive_url_label(url: &str) -> String {
    if let Some(path) = url.strip_prefix("file://") {
        let file_name = path.rsplit('/').find(|seg| !seg.is_empty()).unwrap_or(path);
        return truncate_label(file_name, 24);
    }

    let without_scheme = url.split_once("://").map(|(_, rest)| rest).unwrap_or(url);
    let host_port = without_scheme
        .split(['/', '?', '#'])
        .next()
        .unwrap_or(without_scheme);
    let host = host_port.strip_prefix("www.").unwrap_or(host_port);
    if host.is_empty() {
        truncate_label(url, 24)
    } else {
        truncate_label(host, 24)
    }
}

fn is_windows_drive_path(token: &str) -> bool {
    let bytes = token.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

fn is_path_like(token: &str) -> bool {
    token == "~"
        || token.starts_with("~/")
        || token.starts_with("~\\")
        || token.starts_with('/')
        || token == "."
        || token == ".."
        || token.starts_with("./")
        || token.starts_with(".\\")
        || token.starts_with("../")
        || token.starts_with("..\\")
        || is_windows_drive_path(token)
}

fn split_first_token(s: &str) -> Option<(String, &str)> {
    let s = s.trim_start();
    if s.is_empty() {
        return None;
    }
    if let Some(rest) = s.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return Some((rest[..end].to_string(), rest[end + 1..].trim_start()));
        }
    }
    let idx = s.find(char::is_whitespace).unwrap_or(s.len());
    Some((s[..idx].to_string(), s[idx..].trim_start()))
}

fn parse_terminal_command(
    trimmed: &str,
    home_dir: Option<&str>,
) -> Option<(Option<String>, Option<String>)> {
    let rest = trimmed
        .strip_prefix(":terminal")
        .or_else(|| trimmed.strip_prefix(":term"))?;
    if rest.is_empty() {
        return Some((None, None));
    }
    if !rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    let body = rest.trim();
    if body.is_empty() {
        return Some((None, None));
    }
    let (first, tail) = split_first_token(body)?;
    if is_path_like(&first) {
        let cwd = Some(expand_tilde(&first, home_dir));
        let command = (!tail.is_empty()).then(|| tail.to_string());
        Some((cwd, command))
    } else {
        Some((None, Some(body.to_string())))
    }
}

fn has_explicit_scheme(s: &str) -> bool {
    let Some((scheme, rest)) = extract_rfc3986_scheme(s) else {
        return false;
    };
    let lower = scheme.to_ascii_lowercase();
    if BLOCKED_EXTERNAL_SCHEMES.contains(&lower.as_str())
        || matches!(lower.as_str(), "mailto" | "tel")
    {
        return true;
    }
    // App callbacks can use scheme:/path or scheme:?code=… without an authority.
    // Never send their query or fragment to search, even for malformed URLs.
    if rest.starts_with('/') {
        return scheme.len() > 1 || rest.starts_with("//"); // C:/path is a drive path.
    }
    if rest.starts_with('\\') {
        return false;
    }
    let Some((path, _)) = rest.split_once(['?', '#']) else {
        return false;
    };
    let port = path.split('/').next().unwrap_or("");
    let host_port = !port.is_empty() && port.bytes().all(|c| c.is_ascii_digit());
    !host_port && !path.chars().any(char::is_whitespace)
}

fn extract_host_and_port(s: &str) -> Option<(String, bool)> {
    let authority = s.split(['/', '?', '#']).next()?;
    if authority.is_empty() {
        return None;
    }

    if let Some(rest) = authority.strip_prefix('[') {
        let (addr, tail) = rest.split_once(']')?;
        if tail.is_empty() {
            return Some((addr.to_string(), false));
        }
        let port = tail.strip_prefix(':')?;
        if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return Some((addr.to_string(), true));
        }
        return None;
    }

    if let Some((host, port)) = authority.rsplit_once(':') {
        if !host.is_empty() && !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) {
            return Some((host.to_string(), true));
        }
        return None;
    }

    Some((authority.to_string(), false))
}

fn is_probable_host(host: &str, has_port: bool) -> bool {
    if host.eq_ignore_ascii_case("localhost") || is_ipv4(host) || host.contains(':') {
        return true;
    }
    if host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    let Some((_, tld)) = host.rsplit_once('.') else {
        return has_port;
    };
    let valid_chars = host
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-');
    valid_chars && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
}

fn is_local_host(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host == "127.0.0.1"
        || host == "0.0.0.0"
        || host == "::1"
        || host.ends_with(".local")
}

fn is_ipv4(host: &str) -> bool {
    let mut parts = host.split('.');
    let count = (0..4)
        .filter(|_| parts.next().and_then(|p| p.parse::<u8>().ok()).is_some())
        .count();
    count == 4 && parts.next().is_none()
}

fn percent_encode(s: &str, file_path: bool) -> String {
    let mut out = String::with_capacity(s.len());
    for byte in s.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(byte as char);
            }
            b'/' if file_path => out.push('/'),
            b' ' if !file_path => out.push('+'),
            _ => {
                out.push('%');
                out.push(hex_digit(byte >> 4));
                out.push(hex_digit(byte & 0x0f));
            }
        }
    }
    out
}

fn hex_digit(v: u8) -> char {
    match v {
        0..=9 => (b'0' + v) as char,
        _ => (b'a' + (v - 10)) as char,
    }
}

fn truncate_label(s: &str, max_chars: usize) -> String {
    let count = s.chars().count();
    if count <= max_chars {
        s.to_string()
    } else {
        let prefix: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{prefix}…")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_terminal_commands_with_and_without_cwd() {
        assert_eq!(
            parse_open_koma_input(":terminal", Some("/Users/test")).unwrap(),
            KomaInput::Terminal {
                cwd: None,
                command: None,
            }
        );
        assert_eq!(
            parse_open_koma_input("  :terminal ~/projects  ", Some("/Users/test")).unwrap(),
            KomaInput::Terminal {
                cwd: Some("/Users/test/projects".into()),
                command: None,
            }
        );
        assert_eq!(
            parse_open_koma_input(":term /tmp", Some("/Users/test")).unwrap(),
            KomaInput::Terminal {
                cwd: Some("/tmp".into()),
                command: None,
            }
        );
        assert_eq!(
            parse_open_koma_input(":terminal ~/projects zmx attach dev", Some("/Users/test"))
                .unwrap(),
            KomaInput::Terminal {
                cwd: Some("/Users/test/projects".into()),
                command: Some("zmx attach dev".into()),
            }
        );
        assert_eq!(
            parse_open_koma_input(":terminal zmx attach dev", Some("/Users/test")).unwrap(),
            KomaInput::Terminal {
                cwd: None,
                command: Some("zmx attach dev".into()),
            }
        );
    }

    #[test]
    fn parses_web_urls_hosts_paths_and_search_queries() {
        assert_eq!(
            parse_open_koma_input("https://example.com/docs", None).unwrap(),
            KomaInput::Web {
                url: "https://example.com/docs".into(),
                label: "example.com".into(),
            }
        );
        assert_eq!(
            parse_open_koma_input("example.com", None).unwrap(),
            KomaInput::Web {
                url: "https://example.com".into(),
                label: "example.com".into(),
            }
        );
        assert_eq!(
            parse_open_koma_input("localhost:3000/app", None).unwrap(),
            KomaInput::Web {
                url: "http://localhost:3000/app".into(),
                label: "localhost:3000".into(),
            }
        );
        assert_eq!(
            parse_open_koma_input("/tmp/a.html", None).unwrap(),
            KomaInput::Web {
                url: "file:///tmp/a.html".into(),
                label: "a.html".into(),
            }
        );
        assert_eq!(
            parse_open_koma_input("rust example", None).unwrap(),
            KomaInput::Web {
                url: "https://duckduckgo.com/?q=rust+example".into(),
                label: "rust example".into(),
            }
        );
    }

    #[test]
    fn escapes_file_paths_but_keeps_explicit_url_fragments() {
        for path in ["/tmp/日本語 a#?%.html", "~/日本語 a#?%.html"] {
            let (url, _) = resolve_web_url(path, Some("/tmp")).unwrap();
            assert_eq!(
                url,
                "file:///tmp/%e6%97%a5%e6%9c%ac%e8%aa%9e%20a%23%3f%25.html"
            );
            assert!(is_local_html_url(&url));
        }
        let explicit = "file:///tmp/a%23b.html#section";
        assert_eq!(resolve_web_url(explicit, None).unwrap().0, explicit);
        assert_eq!(
            resolve_web_url(r"/tmp/a\b.txt", None).unwrap().0,
            "file:///tmp/a%5cb.txt"
        );
    }

    #[test]
    fn resolves_windows_drive_paths_as_file_urls() {
        for path in [r"C:\Temp\zoom #1%.html", "C:/Temp/zoom #1%.html"] {
            let (url, _) = resolve_web_url(path, None).unwrap();
            assert_eq!(url, "file:///C:/Temp/zoom%20%231%25.html");
        }
        let (url, _) = resolve_web_url("C:zoom.html", None).unwrap();
        assert!(url.starts_with("https://duckduckgo.com/?q="));
    }

    #[test]
    fn rejects_empty_input() {
        assert!(parse_open_koma_input("   ", None).is_err());
        assert!(resolve_web_url("", None).is_err());
    }

    #[test]
    fn resolves_configured_search_engines() {
        assert_eq!(
            resolve_web_url_with_engine("rust example", None, SearchEngine::Google).unwrap(),
            (
                "https://www.google.com/search?q=rust+example".into(),
                "rust example".into()
            )
        );
        assert_eq!(
            resolve_web_url_with_engine("rust example", None, SearchEngine::Brave).unwrap(),
            (
                "https://search.brave.com/search?q=rust+example".into(),
                "rust example".into()
            )
        );
        assert_eq!(SearchEngine::parse("Google").unwrap(), SearchEngine::Google);
        assert!(SearchEngine::parse("yahoo").is_err());
    }

    #[test]
    fn parses_run_commands_and_rejects_them_as_koma_input() {
        assert_eq!(parse_run_command(":run echo hi").unwrap(), Some("echo hi"));
        assert_eq!(
            parse_run_command("  :run   koma list --json | jq .  ").unwrap(),
            Some("koma list --json | jq .")
        );
        assert_eq!(parse_run_command(":runner foo").unwrap(), None);
        assert_eq!(parse_run_command("https://example.com").unwrap(), None);
        assert!(parse_run_command(":run").is_err());
        assert!(parse_run_command(":run   ").is_err());
        assert!(parse_open_koma_input(":run echo hi", None).is_err());
        assert!(parse_open_koma_input(":run", None).is_err());
    }

    #[test]
    fn keeps_app_redirects_out_of_search_and_rejects_unsupported_urls() {
        for input in [
            "org.example.app:/callback?code=test",
            "x://callback?code=test",
            "app:callback#token=test",
            "app:?code=test",
        ] {
            let KomaInput::Web { url, .. } = parse_open_koma_input(input, None).unwrap() else {
                panic!("expected Web input for {input}");
            };
            assert_eq!(url, input);
        }
        assert_eq!(
            resolve_web_url("localhost:8080/path?q=x", None).unwrap().0,
            "http://localhost:8080/path?q=x"
        );
        for input in [
            "http://",
            "javascript:alert(1)",
            "app://callback?code=bad value",
        ] {
            assert!(parse_open_koma_input(input, None).is_err(), "{input}");
        }
    }

    #[test]
    fn preserves_custom_app_schemes_without_breaking_host_port() {
        assert_eq!(
            resolve_web_url_with_engine("slack://open", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "slack://open"
        );
        assert_eq!(
            resolve_web_url_with_engine("mailto:user@example.com", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "mailto:user@example.com"
        );
        assert_eq!(
            resolve_web_url_with_engine("site:example.com", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "https://search.brave.com/search?q=site%3aexample.com"
        );
        assert_eq!(
            resolve_web_url_with_engine("std::vec", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "https://search.brave.com/search?q=std%3a%3avec"
        );
        assert_eq!(
            resolve_web_url_with_engine("localhost:3000/app", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "http://localhost:3000/app"
        );
        assert_eq!(
            resolve_web_url_with_engine("example.test:8080", None, SearchEngine::Brave)
                .unwrap()
                .0,
            "http://example.test:8080"
        );
        assert_eq!(
            search_engine_url(SearchEngine::Google, "rust koma"),
            "https://www.google.com/search?q=rust+koma"
        );
    }

    #[test]
    fn classifies_navigation_schemes_and_external_app_urls() {
        assert!(is_supported_navigation_scheme(""));
        assert!(is_supported_navigation_scheme("about:blank"));
        assert!(is_supported_navigation_scheme("https://example.com"));
        assert!(is_supported_navigation_scheme("file:///tmp/index.html"));
        assert!(is_supported_navigation_scheme(
            "file:///tmp/index.HTM?tab=1"
        ));
        assert!(is_supported_navigation_scheme("file:///tmp/manual.pdf"));
        for url in [
            "file://other-host/share/index.html",
            "file:////other-host/share/index.html",
        ] {
            assert!(!is_supported_navigation_scheme(url));
            assert!(!is_local_html_url(url));
        }
        assert!(!is_supported_navigation_scheme("javascript:alert(1)"));
        assert!(!is_supported_navigation_scheme("mailto:test@example.com"));
        assert!(!is_supported_navigation_scheme("custom-app://open"));

        assert!(is_external_app_url("vscode://extension/callback"));
        assert!(is_external_app_url("obsidian://open?vault=notes"));
        assert!(!is_external_app_url("http://example.com"));
        assert!(!is_external_app_url("https://example.com"));
        assert!(!is_external_app_url("file:///etc/passwd"));
        assert!(!is_external_app_url("javascript:alert(1)"));
        assert!(!is_external_app_url(
            "devtools://devtools/bundled/inspector.html"
        ));
        assert!(!is_external_app_url("obsidian://open with space"));
    }
}
