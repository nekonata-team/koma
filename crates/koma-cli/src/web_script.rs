use std::fs::File;
use std::num::NonZeroU64;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use koma_ipc::protocol::WebScriptTargetData;
use koma_ipc::workspaces;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

const MIN_PLAYWRIGHT_VERSION: (u64, u64) = (1, 60);
const PLAYWRIGHT_CORE_SPEC: &str = "playwright-core@^1.60.0";
const PLAYWRIGHT_CORE_ENV: &str = "KOMA_PLAYWRIGHT_CORE";
pub(super) const DEFAULT_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn run(
    file: &Path,
    timeout: NonZeroU64,
    target: WebScriptTargetData,
) -> Result<(), String> {
    let mut child = command(file, target)?
        .spawn()
        .map_err(|err| format!("Cannot start Node.js for koma web script: {err}"))?;
    let started = Instant::now();
    let limit = Duration::from_secs(timeout.get());
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("Web Koma script failed ({status})")),
            Ok(None) if started.elapsed() < limit => {
                std::thread::sleep(Duration::from_millis(5));
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return match result {
                    Err(err) => Err(format!("Cannot wait for the Web Koma script: {err}")),
                    _ => Err(format!("Web Koma script timed out after {timeout}s")),
                };
            }
        }
    }
}

pub(super) fn command(file: &Path, target: WebScriptTargetData) -> Result<Command, String> {
    let playwright_core = resolve_playwright_core()?;
    let mut command = Command::new("node");
    command
        .args([
            "--input-type=module",
            "--eval",
            include_str!("web_script.mjs"),
            "--",
        ])
        .arg(file)
        .arg(target.port.to_string())
        .arg(target.target_id)
        .env("KOMA_WEB_DOM_JS", koma_ipc::WEB_DOM_JS)
        .env(PLAYWRIGHT_CORE_ENV, playwright_core);
    Ok(command)
}

pub(super) async fn run_source(
    command: Command,
    source: &str,
    timeout: Duration,
) -> Result<serde_json::Value, String> {
    const MAX_OUTPUT: u64 = 1024 * 1024;
    const MAX_STDERR: usize = 64 * 1024;
    let mut child = tokio::process::Command::from(command)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("Cannot start Node.js for koma web script: {error}"))?;
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| "Missing piped stdin for Node.js".to_string())?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or_else(|| "Missing piped stdout for Node.js".to_string())?
        .take(MAX_OUTPUT + 1);
    let mut stderr = child
        .stderr
        .take()
        .ok_or_else(|| "Missing piped stderr for Node.js".to_string())?;
    let mut output = Vec::new();
    let (status, (), stderr_bytes, sent) = tokio::time::timeout(timeout, async {
        tokio::try_join!(
            async { child.wait().await.map_err(|error| error.to_string()) },
            async {
                let size = stdout
                    .read_to_end(&mut output)
                    .await
                    .map_err(|error| error.to_string())?;
                if size as u64 > MAX_OUTPUT {
                    return Err("Web Koma script result exceeds 1 MiB".into());
                }
                Ok(())
            },
            async { read_capped(&mut stderr, MAX_STDERR).await },
            async move { Ok(stdin.write_all(source.as_bytes()).await) },
        )
    })
    .await
    .map_err(|_| {
        if timeout.subsec_nanos() == 0 {
            format!("Web Koma script timed out after {}s", timeout.as_secs())
        } else {
            format!("Web Koma script timed out after {}ms", timeout.as_millis())
        }
    })??;
    if !status.success() {
        let detail = String::from_utf8_lossy(&stderr_bytes);
        let detail = detail.trim();
        return if detail.is_empty() {
            Err(format!("Web Koma script failed ({status})"))
        } else {
            Err(format!("Web Koma script failed ({status}): {detail}"))
        };
    }
    sent.map_err(|error| error.to_string())?;
    serde_json::from_slice(&output)
        .map_err(|error| format!("Invalid Web Koma script result: {error}"))
}

async fn read_capped<R: tokio::io::AsyncRead + Unpin>(
    reader: &mut R,
    limit: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let n = reader
            .read(&mut chunk)
            .await
            .map_err(|error| error.to_string())?;
        if n == 0 {
            return Ok(out);
        }
        let remaining = limit.saturating_sub(out.len());
        if remaining > 0 {
            out.extend_from_slice(&chunk[..n.min(remaining)]);
        }
    }
}

fn resolve_playwright_core() -> Result<PathBuf, String> {
    if let Ok(path) = std::env::var(PLAYWRIGHT_CORE_ENV) {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Ok(PathBuf::from(trimmed));
        }
    }
    let cache_dir = cache_dir()?;
    ensure_cached_playwright_core(&cache_dir, install_playwright_core)
}

fn cache_dir_from(xdg_cache_home: Option<&str>, home: Option<&Path>) -> Option<PathBuf> {
    if let Some(xdg) = xdg_cache_home.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(Path::new(xdg).join("koma/web-script"));
    }
    home.filter(|h| !h.as_os_str().is_empty())
        .map(|h| h.join(".cache/koma/web-script"))
}

fn cache_dir() -> Result<PathBuf, String> {
    let xdg_cache_home = std::env::var("XDG_CACHE_HOME").ok();
    let home = workspaces::home_dir();
    cache_dir_from(xdg_cache_home.as_deref(), home.as_deref())
        .ok_or_else(|| format!("Set HOME, USERPROFILE, XDG_CACHE_HOME, or {PLAYWRIGHT_CORE_ENV} to use koma web script"))
}

fn ensure_cached_playwright_core<F>(cache_dir: &Path, installer: F) -> Result<PathBuf, String>
where
    F: FnOnce(&Path) -> Result<(), String>,
{
    let pkg_dir = cache_dir.join("node_modules/playwright-core");
    if has_supported_playwright(&pkg_dir) {
        return Ok(pkg_dir);
    }

    std::fs::create_dir_all(cache_dir)
        .map_err(|e| format!("Cannot create cache directory {}: {e}", cache_dir.display()))?;
    let lock_path = cache_dir.join("install.lock");
    let lock_file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .map_err(|e| format!("Cannot open {}: {e}", lock_path.display()))?;
    lock_file
        .lock()
        .map_err(|e| format!("Cannot lock {}: {e}", lock_path.display()))?;

    if has_supported_playwright(&pkg_dir) {
        return Ok(pkg_dir);
    }

    installer(cache_dir)?;

    if has_supported_playwright(&pkg_dir) {
        Ok(pkg_dir)
    } else {
        Err(format!(
            "playwright-core ({}.{} or newer) was not found in {} after installation",
            MIN_PLAYWRIGHT_VERSION.0,
            MIN_PLAYWRIGHT_VERSION.1,
            pkg_dir.display()
        ))
    }
}

fn install_playwright_core(cache_dir: &Path) -> Result<(), String> {
    // Anchor npm's package root to cache_dir so it never walks up to a parent package.json.
    let manifest_path = cache_dir.join("package.json");
    if !manifest_path.exists() {
        std::fs::write(&manifest_path, "{\"private\":true}\n")
            .map_err(|e| format!("Cannot write {}: {e}", manifest_path.display()))?;
    }

    eprintln!(
        "Installing {PLAYWRIGHT_CORE_SPEC} into {}...",
        cache_dir.display()
    );
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let output = Command::new(npm)
        .arg("install")
        .arg("--prefix")
        .arg(cache_dir)
        .args([
            "--no-audit",
            "--no-fund",
            "--no-package-lock",
            "--omit=dev",
            "--loglevel=error",
            PLAYWRIGHT_CORE_SPEC,
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| {
            format!(
                "Cannot start {npm} to install playwright-core: {err}. \
                 Install npm or set {PLAYWRIGHT_CORE_ENV} to an existing playwright-core (>= {}.{}) directory",
                MIN_PLAYWRIGHT_VERSION.0, MIN_PLAYWRIGHT_VERSION.1
            )
        })?;

    if output.status.success() {
        return Ok(());
    }

    let detail = String::from_utf8_lossy(&output.stderr);
    let detail = detail.trim();
    let fallback = String::from_utf8_lossy(&output.stdout);
    let msg = if detail.is_empty() {
        fallback.trim()
    } else {
        detail
    };
    Err(format!(
        "Failed to install {PLAYWRIGHT_CORE_SPEC} ({}): {msg}. \
         In offline environments, set {PLAYWRIGHT_CORE_ENV} to an existing playwright-core (>= {}.{}) directory",
        output.status, MIN_PLAYWRIGHT_VERSION.0, MIN_PLAYWRIGHT_VERSION.1
    ))
}

fn has_supported_playwright(pkg_dir: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(pkg_dir.join("package.json")) else {
        return false;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return false;
    };
    json.get("version")
        .and_then(serde_json::Value::as_str)
        .is_some_and(is_supported_playwright_version)
}

fn is_supported_playwright_version(version: &str) -> bool {
    let mut parts = version.trim().split('.');
    let Some(major) = parts.next().and_then(|s| s.parse::<u64>().ok()) else {
        return false;
    };
    let Some(minor) = parts
        .next()
        .and_then(|s| s.split('-').next())
        .and_then(|s| s.parse::<u64>().ok())
    else {
        return false;
    };
    (major, minor) >= MIN_PLAYWRIGHT_VERSION
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_dir(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!(
            "koma-web-script-{name}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn write_fake_playwright(cache_dir: &Path, version: &str) {
        let pkg_dir = cache_dir.join("node_modules/playwright-core");
        std::fs::create_dir_all(&pkg_dir).unwrap();
        std::fs::write(
            pkg_dir.join("package.json"),
            format!("{{\"name\":\"playwright-core\",\"version\":\"{version}\"}}"),
        )
        .unwrap();
    }

    #[test]
    fn resolves_cache_dir_with_xdg_precedence() {
        let home = Path::new("/Users/alice");
        assert_eq!(
            cache_dir_from(Some(" /xdg/cache "), Some(home)),
            Some(PathBuf::from("/xdg/cache/koma/web-script"))
        );
        assert_eq!(
            cache_dir_from(Some("  "), Some(home)),
            Some(PathBuf::from("/Users/alice/.cache/koma/web-script"))
        );
        assert_eq!(cache_dir_from(None, None), None);
    }

    #[test]
    fn validates_minimum_playwright_version() {
        assert!(!is_supported_playwright_version("0.99.0"));
        assert!(!is_supported_playwright_version("1.59.9"));
        assert!(is_supported_playwright_version("1.60.0"));
        assert!(is_supported_playwright_version("1.60.0-alpha-1"));
        assert!(is_supported_playwright_version("2.0.0"));
        assert!(!is_supported_playwright_version("invalid"));
    }

    #[test]
    fn reuses_existing_supported_cache_without_installing() {
        let dir = unique_temp_dir("reuse");
        write_fake_playwright(&dir, "1.60.2");

        let called = Cell::new(false);
        let resolved = ensure_cached_playwright_core(&dir, |_| {
            called.set(true);
            Ok(())
        })
        .unwrap();

        assert!(!called.get());
        assert_eq!(resolved, dir.join("node_modules/playwright-core"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installs_when_missing_or_outdated() {
        let dir = unique_temp_dir("upgrade");
        write_fake_playwright(&dir, "1.59.0");

        let called = Cell::new(false);
        let resolved = ensure_cached_playwright_core(&dir, |cache| {
            called.set(true);
            write_fake_playwright(cache, "1.61.0");
            Ok(())
        })
        .unwrap();

        assert!(called.get());
        assert_eq!(resolved, dir.join("node_modules/playwright-core"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
