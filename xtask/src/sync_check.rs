use std::collections::BTreeSet;
use std::fs;

use crate::Res;

/// Verifies that `mise.toml` / `flake.nix` and `config.rs` / `nix/settings.nix` stay in sync.
pub fn run() -> Res {
    let mut errors = Vec::new();
    check_mise_flake(&mut errors)?;
    check_config_nix_settings(&mut errors)?;
    if errors.is_empty() {
        return Ok(());
    }
    Err(errors.join("\n").into())
}

fn check_mise_flake(errors: &mut Vec<String>) -> Res {
    let mise_src = fs::read_to_string("mise.toml")?;
    let flake_src = fs::read_to_string("flake.nix")?;

    let mise_tools = parse_mise_tools(&mise_src);
    let flake_inputs = parse_flake_inputs(&flake_src)?;

    for tool in mise_tools {
        let Some(nix_pkg) = map_mise_tool_to_nix(&tool) else {
            continue;
        };
        if !flake_inputs.contains(nix_pkg) {
            errors.push(format!(
                "mise.toml tool '{tool}' (expected nix package '{nix_pkg}') is missing from flake.nix devShells"
            ));
        }
    }
    Ok(())
}

fn parse_mise_tools(src: &str) -> Vec<String> {
    let mut in_tools = false;
    let mut tools = Vec::new();
    for line in src.lines() {
        let trimmed = line.split('#').next().unwrap_or("").trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_tools = trimmed == "[tools]";
            continue;
        }
        if in_tools {
            if let Some((key, _)) = trimmed.split_once('=') {
                let name = key.trim().trim_matches('"');
                if !name.is_empty() {
                    tools.push(name.to_string());
                }
            }
        }
    }
    tools
}

fn map_mise_tool_to_nix(tool: &str) -> Option<&str> {
    match tool {
        "aqua:nextest-rs/nextest/cargo-nextest" => Some("cargo-nextest"),
        "github:bnjbvr/cargo-machete" => Some("cargo-machete"),
        "github:kunobi-ninja/kache" => Some("kache"),
        "node" => Some("nodejs"),
        // Installed via mise/npm; not packaged in flake.nix devShells.
        "viteplus" | "npm:knip" => None,
        other => Some(other.rsplit('/').next().unwrap_or(other)),
    }
}

fn parse_flake_inputs(src: &str) -> Res<BTreeSet<String>> {
    let marker = "nativeBuildInputs = with linuxPkgs; [";
    let start = src
        .find(marker)
        .ok_or("Could not find nativeBuildInputs block in flake.nix")?
        + marker.len();
    let rest = &src[start..];
    let end = rest
        .find("];")
        .ok_or("Could not find end of nativeBuildInputs block in flake.nix")?;
    let mut pkgs = BTreeSet::new();
    for line in rest[..end].lines() {
        let token = line.split('#').next().unwrap_or("").trim();
        if !token.is_empty() {
            pkgs.insert(token.to_string());
        }
    }
    Ok(pkgs)
}

fn check_config_nix_settings(errors: &mut Vec<String>) -> Res {
    let config_src = fs::read_to_string("crates/koma-app/src/data/config.rs")?;
    let nix_src = fs::read_to_string("nix/settings.nix")?;

    let rust_keys = parse_rust_config_keys(&config_src)?;
    let nix_keys = parse_nix_settings_keys(&nix_src)?;

    for key in rust_keys.difference(&nix_keys) {
        errors.push(format!(
            "config.rs key '{key}' is missing from nix/settings.nix"
        ));
    }
    for key in nix_keys.difference(&rust_keys) {
        errors.push(format!(
            "nix/settings.nix key '{key}' is missing from config.rs"
        ));
    }
    Ok(())
}

fn parse_rust_config_keys(src: &str) -> Res<BTreeSet<String>> {
    let fn_start = src
        .find("pub fn from_table(")
        .ok_or("Could not find Config::from_table in config.rs")?;
    let body = &src[fn_start..];
    let match_start = body
        .find("match section.as_str() {")
        .ok_or("Could not find section match in Config::from_table")?;
    let lines: Vec<&str> = body[match_start..].lines().collect();

    let mut keys = BTreeSet::new();
    let mut current_section: Option<String> = None;
    let mut in_inner_match = false;

    for line in lines.iter().skip(1) {
        let trimmed = line.trim();
        if trimmed == "other => return Err(format!(\"Unknown config key '{other}'\"))," {
            break;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 16 {
            if let Some(sec) = extract_match_arm_literal(trimmed) {
                if sec == "aliases" {
                    keys.insert(sec.to_string());
                    current_section = None;
                } else {
                    current_section = Some(sec.to_string());
                }
                in_inner_match = false;
                continue;
            }
        }
        let Some(sec) = current_section.as_deref() else {
            continue;
        };
        if sec == "sheet_presets" {
            if let Some(inner) = trimmed.strip_prefix("if !matches!(key.as_str(),") {
                for part in inner.split('"').skip(1).step_by(2) {
                    keys.insert(format!("{sec}.{part}"));
                }
            }
            continue;
        }
        if trimmed.contains("match key.as_str()") || trimmed.contains("match scope.as_str()") {
            in_inner_match = true;
            continue;
        }
        if in_inner_match && (indent == 24 || indent == 28) {
            if trimmed.starts_with("other =>") {
                in_inner_match = false;
                continue;
            }
            if let Some(key) = extract_match_arm_literal(trimmed) {
                keys.insert(format!("{sec}.{key}"));
            }
        }
    }
    Ok(keys)
}

fn extract_match_arm_literal(trimmed: &str) -> Option<&str> {
    let rest = trimmed.strip_prefix('"')?;
    let end = rest.find('"')?;
    let after = rest[end + 1..].trim_start();
    after.starts_with("=>").then_some(&rest[..end])
}

fn parse_nix_settings_keys(src: &str) -> Res<BTreeSet<String>> {
    let marker = "\nin\n{\n";
    let start = src
        .find(marker)
        .ok_or("Could not find top-level attrset in nix/settings.nix")?
        + marker.len();
    let body = &src[start..];

    let mut keys = BTreeSet::new();
    let mut current_section: Option<String> = None;

    for line in body.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 && trimmed == "}" {
            break;
        }
        if indent == 2 {
            if let Some((name, rhs)) = trimmed.split_once(" = ") {
                let name = name.trim();
                if rhs.starts_with("section {") || rhs.contains("types.submodule") {
                    current_section = Some(name.to_string());
                } else {
                    keys.insert(name.to_string());
                    current_section = None;
                }
            }
        } else if let Some(sec) = current_section.as_deref() {
            if (indent == 4 || indent == 6) && trimmed.contains(" = ") {
                if let Some((name, _)) = trimmed.split_once(" = ") {
                    let name = name.trim();
                    if name != "options" {
                        keys.insert(format!("{sec}.{name}"));
                    }
                }
            }
        }
    }
    Ok(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_mise_tool_names() {
        assert_eq!(
            map_mise_tool_to_nix("aqua:nextest-rs/nextest/cargo-nextest"),
            Some("cargo-nextest")
        );
        assert_eq!(map_mise_tool_to_nix("node"), Some("nodejs"));
        assert_eq!(map_mise_tool_to_nix("viteplus"), None);
        assert_eq!(map_mise_tool_to_nix("npm:knip"), None);
        assert_eq!(map_mise_tool_to_nix("actionlint"), Some("actionlint"));
    }
}
