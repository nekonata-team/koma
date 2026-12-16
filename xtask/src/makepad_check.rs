use std::collections::BTreeSet;
use std::fs;

use crate::Res;

/// Verifies that all `makepad-*` workspace dependencies pin the same fork rev,
/// do not contain local `path` overrides or `[patch]` sections, and stay in sync
/// with `just/makepad.just`.
pub fn run() -> Res {
    let cargo_toml = fs::read_to_string("Cargo.toml")?;
    let makepad_just = fs::read_to_string("just/makepad.just")?;

    let mut errors = Vec::new();
    check_makepad_deps(&cargo_toml, &makepad_just, &mut errors);

    if errors.is_empty() {
        return Ok(());
    }
    Err(errors.join("\n").into())
}

fn check_makepad_deps(cargo_toml: &str, makepad_just: &str, errors: &mut Vec<String>) {
    let mut in_workspace_deps = false;
    let mut cargo_crates = BTreeSet::new();
    let mut revs = BTreeSet::new();

    for (line_no, line) in cargo_toml.lines().enumerate() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if trimmed.starts_with("[patch.") {
                errors.push(format!(
                    "Cargo.toml:{}: unexpected [patch] section committed",
                    line_no + 1
                ));
            }
            in_workspace_deps = trimmed == "[workspace.dependencies]";
            continue;
        }
        if !in_workspace_deps {
            continue;
        }
        let Some((name, value)) = trimmed.split_once('=') else {
            continue;
        };
        let name = name.trim();
        if !name.starts_with("makepad-") {
            continue;
        }
        cargo_crates.insert(name.to_string());

        if extract_quoted_field(value, "path").is_some() {
            errors.push(format!(
                "Cargo.toml:{}: '{name}' must not use a local path dependency",
                line_no + 1
            ));
        }
        match extract_quoted_field(value, "rev") {
            Some(rev) => {
                revs.insert(rev.to_string());
            }
            None => {
                errors.push(format!(
                    "Cargo.toml:{}: '{name}' must pin an explicit git rev",
                    line_no + 1
                ));
            }
        }
    }

    if revs.len() > 1 {
        let joined = revs.into_iter().collect::<Vec<_>>().join(", ");
        errors.push(format!(
            "Cargo.toml: makepad-* dependencies do not share a single rev: {joined}"
        ));
    }

    let just_crates = parse_makepad_just_crates(makepad_just);
    for name in cargo_crates.difference(&just_crates) {
        errors.push(format!(
            "just/makepad.just: missing _patch entry for '{name}' from Cargo.toml"
        ));
    }
    for name in just_crates.difference(&cargo_crates) {
        errors.push(format!(
            "just/makepad.just: stale _patch entry '{name}' not found in Cargo.toml"
        ));
    }
}

fn extract_quoted_field<'a>(inline_table: &'a str, key: &str) -> Option<&'a str> {
    let mut rest = inline_table;
    while let Some(pos) = rest.find(key) {
        let before_ok = pos == 0 || matches!(rest.as_bytes()[pos - 1], b'{' | b',' | b' ' | b'\t');
        let after = &rest[pos + key.len()..];
        let after_trimmed = after.trim_start();
        if before_ok {
            if let Some(after_eq) = after_trimmed.strip_prefix('=') {
                let after_eq = after_eq.trim_start();
                if let Some(quoted) = after_eq.strip_prefix('"') {
                    if let Some(end) = quoted.find('"') {
                        return Some(&quoted[..end]);
                    }
                }
            }
        }
        rest = after;
    }
    None
}

fn parse_makepad_just_crates(src: &str) -> BTreeSet<String> {
    let mut crates = BTreeSet::new();
    for line in src.lines() {
        let Some((_, rest)) = line.split_once("_repo + \".") else {
            continue;
        };
        if let Some((name, _)) = rest.split_once(".path=") {
            crates.insert(name.to_string());
        }
    }
    crates
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_consistent_makepad_deps() {
        let cargo = r#"
[workspace.dependencies]
makepad-platform = { git = "https://example.com/makepad", rev = "abc123" }
makepad-widgets = { git = "https://example.com/makepad", rev = "abc123" }
"#;
        let just = r#"
_patch := "--config 'patch." + _repo + ".makepad-platform.path=\"p\"' " + \
          "--config 'patch." + _repo + ".makepad-widgets.path=\"w\"'"
"#;
        let mut errors = Vec::new();
        check_makepad_deps(cargo, just, &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
    }

    #[test]
    fn catches_rev_mismatch_local_path_and_just_drift() {
        let cargo = r#"
[workspace.dependencies]
makepad-platform = { git = "https://example.com/makepad", rev = "abc123" }
makepad-widgets = { path = "../makepad/widgets", rev = "def456" }

[patch."https://example.com/makepad"]
"#;
        let just = r#"
_patch := "--config 'patch." + _repo + ".makepad-platform.path=\"p\"'"
"#;
        let mut errors = Vec::new();
        check_makepad_deps(cargo, just, &mut errors);
        assert!(errors.iter().any(|e| e.contains("local path")));
        assert!(errors.iter().any(|e| e.contains("[patch]")));
        assert!(errors.iter().any(|e| e.contains("single rev")));
        assert!(errors.iter().any(|e| e.contains("missing _patch entry")));
    }
}
