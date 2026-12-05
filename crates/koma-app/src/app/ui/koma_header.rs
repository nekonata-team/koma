//! Formatting helpers for Koma headers and notification source context.

use std::sync::OnceLock;

use koma_core::model::KomaContent;

/// Cached user home directory for path shortening.
pub fn home_dir() -> Option<&'static str> {
    static HOME: OnceLock<Option<String>> = OnceLock::new();
    HOME.get_or_init(|| {
        std::env::var("HOME")
            .or_else(|_| std::env::var("USERPROFILE"))
            .ok()
            .filter(|v| !v.is_empty())
    })
    .as_deref()
}

/// Shortens a filesystem path to at most its last two components,
/// replacing a leading `home` prefix with `~` when within two levels.
pub fn shorten_path(path: &str, home: Option<&str>) -> String {
    let trimmed = trim_trailing_seps(path.trim());
    if trimmed.is_empty() {
        return String::new();
    }

    if let Some(home) = home.map(trim_trailing_seps).filter(|h| !h.is_empty()) {
        if trimmed == home {
            return "~".to_string();
        }
        if let Some(rest) = trimmed
            .strip_prefix(home)
            .and_then(|s| s.strip_prefix('/').or_else(|| s.strip_prefix('\\')))
        {
            let parts: Vec<&str> = rest.split(['/', '\\']).filter(|p| !p.is_empty()).collect();
            return match parts.as_slice() {
                [] => "~".to_string(),
                [only] => format!("~/{only}"),
                [.., parent, leaf] => format!("{parent}/{leaf}"),
            };
        }
    }

    let parts: Vec<&str> = trimmed
        .split(['/', '\\'])
        .filter(|p| !p.is_empty())
        .collect();
    match parts.as_slice() {
        [] => trimmed.to_string(),
        [only] => (*only).to_string(),
        [.., parent, leaf] => format!("{parent}/{leaf}"),
    }
}

/// Strips scheme prefix and trailing slash from a URL for compact display.
pub fn shorten_url(url: &str) -> String {
    let trimmed = url.trim();
    let without_scheme = trimmed
        .strip_prefix("https://")
        .or_else(|| trimmed.strip_prefix("http://"))
        .unwrap_or(trimmed);
    without_scheme.trim_end_matches('/').to_string()
}

/// Extracts the session name from a terminal command matching `session_prefixes`.
pub fn extract_session_name<'a>(
    command: Option<&'a str>,
    session_prefixes: &[String],
) -> Option<&'a str> {
    let cmd = command?;
    session_prefixes
        .iter()
        .filter(|p| !p.is_empty())
        .find_map(|p| cmd.strip_prefix(p.as_str()))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

/// Returns `(primary, secondary)` header text for a Koma.
pub fn format_koma_header(
    content: &KomaContent,
    label: &str,
    detail: &str,
    session_prefixes: &[String],
    home: Option<&str>,
) -> (String, String) {
    let label = label.trim();
    match content {
        KomaContent::Terminal { command, .. } => {
            let short_cwd = shorten_path(detail, home);
            let session = extract_session_name(command.as_deref(), session_prefixes);
            if let Some(session) = session {
                let primary = if label.is_empty() || label == "Terminal" || label == session {
                    format!("[{session}]")
                } else {
                    format!("[{session}] {label}")
                };
                let secondary =
                    if short_cwd.is_empty() || label == short_cwd || label.contains(&short_cwd) {
                        String::new()
                    } else {
                        short_cwd
                    };
                return (primary, secondary);
            }
            if label.is_empty() || (label == "Terminal" && !short_cwd.is_empty()) {
                let primary = if short_cwd.is_empty() {
                    "Terminal".to_string()
                } else {
                    short_cwd
                };
                (primary, String::new())
            } else {
                let secondary =
                    if short_cwd.is_empty() || label == short_cwd || label.contains(&short_cwd) {
                        String::new()
                    } else {
                        short_cwd
                    };
                (label.to_string(), secondary)
            }
        }
        KomaContent::Web { .. } => {
            let short_url = shorten_url(detail);
            if label.is_empty() {
                (short_url, String::new())
            } else {
                let secondary = if short_url.is_empty() || label == short_url {
                    String::new()
                } else {
                    short_url
                };
                (label.to_string(), secondary)
            }
        }
    }
}

/// Formats a compact single-line summary of a Koma for notifications.
pub fn format_koma_summary(
    sheet_label: Option<&str>,
    content: &KomaContent,
    label: &str,
    detail: &str,
    session_prefixes: &[String],
    home: Option<&str>,
) -> String {
    let (primary, secondary) = format_koma_header(content, label, detail, session_prefixes, home);
    let mut parts = Vec::with_capacity(3);
    if let Some(sheet) = sheet_label.map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(sheet);
    }
    if !primary.is_empty() {
        parts.push(primary.as_str());
    }
    if !secondary.is_empty() {
        parts.push(secondary.as_str());
    }
    parts.join(" · ")
}

fn trim_trailing_seps(path: &str) -> &str {
    let trimmed = path.trim_end_matches(['/', '\\']);
    if trimmed.is_empty() && !path.is_empty() {
        "/"
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shorten_path_handles_home_and_last_two_segments() {
        let home = Some("/Users/alice");
        assert_eq!(shorten_path("/Users/alice", home), "~");
        assert_eq!(shorten_path("/Users/alice/", home), "~");
        assert_eq!(shorten_path("/Users/alice/projects", home), "~/projects");
        assert_eq!(
            shorten_path("/Users/alice/projects/app/manga/koma", home),
            "manga/koma"
        );
        assert_eq!(shorten_path("/var/log/app", home), "log/app");
        assert_eq!(shorten_path("/", home), "/");
        assert_eq!(shorten_path("", home), "");
    }

    #[test]
    fn terminal_header_falls_back_to_short_cwd_and_dedups() {
        let term = KomaContent::terminal(None, None);
        let home = Some("/Users/alice");

        assert_eq!(
            format_koma_header(
                &term,
                "codex",
                "/Users/alice/projects/manga/koma",
                &[],
                home
            ),
            ("codex".into(), "manga/koma".into())
        );
        assert_eq!(
            format_koma_header(
                &term,
                "Terminal",
                "/Users/alice/projects/manga/koma",
                &[],
                home
            ),
            ("manga/koma".into(), String::new())
        );
        assert_eq!(
            format_koma_header(&term, "", "/Users/alice/projects", &[], home),
            ("~/projects".into(), String::new())
        );
        assert_eq!(
            format_koma_header(
                &term,
                "manga/koma",
                "/Users/alice/projects/manga/koma",
                &[],
                home
            ),
            ("manga/koma".into(), String::new())
        );
        assert_eq!(
            format_koma_header(&term, "Terminal", "", &[], home),
            ("Terminal".into(), String::new())
        );
    }

    #[test]
    fn terminal_header_prefixes_session_name_when_command_matches() {
        let term = KomaContent::terminal(None, Some("zmx attach work".into()));
        let prefixes = vec!["zmx attach ".to_string()];
        let home = Some("/Users/alice");

        assert_eq!(
            format_koma_header(
                &term,
                "codex",
                "/Users/alice/projects/manga/koma",
                &prefixes,
                home
            ),
            ("[work] codex".into(), "manga/koma".into())
        );
        assert_eq!(
            format_koma_header(
                &term,
                "work",
                "/Users/alice/projects/manga/koma",
                &prefixes,
                home
            ),
            ("[work]".into(), "manga/koma".into())
        );
        assert_eq!(
            format_koma_header(
                &term,
                "Terminal",
                "/Users/alice/projects/manga/koma",
                &prefixes,
                home
            ),
            ("[work]".into(), "manga/koma".into())
        );
        assert_eq!(
            format_koma_header(
                &term,
                "codex",
                "/Users/alice/projects/manga/koma",
                &[],
                home
            ),
            ("codex".into(), "manga/koma".into())
        );
    }

    #[test]
    fn web_header_strips_scheme_and_dedups() {
        let web = KomaContent::web("https://example.com");
        assert_eq!(
            format_koma_header(&web, "Example", "https://example.com/docs/", &[], None),
            ("Example".into(), "example.com/docs".into())
        );
        assert_eq!(
            format_koma_header(&web, "example.com", "https://example.com/", &[], None),
            ("example.com".into(), String::new())
        );
    }

    #[test]
    fn koma_summary_combines_sheet_title_and_cwd() {
        let term = KomaContent::terminal(None, Some("zmx attach work".into()));
        let prefixes = vec!["zmx attach ".to_string()];
        assert_eq!(
            format_koma_summary(
                Some("Sheet 1"),
                &term,
                "codex",
                "/Users/alice/projects/manga/koma",
                &prefixes,
                Some("/Users/alice"),
            ),
            "Sheet 1 · [work] codex · manga/koma"
        );
    }
}
