//! Lifecycle and connection details for Profiles and Private Workspaces.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use koma_ipc::protocol::{IpcCommand, IpcPayload, IpcRequest, WorkspaceCommand, WorkspaceEndpoint};
use koma_ipc::transport::{resolve_socket_path, send_request, send_request_with_timeout};
use koma_ipc::workspaces;

use crate::runtime::file_lock;

const DEFAULT_PROFILE: &str = "default";
const ACTIVATE_RETRY_ATTEMPTS: usize = 20;
const ACTIVATE_RETRY_DELAY: Duration = Duration::from_millis(50);
const LAUNCH_READY_TIMEOUT: Duration = Duration::from_secs(8);
const LAUNCH_POLL_INTERVAL: Duration = Duration::from_millis(50);
const INSPECT_TIMEOUT: Duration = Duration::from_millis(500);

fn root() -> Result<PathBuf, String> {
    workspaces::state_root()
}

pub(in crate::app) fn list() -> Result<Vec<String>, String> {
    Profile::list(&root()?)
}

fn profile_id(raw: &str) -> Result<String, String> {
    let id = raw.trim().to_ascii_lowercase();
    let reserved = matches!(id.as_str(), "private" | "con" | "prn" | "aux" | "nul")
        || matches!(
            id.as_bytes(),
            [b'c', b'o', b'm', b'0'..=b'9'] | [b'l', b'p', b't', b'0'..=b'9']
        );
    if (1..=32).contains(&id.len())
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
        && !reserved
    {
        Ok(id)
    } else {
        Err("Use a Profile name of 1–32 letters, digits, or hyphens, starting with a letter or digit, and avoid reserved names".into())
    }
}

pub(in crate::app) fn label(id: &str) -> &str {
    if id == DEFAULT_PROFILE {
        "Default"
    } else {
        id
    }
}

pub(in crate::app) struct Profile {
    pub(in crate::app) id: String,
    pub(in crate::app) dir: PathBuf,
}

impl Profile {
    fn paths(root: &Path, raw: &str) -> Result<Self, String> {
        let id = profile_id(raw)?;
        let dir = workspaces::profile_dir(root, &id);
        Ok(Self { id, dir })
    }

    fn find(root: &Path, raw: &str) -> Result<Self, String> {
        let profile = Self::paths(root, raw)?;
        if profile.id != DEFAULT_PROFILE && !profile.dir.is_dir() {
            return Err(format!("Profile not found: {}", profile.id));
        }
        Ok(profile)
    }

    fn create(root: &Path, raw: &str) -> Result<Self, String> {
        let profile = Self::paths(root, raw)?;
        if profile.id == DEFAULT_PROFILE {
            return Err("Profile already exists: Default".into());
        }
        fs::create_dir_all(workspaces::profiles_dir(root)).map_err(|e| e.to_string())?;
        fs::create_dir(&profile.dir).map_err(|e| {
            if e.kind() == io::ErrorKind::AlreadyExists {
                format!("Profile already exists: {}", profile.id)
            } else {
                format!("Could not create Profile {}: {e}", profile.id)
            }
        })?;
        Ok(profile)
    }

    fn list(root: &Path) -> Result<Vec<String>, String> {
        let mut ids = vec![DEFAULT_PROFILE.into()];
        match fs::read_dir(workspaces::profiles_dir(root)) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry.map_err(|e| e.to_string())?;
                    if entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                        let name = entry.file_name();
                        if let Some(id) = name.to_str() {
                            if id != DEFAULT_PROFILE && profile_id(id).as_deref() == Ok(id) {
                                ids.push(id.to_owned());
                            }
                        }
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        ids[1..].sort_unstable();
        Ok(ids)
    }

    fn try_lock(&self) -> Result<Option<File>, String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        file_lock::try_lock(&workspaces::profile_lock_path(&self.dir))
    }

    pub(in crate::app) fn claim(&self) -> Result<Option<File>, String> {
        let Some(lock) = self.try_lock()? else {
            self.activate()?;
            return Ok(None);
        };
        clear_endpoint(&self.dir)?;
        Ok(Some(lock))
    }

    fn activate(&self) -> Result<WorkspaceEndpoint, String> {
        let endpoint_path = workspaces::profile_endpoint_path(&self.dir);
        let request = IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::ProfileActivate {
            id: self.id.clone(),
        }));
        retry_until_ready(ACTIVATE_RETRY_ATTEMPTS, ACTIVATE_RETRY_DELAY, || {
            let socket = fs::read_to_string(&endpoint_path)
                .map_err(|e| format!("Profile {} has no ready IPC endpoint: {e}", self.id))?;
            let socket = socket.trim();
            if socket.is_empty() {
                return Err(format!("Profile {} has an empty IPC endpoint", self.id));
            }
            send_request(socket, &request)?.into_result()?;
            Ok(WorkspaceEndpoint {
                id: self.id.clone(),
                is_private: false,
                socket: socket.to_owned(),
            })
        })
    }
}

pub(in crate::app) fn startup_profile() -> Result<Option<Profile>, String> {
    let mut args = std::env::args().skip(1);
    let mut id = None;
    let mut private = std::env::var_os("KOMA_PRIVATE").is_some();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--private" => private = true,
            "--profile" if id.is_none() => {
                id = Some(args.next().ok_or("--profile requires a name")?);
            }
            "--profile" => return Err("Specify --profile only once".into()),
            _ => {}
        }
    }
    if private {
        if id.is_some() {
            return Err("--private and --profile cannot be combined".into());
        }
        return Ok(None);
    }
    Ok(Some(Profile::find(
        &root()?,
        id.as_deref().unwrap_or(DEFAULT_PROFILE),
    )?))
}

pub(in crate::app) fn startup_socket(profile: Option<&Profile>) -> (String, bool) {
    match profile {
        Some(profile) if profile.id == DEFAULT_PROFILE => (resolve_socket_path(None), true),
        Some(_) => (process_socket("profile"), false),
        None => match std::env::var("KOMA_SOCKET").ok().filter(|s| !s.is_empty()) {
            Some(path) => (path, true),
            None => (process_socket("private"), false),
        },
    }
}

pub(in crate::app) fn open(
    current: WorkspaceEndpoint,
    id: String,
    create: bool,
    show_current: impl FnOnce(),
    complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
) {
    if !create && !current.is_private && id.trim().eq_ignore_ascii_case(&current.id) {
        show_current();
        complete(Ok(current));
    } else {
        // Two Profiles can ask to switch to each other at the same time.
        thread::spawn(move || launch_profile(&id, create, complete));
    }
}

pub(in crate::app) fn open_private_workspace(
    complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
) {
    thread::spawn(move || launch_private_workspace(complete));
}

pub(in crate::app) fn clear_endpoint(dir: &Path) -> Result<(), String> {
    let endpoint = workspaces::profile_endpoint_path(dir);
    match fs::remove_file(&endpoint) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Could not clear {}: {err}", endpoint.display())),
    }
}

pub(in crate::app) fn publish_endpoint(dir: &Path, socket: &str) -> Result<(), String> {
    let endpoint = workspaces::profile_endpoint_path(dir);
    let temp = dir.join("endpoint.tmp");
    fs::write(&temp, socket)
        .and_then(|()| fs::rename(&temp, &endpoint))
        .map_err(|err| format!("Could not publish {}: {err}", endpoint.display()))
}

fn launch_profile(
    id: &str,
    create: bool,
    complete: impl FnOnce(Result<WorkspaceEndpoint, String>),
) {
    let root = match root() {
        Ok(root) => root,
        Err(err) => return complete(Err(err)),
    };
    let profile = match if create {
        Profile::create(&root, id)
    } else {
        Profile::find(&root, id)
    } {
        Ok(profile) => profile,
        Err(err) => return complete(Err(err)),
    };
    let probe = match profile.try_lock() {
        Ok(Some(probe)) => probe,
        Ok(None) => return complete(profile.activate()),
        Err(err) => return complete(Err(err)),
    };
    let endpoint_path = workspaces::profile_endpoint_path(&profile.dir);
    if let Err(err) = clear_endpoint(&profile.dir) {
        return complete(Err(err));
    }
    drop(probe);
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => return complete(Err(format!("Failed to locate executable: {err}"))),
    };
    let mut child = match Command::new(exe)
        .args(["--profile", &profile.id])
        .env_remove("KOMA_SOCKET")
        .env_remove("KOMA_PRIVATE")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return complete(Err(format!("Failed to open Profile {}: {err}", profile.id))),
    };
    let result = wait_for_workspace_endpoint(&endpoint_path, &profile.id, false, &mut child);
    complete(result);
    let _ = child.wait();
}

fn launch_private_workspace(complete: impl FnOnce(Result<WorkspaceEndpoint, String>)) {
    let root = match root() {
        Ok(root) => root,
        Err(err) => return complete(Err(err)),
    };
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => return complete(Err(format!("Failed to locate executable: {err}"))),
    };
    let mut child = match Command::new(exe)
        .arg("--private")
        .env("KOMA_PRIVATE", "1")
        .env_remove("KOMA_SOCKET")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return complete(Err(format!("Failed to launch Private Workspace: {err}"))),
    };
    let id = format!("private-{}", child.id());
    let marker = workspaces::private_endpoint_path(&root, &id);
    let result = wait_for_workspace_endpoint(&marker, &id, true, &mut child);
    complete(result);
    let _ = child.wait();
}

fn wait_for_workspace_endpoint(
    marker: &Path,
    expected_id: &str,
    is_private: bool,
    child: &mut Child,
) -> Result<WorkspaceEndpoint, String> {
    wait_for_endpoint_with(
        marker,
        expected_id,
        is_private,
        LAUNCH_READY_TIMEOUT,
        LAUNCH_POLL_INTERVAL,
        INSPECT_TIMEOUT,
        || {
            child
                .try_wait()
                .map_err(|e| format!("Failed to check Workspace {expected_id} status: {e}"))
        },
    )
}

fn wait_for_endpoint_with<F>(
    marker: &Path,
    expected_id: &str,
    is_private: bool,
    timeout: Duration,
    poll_interval: Duration,
    inspect_timeout: Duration,
    mut check_child: F,
) -> Result<WorkspaceEndpoint, String>
where
    F: FnMut() -> Result<Option<ExitStatus>, String>,
{
    let request = IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::Inspect));
    let deadline = Instant::now() + timeout;
    let mut last_err = format!("Workspace {expected_id} has no ready IPC endpoint");

    loop {
        match probe_workspace_endpoint(marker, expected_id, is_private, &request, inspect_timeout) {
            Ok(endpoint) => return Ok(endpoint),
            Err(err) => last_err = err,
        }

        if let Some(status) = check_child()? {
            if is_private || !status.success() {
                return Err(format!(
                    "Workspace {expected_id} exited before IPC became ready ({status})"
                ));
            }
        }

        if Instant::now() >= deadline {
            return Err(format!(
                "Timed out waiting for Workspace {expected_id} to become ready: {last_err}"
            ));
        }

        if !poll_interval.is_zero() {
            thread::sleep(poll_interval);
        }
    }
}

fn probe_workspace_endpoint(
    marker: &Path,
    expected_id: &str,
    is_private: bool,
    request: &IpcRequest,
    inspect_timeout: Duration,
) -> Result<WorkspaceEndpoint, String> {
    let socket = fs::read_to_string(marker)
        .map_err(|e| format!("Workspace {expected_id} endpoint not published yet: {e}"))?;
    let socket = socket.trim();
    if socket.is_empty() {
        return Err(format!("Workspace {expected_id} has an empty IPC endpoint"));
    }
    let response = send_request_with_timeout(socket, request, inspect_timeout)?;
    match response.into_result()? {
        IpcPayload::WorkspaceEndpoint(endpoint)
            if endpoint.id == expected_id
                && endpoint.is_private == is_private
                && endpoint.socket == socket =>
        {
            Ok(endpoint)
        }
        IpcPayload::WorkspaceEndpoint(endpoint) => Err(format!(
            "Workspace endpoint mismatch: expected {expected_id} (private={is_private}) at {socket}, got {} (private={}) at {}",
            endpoint.id, endpoint.is_private, endpoint.socket
        )),
        _ => Err(format!(
            "Unexpected IPC payload while inspecting Workspace {expected_id}"
        )),
    }
}

fn retry_until_ready<T, F>(attempts: usize, delay: Duration, mut op: F) -> Result<T, String>
where
    F: FnMut() -> Result<T, String>,
{
    let total = attempts.max(1);
    let mut last_err = String::new();
    for attempt in 0..total {
        match op() {
            Ok(val) => return Ok(val),
            Err(err) => {
                last_err = err;
                if attempt + 1 < total && !delay.is_zero() {
                    thread::sleep(delay);
                }
            }
        }
    }
    Err(last_err)
}

fn process_socket(kind: &str) -> String {
    #[cfg(unix)]
    let file = format!("koma-{kind}-{}.sock", std::process::id());
    #[cfg(not(unix))]
    let file = format!("koma-{kind}-{}.port", std::process::id());
    std::env::temp_dir().join(file).display().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_have_distinct_locations_and_one_owner_each() {
        let root = std::env::temp_dir().join(format!("koma-profile-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let default = Profile::find(&root, "Default").unwrap();
        let work = Profile::create(&root, "Work").unwrap();
        assert_eq!(default.dir, root.join("profiles/default"));
        assert_eq!(work.dir, root.join("profiles/work"));
        assert_eq!(Profile::find(&root, "work").unwrap().dir, work.dir);
        assert_eq!(Profile::list(&root).unwrap(), ["default", "work"]);
        assert!(Profile::create(&root, "WORK").is_err());
        assert!(Profile::create(&root, "../escape").is_err());
        for reserved in ["private", "CON", "aux", "CoM1", "lpt9"] {
            assert!(profile_id(reserved).is_err());
        }
        assert!(Profile::find(&root, "missing").is_err());

        let default_lock = default.try_lock().unwrap().unwrap();
        let work_lock = work.try_lock().unwrap().unwrap();
        assert!(default.try_lock().unwrap().is_none());
        assert!(work.try_lock().unwrap().is_none());
        drop(work_lock);
        assert!(work.try_lock().unwrap().is_some());
        drop(default_lock);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn retry_until_ready_handles_transient_startup_races() {
        let mut calls = 0;
        let ok = retry_until_ready(4, Duration::ZERO, || {
            calls += 1;
            if calls < 3 {
                Err(format!("attempt {calls} failed"))
            } else {
                Ok("ready")
            }
        });
        assert_eq!(ok, Ok("ready"));
        assert_eq!(calls, 3);

        let mut fail_calls = 0;
        let err: Result<(), String> = retry_until_ready(3, Duration::ZERO, || {
            fail_calls += 1;
            Err(format!("err-{fail_calls}"))
        });
        assert_eq!(err, Err("err-3".into()));
        assert_eq!(fail_calls, 3);
    }

    #[cfg(unix)]
    #[test]
    fn wait_for_endpoint_verifies_inspect_and_handles_early_exit() {
        use std::io::{BufRead, BufReader, Write};
        use std::os::unix::net::UnixListener;
        use std::os::unix::process::ExitStatusExt;

        let dir =
            std::env::temp_dir().join(format!("koma-wait-endpoint-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let marker = dir.join("endpoint");
        let sock_path = dir.join("test.sock");
        let listener = UnixListener::bind(&sock_path).unwrap();
        let sock_str = sock_path.to_str().unwrap().to_owned();

        let server_sock = sock_str.clone();
        let server_marker = marker.clone();
        let server = thread::spawn(move || {
            fs::write(&server_marker, &server_sock).unwrap();
            // 1st attempt: wrong workspace ID (should retry)
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let wrong = koma_ipc::protocol::IpcResponse::Ok(IpcPayload::WorkspaceEndpoint(
                WorkspaceEndpoint {
                    id: "other".into(),
                    is_private: true,
                    socket: server_sock.clone(),
                },
            ));
            writeln!(
                stream,
                "{}",
                makepad_micro_serde::SerJson::serialize_json(&wrong)
            )
            .unwrap();

            // 2nd attempt: matching endpoint
            let (mut stream, _) = listener.accept().unwrap();
            let mut line = String::new();
            BufReader::new(&stream).read_line(&mut line).unwrap();
            let ok = koma_ipc::protocol::IpcResponse::Ok(IpcPayload::WorkspaceEndpoint(
                WorkspaceEndpoint {
                    id: "private-42".into(),
                    is_private: true,
                    socket: server_sock,
                },
            ));
            writeln!(
                stream,
                "{}",
                makepad_micro_serde::SerJson::serialize_json(&ok)
            )
            .unwrap();
        });

        let endpoint = wait_for_endpoint_with(
            &marker,
            "private-42",
            true,
            Duration::from_secs(2),
            Duration::from_millis(10),
            Duration::from_millis(500),
            || Ok(None),
        )
        .unwrap();
        assert_eq!(
            endpoint,
            WorkspaceEndpoint {
                id: "private-42".into(),
                is_private: true,
                socket: sock_str,
            }
        );
        server.join().unwrap();

        // Non-zero child exit fails immediately without waiting for timeout.
        let missing_marker = dir.join("missing");
        let start = Instant::now();
        let err = wait_for_endpoint_with(
            &missing_marker,
            "work",
            false,
            Duration::from_secs(5),
            Duration::from_millis(10),
            Duration::from_millis(100),
            || Ok(Some(ExitStatus::from_raw(1 << 8))),
        )
        .unwrap_err();
        assert!(err.contains("exited before IPC became ready"), "{err}");
        assert!(start.elapsed() < Duration::from_secs(1));

        // Timeout returns error when endpoint never appears.
        let err = wait_for_endpoint_with(
            &missing_marker,
            "work",
            false,
            Duration::from_millis(30),
            Duration::from_millis(10),
            Duration::from_millis(50),
            || Ok(None),
        )
        .unwrap_err();
        assert!(
            err.contains("Timed out waiting for Workspace work"),
            "{err}"
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
