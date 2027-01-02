use std::collections::HashMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use std::{env, fs, io, thread};

use crate::{build_icns, ico, path_str, run, Res};

const DEFAULT_IDENTITY: &str = "Developer ID Application: nekonata, Inc. (F79C2UJ844)";
const DEFAULT_NOTARY: &str = "koma-notary";
const APP_NAME: &str = "Koma";
const APP_BUNDLE_ID: &str = "dev.nekonata.koma";
const APP_ICON: &str = "crates/koma-app/resources/icon_1024.png";
const RELEASE_FILES: [&str; 3] = ["Cargo.toml", "Cargo.lock", "flake.nix"];
const REQUIRED_CI_JOBS: [&str; 2] = ["check (windows-latest)", "check (ubuntu-latest)"];
const CI_POLL_INTERVAL: Duration = Duration::from_secs(30);
const CI_POLL_ATTEMPTS: usize = 60;

pub struct Config {
    identity: String,
    notary: String,
    target_dir: PathBuf,
    dist_dir: PathBuf,
}

impl Config {
    pub fn from_env(default_dist_dir: &str) -> Res<Self> {
        let target_dir = PathBuf::from(env_or("CARGO_TARGET_DIR", "target"));
        let dist_dir = PathBuf::from(env_or("KOMA_DIST_DIR", default_dist_dir));
        let identity = env_or("CODESIGN_IDENTITY", DEFAULT_IDENTITY);
        let notary = env_or("NOTARY_PROFILE", DEFAULT_NOTARY);
        Ok(Self {
            identity,
            notary,
            target_dir,
            dist_dir,
        })
    }

    fn app_dir(&self) -> PathBuf {
        self.dist_dir.join(format!("{APP_NAME}.app"))
    }
}

fn env_or(key: &str, default: &str) -> String {
    env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| default.to_string())
}

fn log(msg: &str) -> Res {
    writeln!(io::stdout(), "{msg}")?;
    Ok(())
}

fn run_in(dir: &Path, prog: &str, args: &[&str], envs: &[(&str, &str)]) -> Res {
    let status = Command::new(prog)
        .current_dir(dir)
        .args(args)
        .envs(envs.iter().copied())
        .status()?;
    if !status.success() {
        return Err(format!("Command failed ({status}): {prog} {}", args.join(" ")).into());
    }
    Ok(())
}

fn capture_bytes(prog: &str, args: &[&str]) -> Res<Vec<u8>> {
    let out = Command::new(prog).args(args).output()?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "Command failed ({}): {prog} {}: {}",
            out.status,
            args.join(" "),
            stderr.trim()
        )
        .into());
    }
    Ok(out.stdout)
}

fn capture(prog: &str, args: &[&str]) -> Res<String> {
    Ok(String::from_utf8(capture_bytes(prog, args)?)?)
}

fn validate_version(ver: &str) -> Res {
    let mut parts = ver.split('.');
    let valid = matches!(
        (parts.next(), parts.next(), parts.next(), parts.next()),
        (Some(a), Some(b), Some(c), None)
            if [a, b, c].iter().all(|p| !p.is_empty() && p.bytes().all(|ch| ch.is_ascii_digit()))
    );
    if !valid {
        return Err(format!("Invalid version '{ver}' (expected X.Y.Z)").into());
    }
    Ok(())
}

fn read_cargo_version(content: &str) -> Res<String> {
    let mut in_pkg = false;
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[workspace.package]";
        } else if in_pkg {
            if let Some(rest) = trimmed.strip_prefix("version = \"") {
                if let Some(ver) = rest.strip_suffix('"') {
                    return Ok(ver.to_string());
                }
            }
        }
    }
    Err("Failed to find [workspace.package] version in Cargo.toml".into())
}

fn update_cargo_version(content: &str, ver: &str) -> Res<String> {
    let (mut out, mut in_pkg, mut updated) = (String::with_capacity(content.len()), false, false);
    for line in content.split_inclusive('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_pkg = trimmed == "[workspace.package]";
        } else if in_pkg && trimmed.starts_with("version = \"") {
            let nl = if line.ends_with('\n') { "\n" } else { "" };
            out.push_str(&format!("version = \"{ver}\"{nl}"));
            updated = true;
            continue;
        }
        out.push_str(line);
    }
    if !updated {
        return Err("Failed to find [workspace.package] version in Cargo.toml".into());
    }
    Ok(out)
}

fn update_flake_nix(
    content: &str,
    ver: &str,
    darwin_sri: Option<&str>,
    linux_sri: Option<&str>,
) -> Res<String> {
    let mut out = String::with_capacity(content.len());
    let mut ver_done = false;
    let mut darwin_done = darwin_sri.is_none();
    let mut linux_done = linux_sri.is_none();
    for line in content.split_inclusive('\n') {
        let indent_len = line.len() - line.trim_start().len();
        let (indent, rest) = line.split_at(indent_len);
        let nl = if line.ends_with('\n') { "\n" } else { "" };
        if !ver_done && rest.starts_with("version = \"") && rest.trim_end().ends_with("\";") {
            out.push_str(&format!("{indent}version = \"{ver}\";{nl}"));
            ver_done = true;
        } else if !darwin_done
            && rest.starts_with("darwinHash = \"")
            && rest.trim_end().ends_with("\";")
        {
            if let Some(sri) = darwin_sri {
                out.push_str(&format!("{indent}darwinHash = \"{sri}\";{nl}"));
                darwin_done = true;
            }
        } else if !linux_done
            && rest.starts_with("linuxHash = \"")
            && rest.trim_end().ends_with("\";")
        {
            if let Some(sri) = linux_sri {
                out.push_str(&format!("{indent}linuxHash = \"{sri}\";{nl}"));
                linux_done = true;
            }
        } else {
            out.push_str(line);
        }
    }
    if !ver_done || !darwin_done || !linux_done {
        return Err("Failed to update version or hash in flake.nix".into());
    }
    Ok(out)
}

fn sri_hash(path: &Path) -> Res<String> {
    let digest = capture_bytes("openssl", &["dgst", "-sha256", "-binary", path_str(path)?])?;
    if digest.len() != 32 {
        return Err(format!("Unexpected SHA-256 digest length: {}", digest.len()).into());
    }
    let mut child = Command::new("openssl")
        .args(["base64", "-A"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    child
        .stdin
        .take()
        .ok_or("Missing openssl stdin")?
        .write_all(&digest)?;
    let out = child.wait_with_output()?;
    if !out.status.success() {
        return Err(format!("openssl base64 failed ({})", out.status).into());
    }
    Ok(format!("sha256-{}", String::from_utf8(out.stdout)?.trim()))
}

fn validate_publish_status(porcelain: &str) -> Res {
    for line in porcelain.lines().filter(|l| !l.is_empty()) {
        let file = line.get(3..).unwrap_or("");
        if !RELEASE_FILES.contains(&file) {
            return Err(format!("Unexpected working tree change: {line}").into());
        }
    }
    Ok(())
}

fn zip_app(app: &Path, zip: &Path) -> Res {
    let _ = fs::remove_file(zip);
    run(
        "ditto",
        &[
            "-c",
            "-k",
            "--sequesterRsrc",
            "--keepParent",
            path_str(app)?,
            path_str(zip)?,
        ],
    )
}

fn require_main_branch() -> Res {
    if capture("git", &["branch", "--show-current"])?.trim() != "main" {
        return Err("Must be on main branch".into());
    }
    Ok(())
}

fn require_origin_main_synced() -> Res {
    run("git", &["fetch", "--quiet", "origin", "main"])?;
    let behind: usize = capture("git", &["rev-list", "--count", "HEAD..FETCH_HEAD"])?
        .trim()
        .parse()?;
    if behind > 0 {
        return Err(format!(
            "Local main is behind origin/main by {behind} commit(s) (run 'git pull' first)"
        )
        .into());
    }
    Ok(())
}

fn push_main_if_ahead() -> Res {
    let ahead: usize = capture("git", &["rev-list", "--count", "FETCH_HEAD..HEAD"])?
        .trim()
        .parse()?;
    if ahead > 0 {
        log(&format!(
            "Local main is ahead of origin/main by {ahead} commit(s); pushing before prepare"
        ))?;
        run("git", &["push", "origin", "refs/heads/main"])?;
    }
    Ok(())
}

#[derive(Debug, PartialEq, Eq)]
enum CiGate {
    Passed,
    Pending(String),
    Failed(String),
}

fn evaluate_ci_jobs(jobs_tsv: &str, required: &[&str]) -> CiGate {
    let mut jobs = HashMap::new();
    for line in jobs_tsv.lines() {
        let mut parts = line.split('\t');
        if let (Some(name), Some(status), Some(conclusion), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        {
            jobs.insert(name, (status, conclusion));
        }
    }

    let mut failed = Vec::new();
    let mut pending = Vec::new();
    for &name in required {
        match jobs.get(name).copied() {
            Some(("completed", "success")) => {}
            Some(("completed", conclusion)) => failed.push(format!("{name}={conclusion}")),
            Some((status, _)) => pending.push(format!("{name}={status}")),
            None => pending.push(format!("{name}=missing")),
        }
    }

    if !failed.is_empty() {
        CiGate::Failed(failed.join(", "))
    } else if !pending.is_empty() {
        CiGate::Pending(pending.join(", "))
    } else {
        CiGate::Passed
    }
}

fn wait_for_ci_jobs() -> Res {
    let sha = capture("git", &["rev-parse", "HEAD"])?.trim().to_string();
    let short_sha = sha.get(..7).unwrap_or(&sha);
    let runs_endpoint = format!(
        "repos/{{owner}}/{{repo}}/actions/workflows/ci.yml/runs?head_sha={sha}&per_page=10"
    );

    for attempt in 0..CI_POLL_ATTEMPTS {
        let run_id = capture(
            "gh",
            &[
                "api",
                &runs_endpoint,
                "--jq",
                r#".workflow_runs | sort_by(.run_number) | last | .id // """#,
            ],
        )?
        .trim()
        .to_string();

        let gate = if run_id.is_empty() {
            CiGate::Pending("workflow run not found yet".to_string())
        } else {
            let jobs_endpoint =
                format!("repos/{{owner}}/{{repo}}/actions/runs/{run_id}/jobs?per_page=100");
            let jobs_tsv = capture(
                "gh",
                &[
                    "api",
                    &jobs_endpoint,
                    "--jq",
                    r#".jobs[] | "\(.name)\t\(.status)\t\(.conclusion // "none")""#,
                ],
            )?;
            evaluate_ci_jobs(&jobs_tsv, &REQUIRED_CI_JOBS)
        };

        match gate {
            CiGate::Passed => {
                log(&format!(
                    "CI passed for {short_sha} ({})",
                    REQUIRED_CI_JOBS.join(", ")
                ))?;
                return Ok(());
            }
            CiGate::Failed(detail) => {
                return Err(format!("CI failed for {sha}: {detail}").into());
            }
            CiGate::Pending(detail) => {
                log(&format!("Waiting for CI on {short_sha}: {detail}"))?;
                if attempt + 1 < CI_POLL_ATTEMPTS {
                    thread::sleep(CI_POLL_INTERVAL);
                }
            }
        }
    }

    Err(format!("Timed out waiting for CI on {sha}").into())
}

fn resolve_dirs(cfg: &Config) -> Res<(PathBuf, PathBuf, PathBuf)> {
    let cwd = env::current_dir()?;
    let desktop_dir = cwd.join("apps/desktop");
    let target_dir = if cfg.target_dir.is_absolute() {
        cfg.target_dir.clone()
    } else {
        cwd.join(&cfg.target_dir)
    };
    let dist_dir = if cfg.dist_dir.is_absolute() {
        cfg.dist_dir.clone()
    } else {
        cwd.join(&cfg.dist_dir)
    };
    Ok((desktop_dir, target_dir, dist_dir))
}

fn build_desktop_and_cli(desktop_dir: &Path) -> Res {
    run_in(
        desktop_dir,
        "vp",
        &["run", "build"],
        &[("KOMA_NATIVE_PROFILE", "release")],
    )?;
    run(
        "cargo",
        &["build", "--release", "--locked", "-p", "koma-cli"],
    )?;
    Ok(())
}

pub fn cmd_macos(cfg: &Config) -> Res {
    let version = read_cargo_version(&fs::read_to_string("Cargo.toml")?)?;
    build_macos(cfg, &version)
}

pub fn cmd_windows(cfg: &Config) -> Res {
    let version = read_cargo_version(&fs::read_to_string("Cargo.toml")?)?;
    build_windows(cfg, &version)
}

pub fn cmd_linux(cfg: &Config) -> Res {
    let version = read_cargo_version(&fs::read_to_string("Cargo.toml")?)?;
    build_linux(cfg, &version)
}

fn build_macos(cfg: &Config, version: &str) -> Res {
    let (desktop_dir, target_dir, dist_dir) = resolve_dirs(cfg)?;
    build_desktop_and_cli(&desktop_dir)?;

    let cli = target_dir.join("release/koma");
    let icns = target_dir.join("release/AppIcon.icns");
    build_icns(Path::new(APP_ICON), &icns)?;

    fs::create_dir_all(&dist_dir)?;
    let mut pkg_args = vec![
        "scripts/package.mjs",
        "--platform",
        "darwin",
        "--arch",
        "arm64",
        "--name",
        APP_NAME,
        "--bundle-id",
        APP_BUNDLE_ID,
        "--app-version",
        version,
        "--icon",
        path_str(&icns)?,
        "--cli",
        path_str(&cli)?,
        "--out",
        path_str(&dist_dir)?,
    ];
    if cfg.identity != "-" {
        pkg_args.push("--sign-identity");
        pkg_args.push(&cfg.identity);
    }
    run_in(&desktop_dir, "node", &pkg_args, &[])?;

    let packaged_dir = dist_dir.join(format!("{APP_NAME}-darwin-arm64"));
    let packaged_app = packaged_dir.join(format!("{APP_NAME}.app"));
    let final_app = dist_dir.join(format!("{APP_NAME}.app"));
    if final_app.exists() {
        fs::remove_dir_all(&final_app)?;
    }
    fs::rename(&packaged_app, &final_app)?;
    fs::remove_dir_all(&packaged_dir)?;
    log(&format!("Built: {}", final_app.display()))?;
    Ok(())
}

fn build_windows(cfg: &Config, version: &str) -> Res {
    let (desktop_dir, target_dir, dist_dir) = resolve_dirs(cfg)?;
    build_desktop_and_cli(&desktop_dir)?;

    let cli = target_dir.join("release/koma.exe");
    let icon = target_dir.join("release/AppIcon.ico");
    ico::build_ico(Path::new(APP_ICON), &icon)?;

    fs::create_dir_all(&dist_dir)?;
    let pkg_args = [
        "scripts/package.mjs",
        "--platform",
        "win32",
        "--arch",
        "x64",
        "--name",
        APP_NAME,
        "--app-version",
        version,
        "--icon",
        path_str(&icon)?,
        "--cli",
        path_str(&cli)?,
        "--out",
        path_str(&dist_dir)?,
    ];
    run_in(&desktop_dir, "node", &pkg_args, &[])?;

    let packaged_dir = dist_dir.join(format!("{APP_NAME}-win32-x64"));
    let final_dir = dist_dir.join(APP_NAME);
    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)?;
    }
    fs::rename(&packaged_dir, &final_dir)?;

    let zip = dist_dir.join(format!("{APP_NAME}-{version}-win-x64.zip"));
    let _ = fs::remove_file(&zip);
    // Invoke Windows' built-in bsdtar explicitly so GNU tar from Git Bash on
    // PATH cannot shadow it (GNU tar does not support `-a` for `.zip`).
    let bsdtar = PathBuf::from(env_or("SystemRoot", r"C:\Windows")).join(r"System32\tar.exe");
    run(
        path_str(&bsdtar)?,
        &[
            "-a",
            "-c",
            "-f",
            path_str(&zip)?,
            "-C",
            path_str(&dist_dir)?,
            APP_NAME,
        ],
    )?;
    log(&format!("Built: {}", zip.display()))?;
    Ok(())
}

fn build_linux(cfg: &Config, version: &str) -> Res {
    let (desktop_dir, target_dir, dist_dir) = resolve_dirs(cfg)?;
    build_desktop_and_cli(&desktop_dir)?;

    let cli = target_dir.join("release/koma");
    fs::create_dir_all(&dist_dir)?;
    let pkg_args = [
        "scripts/package.mjs",
        "--platform",
        "linux",
        "--arch",
        "x64",
        "--name",
        APP_NAME,
        "--app-version",
        version,
        "--cli",
        path_str(&cli)?,
        "--out",
        path_str(&dist_dir)?,
    ];
    run_in(&desktop_dir, "node", &pkg_args, &[])?;

    let packaged_dir = dist_dir.join(format!("{APP_NAME}-linux-x64"));
    let final_dir = dist_dir.join(APP_NAME);
    if final_dir.exists() {
        fs::remove_dir_all(&final_dir)?;
    }
    fs::rename(&packaged_dir, &final_dir)?;

    let archive = dist_dir.join(format!("{APP_NAME}-{version}-linux-x64.tar.gz"));
    let _ = fs::remove_file(&archive);
    run(
        "tar",
        &[
            "-czf",
            path_str(&archive)?,
            "-C",
            path_str(&dist_dir)?,
            APP_NAME,
        ],
    )?;
    log(&format!("Built: {}", archive.display()))?;
    Ok(())
}

pub fn cmd_prepare(cfg: &Config, ver: &str) -> Res {
    validate_version(ver)?;
    require_main_branch()?;
    require_origin_main_synced()?;
    if !capture("git", &["status", "--porcelain"])?
        .trim()
        .is_empty()
    {
        return Err("Working tree is not clean".into());
    }
    if cfg.identity == "-" {
        return Err("Set Developer ID CODESIGN_IDENTITY before prepare".into());
    }
    push_main_if_ahead()?;
    wait_for_ci_jobs()?;

    fs::write(
        "Cargo.toml",
        update_cargo_version(&fs::read_to_string("Cargo.toml")?, ver)?,
    )?;
    capture("cargo", &["metadata", "--offline", "--format-version", "1"])?;

    run("just", &["ci"])?;
    build_macos(cfg, ver)?;

    let app_dir = cfg.app_dir();
    let app_str = path_str(&app_dir)?;
    let zip = cfg.dist_dir.join(format!("{APP_NAME}-{ver}-arm64.zip"));
    zip_app(&app_dir, &zip)?;
    run(
        "xcrun",
        &[
            "notarytool",
            "submit",
            path_str(&zip)?,
            "--keychain-profile",
            &cfg.notary,
            "--wait",
        ],
    )?;
    run("xcrun", &["stapler", "staple", app_str])?;
    run("xcrun", &["stapler", "validate", app_str])?;
    run(
        "spctl",
        &["--assess", "--type", "execute", "--verbose=2", app_str],
    )?;
    zip_app(&app_dir, &zip)?;

    let sri = sri_hash(&zip)?;
    fs::write(
        "flake.nix",
        update_flake_nix(&fs::read_to_string("flake.nix")?, ver, Some(&sri), None)?,
    )?;
    log(&format!("Prepared: {}", zip.display()))?;
    log(&format!("SRI hash: {sri}"))?;
    Ok(())
}

pub fn cmd_publish(cfg: &Config, ver: &str) -> Res {
    validate_version(ver)?;
    require_main_branch()?;
    require_origin_main_synced()?;
    let tag = format!("v{ver}");
    let tag_ref = format!("refs/tags/{tag}");
    let subject = format!("chore: {tag} をリリースする");
    let zip = cfg.dist_dir.join(format!("{APP_NAME}-{ver}-arm64.zip"));
    if !zip.is_file() {
        return Err(format!(
            "Missing {} (run 'just release prepare {ver}' first)",
            zip.display()
        )
        .into());
    }
    if !capture("git", &["ls-remote", "--refs", "origin", &tag_ref])?
        .trim()
        .is_empty()
    {
        return Err(format!("Tag {tag} already exists on origin").into());
    }
    let local_tag_exists = !capture("git", &["tag", "--list", &tag])?.is_empty();
    let status = capture("git", &["status", "--porcelain", "--untracked-files=all"])?;
    validate_publish_status(&status)?;
    if local_tag_exists && !status.is_empty() {
        return Err(format!("Working tree must be clean to resume publishing {tag}").into());
    }

    let cargo_toml = fs::read_to_string("Cargo.toml")?;
    if update_cargo_version(&cargo_toml, ver)? != cargo_toml {
        return Err(format!("Cargo.toml version does not match {ver}").into());
    }
    let sri = sri_hash(&zip)?;
    let flake = fs::read_to_string("flake.nix")?;
    if update_flake_nix(&flake, ver, Some(&sri), None)? != flake {
        return Err(format!("flake.nix version or hash does not match {ver} / {sri}").into());
    }

    if !local_tag_exists {
        let mut add = vec!["add", "--"];
        add.extend(RELEASE_FILES);
        run("git", &add)?;
        run("git", &["commit", "-m", &subject])?;
        run("git", &["tag", &tag])?;
    } else {
        let tagged_commit = capture("git", &["rev-parse", &format!("{tag_ref}^{{commit}}")])?;
        if tagged_commit.trim() != capture("git", &["rev-parse", "HEAD"])?.trim()
            || capture("git", &["show", "-s", "--format=%s", "HEAD"])?.trim() != subject
        {
            return Err(format!("Local tag {tag} must point to the release commit at HEAD").into());
        }
        let changed = capture(
            "git",
            &[
                "diff-tree",
                "--no-commit-id",
                "--name-only",
                "--no-renames",
                "-r",
                "HEAD",
            ],
        )?;
        if !changed.lines().any(|path| path == "flake.nix")
            || changed.lines().any(|path| !RELEASE_FILES.contains(&path))
        {
            return Err(format!("Unexpected files in release commit {tag}").into());
        }
        log(&format!("Resuming publish of {tag} from push"))?;
    }
    // Create (or update on resume) the draft release before pushing the tag so
    // the tag-triggered release workflow finds the macOS asset ready.
    run("git", &["push", "origin", "refs/heads/main"])?;
    let draft_exists = Command::new("gh")
        .args(["release", "view", &tag])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()?
        .success();
    if draft_exists {
        run(
            "gh",
            &["release", "upload", &tag, path_str(&zip)?, "--clobber"],
        )?;
    } else {
        run(
            "gh",
            &[
                "release",
                "create",
                &tag,
                path_str(&zip)?,
                "--draft",
                "--target",
                "main",
                "--title",
                &tag,
                "--generate-notes",
            ],
        )?;
    }
    // hk の betterleaks (scan = "commits") が単一 ref しか受けないため分けて push する
    run("git", &["push", "origin", &tag_ref])?;
    log(&format!(
        "Created draft release {tag} and pushed tag; CI will attach Windows/Linux assets and publish."
    ))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_semver_triple() {
        assert!(validate_version("0.12.2").is_ok());
        assert!(validate_version("v0.12.2").is_err());
        assert!(validate_version("0.12").is_err());
        assert!(validate_version("0.12.2-rc.1").is_err());
    }

    #[test]
    fn reads_and_updates_workspace_version() -> Res {
        let input = "[workspace]\nresolver = \"2\"\n\n[workspace.package]\nversion = \"0.12.1\"\n\n[workspace.dependencies]\nserde = \"1\"\n";
        assert_eq!(read_cargo_version(input)?, "0.12.1");
        let updated = update_cargo_version(input, "0.13.0")?;
        assert_eq!(read_cargo_version(&updated)?, "0.13.0");
        assert!(updated.contains("serde = \"1\""));
        Ok(())
    }

    #[test]
    fn updates_flake_version_and_hashes() -> Res {
        let input = "  outputs = ...:\n    let\n      version = \"0.12.1\";\n      darwinHash = \"sha256-old-darwin=\";\n      linuxHash = \"sha256-old-linux=\";\n    in\n";
        let updated = update_flake_nix(input, "0.13.0", Some("sha256-new-darwin="), None)?;
        assert!(updated.contains("      version = \"0.13.0\";\n"));
        assert!(updated.contains("      darwinHash = \"sha256-new-darwin=\";\n"));
        assert!(updated.contains("      linuxHash = \"sha256-old-linux=\";\n"));

        let updated2 = update_flake_nix(&updated, "0.13.0", None, Some("sha256-new-linux="))?;
        assert!(updated2.contains("      darwinHash = \"sha256-new-darwin=\";\n"));
        assert!(updated2.contains("      linuxHash = \"sha256-new-linux=\";\n"));
        Ok(())
    }

    #[test]
    fn allows_only_release_files_for_publish() {
        assert!(validate_publish_status(" M Cargo.toml\n M Cargo.lock\n M flake.nix\n").is_ok());
        assert!(validate_publish_status(" M Cargo.toml\n M README.md\n").is_err());
    }

    #[test]
    fn evaluates_required_ci_jobs_only() {
        let passed = concat!(
            "check (macos-latest)\tqueued\tnone\n",
            "check (windows-latest)\tcompleted\tsuccess\n",
            "check (ubuntu-latest)\tcompleted\tsuccess\n",
        );
        assert_eq!(evaluate_ci_jobs(passed, &REQUIRED_CI_JOBS), CiGate::Passed);

        let pending = concat!(
            "check (windows-latest)\tin_progress\tnone\n",
            "check (ubuntu-latest)\tcompleted\tsuccess\n",
        );
        assert_eq!(
            evaluate_ci_jobs(pending, &REQUIRED_CI_JOBS),
            CiGate::Pending("check (windows-latest)=in_progress".to_string())
        );

        let failed_while_other_pending = concat!(
            "check (windows-latest)\tcompleted\tfailure\n",
            "check (ubuntu-latest)\tin_progress\tnone\n",
        );
        assert_eq!(
            evaluate_ci_jobs(failed_while_other_pending, &REQUIRED_CI_JOBS),
            CiGate::Failed("check (windows-latest)=failure".to_string())
        );

        let macos_failed_only = concat!(
            "check (macos-latest)\tcompleted\tcancelled\n",
            "check (windows-latest)\tcompleted\tsuccess\n",
            "check (ubuntu-latest)\tcompleted\tsuccess\n",
        );
        assert_eq!(
            evaluate_ci_jobs(macos_failed_only, &REQUIRED_CI_JOBS),
            CiGate::Passed
        );

        assert_eq!(
            evaluate_ci_jobs("", &REQUIRED_CI_JOBS),
            CiGate::Pending(
                "check (windows-latest)=missing, check (ubuntu-latest)=missing".to_string()
            )
        );
    }
}
