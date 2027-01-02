//! Profile / Private Workspace lifecycle, persistence, and IPC session handling.

mod events;
mod ipc_dispatch;

pub use events::*;
use ipc_dispatch::PendingRuntimeReply;

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use koma_core::input::{parse_open_koma_input_with_engine, parse_run_command};
use koma_core::model::{
    InputMode, Koma, KomaContent, KomaId, NotificationEntry, NotificationId, NotificationState,
    ProfileId, ProfileState, ProgramStatusUpdate, ProgramStatuses, TerminalLaunch as LaunchKind,
    WorkspaceState,
};
use koma_ipc::protocol::{IpcCommand, IpcPayload, IpcRequest, WorkspaceCommand, WorkspaceEndpoint};
use koma_ipc::transport::{resolve_socket_path, send_request, send_request_with_timeout};
use koma_ipc::workspaces;

use crate::data::config::{self, Config};
use crate::data::persistence;
use crate::koma_header::home_dir;
use crate::runtime::file_lock;
use crate::runtime::ipc_server::IpcServer;
use crate::workspace::{
    duplicate_session_query, execute_workspace_command, now_unix_ms,
    WorkspaceCommand as AppWorkspaceCommand, WorkspaceOutcome,
};

const ACTIVATE_RETRY_ATTEMPTS: usize = 20;
const ACTIVATE_RETRY_DELAY: Duration = Duration::from_millis(50);
const LAUNCH_READY_TIMEOUT: Duration = Duration::from_secs(8);
const LAUNCH_POLL_INTERVAL: Duration = Duration::from_millis(50);

const INSPECT_TIMEOUT: Duration = Duration::from_millis(500);

static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

pub fn root() -> Result<PathBuf, String> {
    workspaces::state_root()
}

pub fn private_id(pid: u32) -> String {
    format!("private-{pid}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub id: ProfileId,
    pub dir: PathBuf,
}

impl Profile {
    pub fn paths(root: &Path, id: ProfileId) -> Self {
        let dir = workspaces::profile_dir(root, id.as_str());
        Self { id, dir }
    }

    pub fn find(root: &Path, id: ProfileId) -> Result<Self, String> {
        let profile = Self::paths(root, id);
        if !profile.id.is_default() && !profile.dir.is_dir() {
            return Err(format!("Profile not found: {}", profile.id));
        }
        Ok(profile)
    }

    pub fn create(root: &Path, id: ProfileId) -> Result<Self, String> {
        let profile = Self::paths(root, id);
        if profile.id.is_default() {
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

    pub fn list(root: &Path) -> Result<Vec<ProfileId>, String> {
        let mut ids = vec![ProfileId::default()];
        match fs::read_dir(workspaces::profiles_dir(root)) {
            Ok(entries) => {
                for entry in entries {
                    let entry = entry.map_err(|e| e.to_string())?;
                    if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
                        continue;
                    }
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else {
                        continue;
                    };
                    let Ok(id) = ProfileId::parse(name) else {
                        continue;
                    };
                    if !id.is_default() && id.as_str() == name {
                        ids.push(id);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.to_string()),
        }
        ids[1..].sort_unstable();
        Ok(ids)
    }

    pub fn try_lock(&self) -> Result<Option<File>, String> {
        fs::create_dir_all(&self.dir).map_err(|e| e.to_string())?;
        file_lock::try_lock(&workspaces::profile_lock_path(&self.dir))
    }

    pub fn claim(&self) -> Result<Option<File>, String> {
        let Some(lock) = self.try_lock()? else {
            self.activate()?;
            return Ok(None);
        };
        // Clear any stale endpoint left by an abnormally terminated process.
        clear_endpoint(&self.dir)?;
        Ok(Some(lock))
    }

    pub fn activate(&self) -> Result<WorkspaceEndpoint, String> {
        let endpoint_path = workspaces::profile_endpoint_path(&self.dir);
        let request = IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::ProfileActivate {
            id: self.id.to_string(),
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
                id: self.id.to_string(),
                is_private: false,
                socket: socket.to_owned(),
            })
        })
    }
}

pub fn clear_endpoint(dir: &Path) -> Result<(), String> {
    let endpoint = workspaces::profile_endpoint_path(dir);
    match fs::remove_file(&endpoint) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(format!("Could not clear {}: {err}", endpoint.display())),
    }
}

pub fn publish_endpoint(dir: &Path, socket: &str) -> Result<(), String> {
    let endpoint = workspaces::profile_endpoint_path(dir);
    let temp = dir.join("endpoint.tmp");
    fs::write(&temp, socket)
        .and_then(|()| fs::rename(&temp, &endpoint))
        .map_err(|err| format!("Could not publish {}: {err}", endpoint.display()))
}

fn launch_profile(
    root: &Path,
    app_path: Option<&str>,
    id: ProfileId,
    create: bool,
    complete: impl FnOnce(Result<WorkspaceEndpoint, String>),
) {
    let profile = match if create {
        Profile::create(root, id)
    } else {
        Profile::find(root, id)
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
        .args(app_path)
        .args(["--profile", profile.id.as_str()])
        .env("KOMA_STATE_DIR", root)
        .env_remove("KOMA_SOCKET")
        .env_remove("KOMA_PROFILE_ID")
        .env_remove("KOMA_KOMA_ID")
        .env_remove("KOMA_PRIVATE")
        .env_remove("KOMA_PRIVATE_TEMP_ROOT")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return complete(Err(format!("Failed to open Profile {}: {err}", profile.id))),
    };
    let result =
        wait_for_workspace_endpoint(&endpoint_path, profile.id.as_str(), false, &mut child);
    complete(result);
    let _ = child.wait();
}

fn launch_private_workspace(
    root: &Path,
    app_path: Option<&str>,
    complete: impl FnOnce(Result<WorkspaceEndpoint, String>),
) {
    let exe = match std::env::current_exe() {
        Ok(exe) => exe,
        Err(err) => return complete(Err(format!("Failed to locate executable: {err}"))),
    };
    // Chromium can write session files after Rust shuts down. Keep the outer
    // directory until the child has exited, including its Chromium teardown.
    let temp_root = match tempfile::Builder::new().prefix("koma-private-").tempdir() {
        Ok(dir) => dir,
        Err(err) => return complete(Err(format!("Could not create Private directory: {err}"))),
    };
    let mut child = match Command::new(exe)
        .args(app_path)
        .arg("--private")
        .env("KOMA_PRIVATE_TEMP_ROOT", temp_root.path())
        .env("KOMA_STATE_DIR", root)
        .env("KOMA_PRIVATE", "1")
        .env_remove("KOMA_SOCKET")
        .env_remove("KOMA_PROFILE_ID")
        .env_remove("KOMA_KOMA_ID")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(err) => return complete(Err(format!("Failed to launch Private Workspace: {err}"))),
    };
    let id = private_id(child.id());
    let marker = workspaces::private_endpoint_path(root, &id);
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

pub fn wait_for_endpoint_with<F>(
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

pub fn retry_until_ready<T, F>(attempts: usize, delay: Duration, mut op: F) -> Result<T, String>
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

pub fn process_socket(kind: &str) -> String {
    let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    #[cfg(unix)]
    let file = format!("koma-{kind}-{}-{seq}.sock", std::process::id());
    #[cfg(not(unix))]
    let file = format!("koma-{kind}-{}-{seq}.port", std::process::id());
    std::env::temp_dir().join(file).display().to_string()
}

#[derive(Clone, Debug, Default)]
pub struct SessionOptions {
    pub app_path: Option<String>,
    pub profile: Option<String>,
    pub private: bool,
    pub create_profile: bool,
    pub state_dir: Option<String>,
    pub config_path: Option<String>,
    pub socket_path: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub session_id: String,
    pub is_private: bool,
    pub profile_id: Option<String>,
    pub state_dir: Option<String>,
    pub socket_path: String,
    pub warnings: Vec<String>,
}

pub enum StartOutcome<S = Session> {
    Started(S),
    DelegatedToExisting { profile_id: String, socket: String },
}

pub(super) struct PendingDuplicate {
    pub(super) source_koma_id: KomaId,
    pub(super) shell_notice: Option<String>,
    pub(super) result: Result<Vec<String>, String>,
}

pub struct Session {
    state_root: PathBuf,
    app_path: Option<String>,
    info: SessionInfo,
    profile_dir: Option<PathBuf>,
    lock: Option<File>,
    ipc: Option<IpcServer>,
    config_path: Option<PathBuf>,
    config: Config,
    state: ProfileState,
    mode: InputMode,
    notifications: NotificationState,
    statuses: ProgramStatuses,
    state_save_blocked: bool,
    released: bool,
    next_request_id: u64,
    pending_replies: HashMap<u64, PendingRuntimeReply>,
    pending_toasts: Arc<Mutex<VecDeque<String>>>,
    pending_duplicates: Arc<Mutex<VecDeque<PendingDuplicate>>>,
}

impl Session {
    pub fn start(options: SessionOptions) -> Result<StartOutcome, String> {
        if options.private && options.profile.is_some() {
            return Err("--private and --profile cannot be combined".into());
        }

        let state_root = match options
            .state_dir
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(dir) => std::path::absolute(Path::new(dir))
                .map_err(|e| format!("Could not resolve {dir}: {e}"))?,
            None => root()?,
        };

        let config_path = match options
            .config_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(path) => Some(PathBuf::from(path)),
            None => workspaces::config_path(),
        };

        let mut warnings = Vec::new();
        let cfg = match &config_path {
            Some(path) => match Config::load(path) {
                Ok(cfg) => cfg,
                Err(err) => {
                    warnings.push(err);
                    Config::default()
                }
            },
            None => Config::default(),
        };

        if options.private {
            let session_id = private_id(std::process::id());
            let (raw_socket, shared_endpoint) = match options
                .socket_path
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                Some(path) => (path.to_owned(), true),
                None => (process_socket("private"), false),
            };
            let socket_path = std::path::absolute(Path::new(&raw_socket))
                .map_err(|e| format!("Could not resolve {raw_socket}: {e}"))?
                .display()
                .to_string();

            let mut ipc = IpcServer::start_headless(socket_path.clone(), shared_endpoint)?;
            if let Err(err) = ipc.publish_private_endpoint_in(&state_root, &session_id) {
                warnings.push(err);
            }

            let state = ProfileState::default();

            let info = SessionInfo {
                session_id,
                is_private: true,
                profile_id: None,
                state_dir: None,
                socket_path,
                warnings,
            };

            return Ok(StartOutcome::Started(Self {
                info,
                state_root,
                app_path: options.app_path,
                profile_dir: None,
                lock: None,
                ipc: Some(ipc),
                config_path,
                config: cfg,
                state,
                mode: InputMode::ContentInput,
                notifications: NotificationState::default(),
                statuses: ProgramStatuses::default(),
                state_save_blocked: false,
                released: false,
                next_request_id: 1,
                pending_replies: HashMap::new(),
                pending_toasts: Arc::new(Mutex::new(VecDeque::new())),
                pending_duplicates: Arc::new(Mutex::new(VecDeque::new())),
            }));
        }

        let profile_id = options
            .profile
            .as_deref()
            .map(ProfileId::parse)
            .transpose()?
            .unwrap_or_default();
        let profile = if options.create_profile {
            Profile::create(&state_root, profile_id)?
        } else {
            Profile::find(&state_root, profile_id)?
        };

        let Some(lock) = profile.claim()? else {
            let endpoint_path = workspaces::profile_endpoint_path(&profile.dir);
            let socket = fs::read_to_string(&endpoint_path)
                .unwrap_or_default()
                .trim()
                .to_owned();
            return Ok(StartOutcome::DelegatedToExisting {
                profile_id: profile.id.to_string(),
                socket,
            });
        };

        let (raw_socket, shared_endpoint) = match options
            .socket_path
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            Some(path) => (path.to_owned(), true),
            None if profile.id.is_default() && options.state_dir.is_none() => {
                (resolve_socket_path(None), true)
            }
            None => (
                profile
                    .dir
                    .join(if cfg!(unix) { "koma.sock" } else { "koma.port" })
                    .display()
                    .to_string(),
                false,
            ),
        };
        let socket_path = std::path::absolute(Path::new(&raw_socket))
            .map_err(|e| format!("Could not resolve {raw_socket}: {e}"))?
            .display()
            .to_string();

        let ipc = IpcServer::start_headless(socket_path.clone(), shared_endpoint)?;
        publish_endpoint(&profile.dir, &socket_path)?;

        let mut state_save_blocked = false;
        let (mut state, should_save_initial) = match persistence::load(&profile.dir) {
            Ok(Some(loaded)) => (loaded, false),
            Ok(None) => (ProfileState::default(), true),
            Err(persistence::LoadError::Quarantined(err)) => {
                warnings.insert(0, format!("Workspace reset. Changes will be saved.\n{err}"));
                (ProfileState::default(), false)
            }
            Err(persistence::LoadError::SaveBlocked(err)) => {
                warnings.insert(0, format!("Workspace changes will not be saved.\n{err}"));
                state_save_blocked = true;
                (ProfileState::default(), false)
            }
        };
        state.profile_id = Some(profile.id.clone());
        if should_save_initial {
            if let Err(err) = persistence::save(&profile.dir, &state) {
                warnings.insert(0, format!("Could not save the initial workspace.\n{err}"));
            }
        }

        let info = SessionInfo {
            session_id: profile.id.to_string(),
            is_private: false,
            profile_id: Some(profile.id.to_string()),
            state_dir: Some(profile.dir.display().to_string()),
            socket_path,
            warnings,
        };

        Ok(StartOutcome::Started(Self {
            info,
            state_root,
            app_path: options.app_path,
            profile_dir: Some(profile.dir),
            lock: Some(lock),
            ipc: Some(ipc),
            config_path,
            config: cfg,
            state,
            mode: InputMode::ContentInput,
            notifications: NotificationState::default(),
            statuses: ProgramStatuses::default(),
            state_save_blocked,
            released: false,
            next_request_id: 1,
            pending_replies: HashMap::new(),
            pending_toasts: Arc::new(Mutex::new(VecDeque::new())),
            pending_duplicates: Arc::new(Mutex::new(VecDeque::new())),
        }))
    }

    pub fn info(&self) -> &SessionInfo {
        &self.info
    }

    /// Launch plan for the saved terminal Komas, before accepting new IPC requests.
    pub fn restored_terminals(&self) -> Vec<TerminalLaunch> {
        self.state
            .workspace
            .sheets()
            .iter()
            .flat_map(|sheet| sheet.komas())
            .chain(self.state.workspace.drawer().items())
            .filter_map(|koma| self.restored_terminal(koma))
            .collect()
    }

    pub fn restored_terminal(&self, koma: &Koma) -> Option<TerminalLaunch> {
        let KomaContent::Terminal { cwd, command } = &koma.content else {
            return None;
        };
        let command = command.as_deref().filter(|cmd| {
            matches!(
                LaunchKind::classify(Some(cmd), &self.config.terminal.session_prefixes),
                LaunchKind::AttachSession { .. }
            )
        });
        Some(TerminalLaunch {
            koma_id: koma.id.clone(),
            cwd: cwd.as_ref().filter(|dir| Path::new(dir).is_dir()).cloned(),
            command: command.map(str::to_owned),
        })
    }

    pub fn workspace(&self) -> &WorkspaceState {
        &self.state.workspace
    }

    pub fn profile_state(&self) -> &ProfileState {
        &self.state
    }

    pub fn mode(&self) -> InputMode {
        self.mode
    }

    pub fn set_mode(&mut self, mode: InputMode) -> bool {
        std::mem::replace(&mut self.mode, mode) != mode
    }

    pub fn toggle_input_mode(&mut self) {
        self.mode = if self.mode == InputMode::ContentInput {
            InputMode::KomaMode
        } else {
            InputMode::ContentInput
        };
    }

    pub fn toggle_overview(&mut self) {
        self.mode.toggle_overview();
    }

    pub fn notifications(&self) -> &NotificationState {
        &self.notifications
    }

    pub fn push_notification(
        &mut self,
        source: Option<KomaId>,
        title: Option<String>,
        body: String,
    ) -> NotificationEntry {
        let source = source
            .or_else(|| self.state.workspace.focused_koma().map(|k| k.id.clone()))
            .unwrap_or_else(|| "system".into());
        self.notifications.push(
            source,
            title.unwrap_or_else(|| "Koma".into()),
            body,
            now_unix_ms(),
        )
    }

    pub fn mark_notification_read(
        &mut self,
        id: &NotificationId,
        unread: bool,
    ) -> Result<(), String> {
        self.notifications.set_unread(id, unread)?;
        Ok(())
    }

    pub fn focus_notification_source(
        &mut self,
        id: &NotificationId,
    ) -> Result<WorkspaceOutcome, String> {
        let koma_id = self.notifications.set_unread(id, false)?.clone();
        if self.state.workspace.koma_by_id(&koma_id).is_none() {
            return Err(format!("Source koma no longer exists: {koma_id}"));
        }
        self.execute(AppWorkspaceCommand::FocusKoma { koma_id })
    }

    pub fn statuses(&self) -> &ProgramStatuses {
        &self.statuses
    }

    pub fn apply_program_status(&mut self, id: &KomaId, update: ProgramStatusUpdate) {
        // Prompt events can clear an existing status while the terminal is in the Drawer.
        if matches!(
            update,
            ProgramStatusUpdate::ClearActive | ProgramStatusUpdate::ClearCompleted
        ) || self.state.workspace.koma_by_id(id).is_some()
        {
            self.statuses.apply(id, update);
        }
    }

    pub fn focus_status_source(&mut self, id: KomaId) -> Result<WorkspaceOutcome, String> {
        if self.statuses.effective(&id).is_none() || self.state.workspace.koma_by_id(&id).is_none()
        {
            return Err(format!("Status source koma no longer exists: {id}"));
        }
        self.execute(AppWorkspaceCommand::FocusKoma { koma_id: id })
    }

    fn apply_workspace_effects(&mut self, outcome: &WorkspaceOutcome) {
        for id in &outcome.closed_komas {
            self.statuses.remove(id);
        }
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn reload_config(&mut self) -> Result<(), String> {
        if let Some(path) = &self.config_path {
            self.config = config::Config::load(path)?;
        }
        Ok(())
    }

    pub fn open_private_workspace(
        &self,
        complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
    ) {
        let root = self.state_root.clone();
        let app_path = self.app_path.clone();
        thread::spawn(move || launch_private_workspace(&root, app_path.as_deref(), complete));
    }

    pub fn open_profile(
        &self,
        id: ProfileId,
        create: bool,
        complete: impl FnOnce(Result<WorkspaceEndpoint, String>) + Send + 'static,
    ) {
        let root = self.state_root.clone();
        let app_path = self.app_path.clone();
        // Two Profiles can ask to switch to each other at the same time.
        thread::spawn(move || launch_profile(&root, app_path.as_deref(), id, create, complete));
    }

    pub fn profiles(&self) -> Result<Vec<ProfileId>, String> {
        Profile::list(&self.state_root)
    }

    pub fn execute(&mut self, cmd: AppWorkspaceCommand) -> Result<WorkspaceOutcome, String> {
        let outcome =
            execute_workspace_command(&mut self.state, &mut self.mode, &self.config, cmd)?;
        self.apply_workspace_effects(&outcome);
        if outcome.profile_changed {
            self.save_state_logged();
        }
        Ok(outcome)
    }

    fn palette_profile_id(&self) -> &str {
        self.info
            .profile_id
            .as_deref()
            .unwrap_or(&self.info.session_id)
    }

    fn palette_run_envs(&self) -> Vec<(String, String)> {
        let mut envs = vec![
            ("KOMA_SOCKET".to_owned(), self.info.socket_path.clone()),
            (
                "KOMA_SHEET_ID".to_owned(),
                self.state.workspace.current_sheet().id.to_string(),
            ),
            (
                "KOMA_PROFILE_ID".to_owned(),
                self.palette_profile_id().to_owned(),
            ),
        ];
        if let Some(koma_id) = self
            .state
            .workspace
            .focused_koma()
            .map(|k| k.id.to_string())
        {
            envs.push(("KOMA_KOMA_ID".to_owned(), koma_id));
        }
        envs
    }

    pub fn open_palette_target(&mut self, target: &str) -> Result<WorkspaceOutcome, String> {
        let raw = target.trim();
        if raw.is_empty() {
            return Err("palette-open requires target".to_owned());
        }
        let expanded = self
            .config
            .expand_alias(raw)?
            .unwrap_or_else(|| raw.to_owned());
        if let Some(cmd) = parse_run_command(&expanded)? {
            let cmd_owned = cmd.to_owned();
            let shell = self.config.terminal.shell.clone();
            let envs = self.palette_run_envs();
            let pending_toasts = Arc::clone(&self.pending_toasts);
            std::thread::spawn(move || {
                let msg = run_palette_command(&cmd_owned, shell.as_deref(), &envs);
                if let Ok(mut queue) = pending_toasts.lock() {
                    queue.push_back(msg);
                }
            });
            self.mode = InputMode::ContentInput;
            Ok(WorkspaceOutcome::notice(format!("Running: {cmd}")))
        } else {
            let input = parse_open_koma_input_with_engine(
                &expanded,
                home_dir(),
                self.config.search_engine,
            )?;
            self.execute(AppWorkspaceCommand::OpenPaletteInput {
                input,
                raw: raw.to_owned(),
                profile_id: self.palette_profile_id().to_owned(),
                socket: self.info.socket_path.clone(),
            })
        }
    }

    pub fn duplicate_focused(&mut self) -> Result<WorkspaceOutcome, String> {
        let (command, notice) = duplicate_session_query(&self.state.workspace, &self.config);
        let Some(cmd) = command else {
            return self.execute(AppWorkspaceCommand::DuplicateFocusedKoma {
                target_koma_id: None,
                live_url: None,
                extra_sessions: Vec::new(),
                shell_notice: notice.map(str::to_owned),
            });
        };
        let source_koma_id = self
            .state
            .workspace
            .focused_koma()
            .map(|koma| koma.id.clone())
            .ok_or_else(|| "No focused koma to duplicate".to_string())?;
        let cmd_owned = cmd.to_owned();
        let shell = self.config.terminal.shell.clone();
        let shell_notice = notice.map(str::to_owned);
        let pending_duplicates = Arc::clone(&self.pending_duplicates);
        thread::spawn(move || {
            let result = query_external_sessions(&cmd_owned, shell.as_deref());
            if let Ok(mut queue) = pending_duplicates.lock() {
                queue.push_back(PendingDuplicate {
                    source_koma_id,
                    shell_notice,
                    result,
                });
            }
        });
        Ok(WorkspaceOutcome::default())
    }

    pub fn update_web_url(&mut self, koma_id: &str, url: &str) -> Result<bool, String> {
        let normalized_url = {
            let trimmed = url.trim();
            if trimmed.is_empty() {
                "about:blank".to_owned()
            } else {
                trimmed.to_owned()
            }
        };
        let label = koma_core::input::derive_url_label(&normalized_url);
        let changed = self.state.workspace.update_koma_url(
            &KomaId::from(koma_id),
            normalized_url,
            Some(label),
        );
        if changed {
            self.save_state()?;
        }
        Ok(changed)
    }

    fn save_state_logged(&self) {
        if let Err(err) = self.save_state() {
            eprintln!("[koma:state] Failed to save state: {err}");
        }
    }

    fn save_state(&self) -> Result<(), String> {
        if self.released || self.state_save_blocked {
            return Ok(());
        }
        let Some(dir) = &self.profile_dir else {
            return Ok(());
        };
        persistence::save(dir, &self.state)
    }

    /// Releases session resources at most once (idempotent).
    pub fn shutdown(&mut self) -> bool {
        if self.released {
            return false;
        }
        self.released = true;

        self.shutdown_ipc();
        if let Some(dir) = &self.profile_dir {
            let _ = clear_endpoint(dir);
        }
        drop(self.lock.take());
        true
    }
}

#[cfg(any(windows, test))]
fn windows_command_flag(shell: &str) -> &'static str {
    let base = shell.rsplit(['\\', '/']).next().unwrap_or(shell);
    let lower = base.to_ascii_lowercase();
    let name = lower.strip_suffix(".exe").unwrap_or(&lower);
    match name {
        "cmd" => "/c",
        "pwsh" | "powershell" => "-Command",
        _ => "-c",
    }
}

fn build_shell_command(
    cmd: &str,
    shell: Option<&str>,
    envs: &[(String, String)],
    cwd: Option<PathBuf>,
) -> Command {
    #[cfg(windows)]
    let mut command = {
        let shell = shell.filter(|s| !s.is_empty()).unwrap_or("cmd.exe");
        let flag = windows_command_flag(shell);
        let mut c = Command::new(shell);
        c.args([flag, cmd]);
        c
    };
    #[cfg(not(windows))]
    let mut command = {
        let shell = shell
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| std::env::var("SHELL").ok().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| "/bin/zsh".to_owned());
        let mut c = Command::new(&shell);
        c.args(["-l", "-c", cmd]);
        c
    };
    if let Some(dir) = cwd {
        command.current_dir(dir);
    }
    command.env_remove("KOMA_PROFILE_ID");
    command.env_remove("KOMA_KOMA_ID");
    for (k, v) in envs {
        command.env(k, v);
    }
    command
}

fn run_shell_output(
    cmd: &str,
    shell: Option<&str>,
    envs: &[(String, String)],
    cwd: Option<PathBuf>,
) -> io::Result<std::process::Output> {
    build_shell_command(cmd, shell, envs, cwd).output()
}

fn query_external_sessions(cmd: &str, shell: Option<&str>) -> Result<Vec<String>, String> {
    let out = run_shell_output(cmd, shell, &[], None)
        .map_err(|e| format!("Failed to run session_list_command: {e}"))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!(
            "session_list_command failed ({}): {}",
            out.status,
            stderr.trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(str::to_owned)
        .collect())
}

fn first_non_empty_line(bytes: &[u8]) -> Option<String> {
    String::from_utf8_lossy(bytes)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_owned)
}

fn truncate_summary(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn run_palette_command(cmd: &str, shell: Option<&str>, envs: &[(String, String)]) -> String {
    let out = match run_shell_output(cmd, shell, envs, home_dir().map(PathBuf::from)) {
        Ok(out) => out,
        Err(e) => return format!("Failed to run command: {e}"),
    };
    if !out.status.success() {
        let detail =
            first_non_empty_line(&out.stderr).or_else(|| first_non_empty_line(&out.stdout));
        return match detail {
            Some(line) => format!(
                "Command failed ({}): {}",
                out.status,
                truncate_summary(&line, 120)
            ),
            None => format!("Command failed ({})", out.status),
        };
    }
    match first_non_empty_line(&out.stdout) {
        Some(line) => truncate_summary(&line, 120),
        None => format!("Done: {}", truncate_summary(cmd, 48)),
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn derive_cwd_label(cwd: Option<&str>) -> String {
    cwd.and_then(|p| Path::new(p).file_name())
        .and_then(|n| n.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Terminal")
        .to_owned()
}

fn expand_tilde(path: &str, home_dir: Option<&str>) -> String {
    if let Some(home) = home_dir {
        if path == "~" {
            return home.to_owned();
        }
        if let Some(rest) = path.strip_prefix("~/") {
            return Path::new(home).join(rest).to_string_lossy().into_owned();
        }
    }
    path.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(name: &str) -> PathBuf {
        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("koma-a02-{name}-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn restore_launches_only_configured_session_commands() {
        let root = temp_root("restore");
        let options = SessionOptions {
            state_dir: Some(root.to_string_lossy().into_owned()),
            config_path: Some(root.join("config.toml").to_string_lossy().into_owned()),
            socket_path: Some(process_socket("restore")),
            ..SessionOptions::default()
        };
        fs::write(
            root.join("config.toml"),
            "[terminal]\nsession_prefixes = ['tmux attach -t ']\n",
        )
        .unwrap();
        let StartOutcome::Started(mut session) = Session::start(options.clone()).unwrap() else {
            panic!("fresh Profile should start");
        };
        let saved_cwd = root.to_string_lossy().into_owned();
        let one_shot = session.state.workspace.insert_koma_after_focused(
            "Shell".into(),
            KomaContent::terminal(None, Some("echo once".into())),
        );
        let attach = session.state.workspace.keep_koma_in_drawer(
            "Session".into(),
            KomaContent::terminal(
                Some(root.join("gone").to_string_lossy().into_owned()),
                Some("tmux attach -t work".into()),
            ),
        );
        session
            .state
            .workspace
            .insert_koma_after_focused("Web".into(), KomaContent::web("about:blank"));
        for path in [saved_cwd.clone(), "relative-dir".into()] {
            session
                .execute(AppWorkspaceCommand::UpdateTerminalCwd {
                    koma_id: one_shot.id.clone(),
                    target: path,
                })
                .unwrap();
        }
        session.state.workspace.focus_koma_by_id(&one_shot.id);
        session
            .state
            .workspace
            .stow_focused_koma_to_drawer()
            .unwrap();
        session
            .state
            .workspace
            .discard_drawer_item(Some(&one_shot.id))
            .unwrap();
        session
            .state
            .workspace
            .restore_discarded_drawer_item()
            .unwrap();
        let placed = session
            .execute(AppWorkspaceCommand::PlaceDrawerItem(Some(
                one_shot.id.clone(),
            )))
            .unwrap()
            .created_komas
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(session.restored_terminal(&placed).unwrap().command, None);
        drop(session);
        let StartOutcome::Started(session) = Session::start(options).unwrap() else {
            panic!("saved Profile should reopen");
        };
        assert_eq!(
            session.restored_terminals(),
            [
                TerminalLaunch {
                    koma_id: one_shot.id,
                    cwd: Some(saved_cwd),
                    command: None,
                },
                TerminalLaunch {
                    koma_id: attach.id,
                    cwd: None,
                    command: Some("tmux attach -t work".into()),
                },
            ]
        );
        drop(session);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn profiles_have_distinct_locations_and_one_owner_each() {
        let root = temp_root("distinct");
        let default = Profile::find(&root, ProfileId::parse("Default").unwrap()).unwrap();
        let work = Profile::create(&root, ProfileId::parse(" Work ").unwrap()).unwrap();
        assert_eq!(default.dir, root.join("profiles/default"));
        assert_eq!(work.dir, root.join("profiles/work"));
        let work_id = ProfileId::parse("WORK").unwrap();
        assert_eq!(Profile::find(&root, work_id.clone()).unwrap().dir, work.dir);
        fs::create_dir(root.join("profiles/ noncanonical ")).unwrap();
        fs::create_dir(root.join("profiles/private")).unwrap();
        assert_eq!(
            Profile::list(&root).unwrap(),
            [default.id.clone(), work_id.clone()]
        );
        assert!(Profile::create(&root, work_id).is_err());
        assert!(Profile::create(&root, default.id.clone()).is_err());
        for invalid in ["../escape", "private", "CON", "aux", "CoM1", "lpt9"] {
            assert!(ProfileId::parse(invalid).is_err());
        }
        assert!(Profile::find(&root, ProfileId::parse("missing").unwrap()).is_err());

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
    fn start_test_session(root: &Path, private: bool) -> Session {
        let StartOutcome::Started(session) = Session::start(SessionOptions {
            private,
            state_dir: Some(root.display().to_string()),
            config_path: Some(root.join("config.toml").display().to_string()),
            ..Default::default()
        })
        .unwrap() else {
            panic!("expected a new session");
        };
        session
    }

    #[cfg(unix)]
    #[test]
    fn palette_terminal_restores_the_session_named_for_each_new_koma() {
        let root = tempfile::tempdir().unwrap();
        let mut session = start_test_session(root.path(), true);
        session.config = Config::parse(
            r#"
[aliases]
zmx-new = ":terminal ~ zmx attach {profile_id}-{sheet_id}-{koma_id}"
[terminal]
session_prefixes = ["zmx attach "]
"#,
        )
        .unwrap();
        let sheet = session.workspace().current_sheet().id.clone();
        for _ in 0..2 {
            let outcome = session.open_palette_target(":zmx-new").unwrap();
            let created = &outcome.created_komas[0];
            let expected = format!(
                "zmx attach {}-{sheet}-{}",
                session.info().session_id,
                created.id
            );
            let stored = session.workspace().focused_koma().unwrap();
            assert_eq!(stored.content, created.content);
            assert_eq!(
                session.restored_terminal(stored).unwrap().command,
                Some(expected)
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn status_survives_stowing_but_not_closing_its_sheet() {
        use koma_core::model::{ProgramStatusKind, ProgramStatusRecord, ProgramStatusState};

        let root = tempfile::tempdir().unwrap();
        let mut session = start_test_session(root.path(), true);
        session.state.workspace.add_sheet(true);
        let id = session.state.workspace.focused_koma().unwrap().id.clone();
        let report = ProgramStatusUpdate::Report(ProgramStatusRecord {
            id: "job".into(),
            state: ProgramStatusState::Working,
            kind: ProgramStatusKind::None,
            progress: None,
            app: String::new(),
            title: String::new(),
            message: String::new(),
            updated_at_ms: 0,
        });
        session.apply_program_status(&id, report.clone());
        session
            .execute(AppWorkspaceCommand::StowFocusedToDrawer)
            .unwrap();
        assert!(session.focus_status_source(id.clone()).is_err());
        session
            .execute(AppWorkspaceCommand::PlaceDrawerItem(Some(id.clone())))
            .unwrap();
        assert!(session.statuses.effective(&id).is_some());
        session
            .execute(AppWorkspaceCommand::CloseSheetById {
                sheet_id: session.state.workspace.current_sheet().id.clone(),
                force: true,
            })
            .unwrap();
        assert!(session.statuses.effective(&id).is_none());
        session.apply_program_status(&id, report);
        assert!(session.statuses.effective(&id).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn drawer_edits_have_the_same_result_through_session_and_ipc() {
        use crate::runtime::ipc_server::PendingIpc;
        use koma_ipc::protocol::{DrawerCommand, KomaTarget};

        let gui_root = tempfile::tempdir().unwrap();
        let ipc_root = tempfile::tempdir().unwrap();
        let mut gui = start_test_session(gui_root.path(), false);
        let mut ipc = start_test_session(ipc_root.path(), false);
        let item = gui
            .state
            .workspace
            .keep_koma_in_drawer("Example".into(), KomaContent::web("https://example.com"));
        ipc.state.workspace = gui.workspace().clone();

        for (command, ipc_command) in [
            (
                AppWorkspaceCommand::DiscardDrawerItem(Some(item.id.clone())),
                DrawerCommand::Discard(KomaTarget {
                    koma_id: Some(item.id.to_string()),
                }),
            ),
            (
                AppWorkspaceCommand::RestoreDrawerItem,
                DrawerCommand::Restore,
            ),
        ] {
            let outcome = gui.execute(command).unwrap();
            let (reply, responses) = std::sync::mpsc::sync_channel(1);
            let batch = ipc.process_ipc_batch(vec![PendingIpc {
                req: IpcRequest::new(IpcCommand::Drawer(ipc_command)),
                reply,
            }]);
            assert!(
                matches!(responses.try_recv().unwrap().into_result().unwrap(),
                IpcPayload::KomaId { koma_id } if koma_id == item.id.as_str())
            );
            assert!(batch.state_changed && batch.save_requested);
            assert_eq!(batch.toast, outcome.toast);
            assert_eq!(ipc.workspace(), gui.workspace());
            let saved = persistence::load(&workspaces::profile_dir(ipc_root.path(), "default"))
                .unwrap()
                .unwrap();
            assert_eq!(
                saved.workspace.drawer().items(),
                gui.workspace().drawer().items()
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn notifications_do_not_mask_edits_in_the_same_ipc_batch() {
        use crate::runtime::ipc_server::PendingIpc;
        use koma_ipc::protocol::{NotificationCommand, NotificationSendArgs, SheetCommand};

        for notification_first in [true, false] {
            let root = tempfile::tempdir().unwrap();
            let mut session = start_test_session(root.path(), false);
            let mut commands = [
                IpcCommand::Notification(NotificationCommand::Send(NotificationSendArgs {
                    koma_id: None,
                    title: None,
                    body: "Ready".into(),
                })),
                IpcCommand::Sheet(SheetCommand::New {
                    label: "Work".into(),
                    focus: true,
                }),
            ];
            if !notification_first {
                commands.reverse();
            }
            let (reply, responses) = std::sync::mpsc::sync_channel(2);
            let requests = commands
                .into_iter()
                .map(|cmd| PendingIpc {
                    req: IpcRequest::new(cmd),
                    reply: reply.clone(),
                })
                .collect();
            let batch = session.process_ipc_batch(requests);
            for _ in 0..2 {
                responses.try_recv().unwrap().into_result().unwrap();
            }
            assert!(batch.state_changed);
            assert!(batch.toast.is_some());
            let dir = workspaces::profile_dir(root.path(), "default");
            let saved = persistence::load(&dir).unwrap().unwrap();
            assert_eq!(saved.workspace.current_sheet().label, "Work");
        }
    }

    #[cfg(unix)]
    #[test]
    fn notification_jump_only_saves_a_changed_selection() {
        let root = tempfile::tempdir().unwrap();
        let mut session = start_test_session(root.path(), false);
        session.state.workspace.add_sheet(true);
        let entry = session.push_notification(None, None, "Done".into());
        session
            .execute(AppWorkspaceCommand::SwitchSheet { index: 0 })
            .unwrap();

        use std::os::unix::fs::MetadataExt;
        session.focus_notification_source(&entry.id).unwrap();
        let path = workspaces::profile_dir(root.path(), "default").join("state.json");
        let saved = fs::File::open(&path).unwrap();
        session.focus_notification_source(&entry.id).unwrap();
        assert_eq!(
            fs::metadata(path).unwrap().ino(),
            saved.metadata().unwrap().ino()
        );
        drop(session);

        let restored = start_test_session(root.path(), false);
        assert_eq!(
            restored.workspace().focused_koma().unwrap().id,
            entry.koma_id
        );
        assert!(restored.notifications().entries().is_empty());
    }

    #[cfg(unix)]
    #[test]
    fn first_edit_after_quarantine_survives_restart() {
        let root = tempfile::tempdir().unwrap();
        let dir = workspaces::profile_dir(root.path(), "default");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        fs::write(&path, "{broken").unwrap();

        let mut session = start_test_session(root.path(), false);
        assert!(!path.exists());
        assert!(session.info().warnings[0].contains("state.json.corrupt-"));
        session.execute(AppWorkspaceCommand::AddSheet).unwrap();
        drop(session);

        let restored = start_test_session(root.path(), false);
        assert_eq!(restored.state.workspace.sheets().len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn unknown_schema_keeps_the_original_even_after_edits() {
        let root = tempfile::tempdir().unwrap();
        let dir = workspaces::profile_dir(root.path(), "default");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("state.json");
        let original = r#"{"version":999}"#;
        fs::write(&path, original).unwrap();

        let mut session = start_test_session(root.path(), false);
        let warning = &session.info().warnings[0];
        assert!(warning.contains("will not be saved"));
        assert!(warning.contains("Unsupported state version"));
        session.execute(AppWorkspaceCommand::AddSheet).unwrap();
        drop(session);
        assert_eq!(fs::read_to_string(path).unwrap(), original);
    }

    #[cfg(unix)]
    #[test]
    fn private_edits_do_not_create_profile_state() {
        let root = tempfile::tempdir().unwrap();
        let mut session = start_test_session(root.path(), true);
        session.execute(AppWorkspaceCommand::AddSheet).unwrap();
        drop(session);
        assert!(!workspaces::profiles_dir(root.path()).exists());
    }

    #[cfg(unix)]
    #[test]
    fn abnormal_exit_recovers_stale_endpoint_and_preserves_corrupt_files() {
        let root = temp_root("recovery");
        let cfg_path = root.join("config.toml");
        fs::write(&cfg_path, "not valid toml [[[").unwrap();

        let profile = Profile::create(&root, ProfileId::parse("work").unwrap()).unwrap();
        // Simulate stale endpoint left behind by a crashed process (no lock held).
        fs::write(
            workspaces::profile_endpoint_path(&profile.dir),
            "/tmp/nonexistent-stale.sock",
        )
        .unwrap();
        // Simulate corrupt state.json.
        fs::write(profile.dir.join("state.json"), "{corrupt").unwrap();

        let StartOutcome::Started(mut session) = Session::start(SessionOptions {
            profile: Some("work".into()),
            state_dir: Some(root.display().to_string()),
            config_path: Some(cfg_path.display().to_string()),
            ..Default::default()
        })
        .unwrap() else {
            panic!("expected work to recover after abnormal exit");
        };

        assert_eq!(session.info().warnings.len(), 2);
        // Corrupt state.json is quarantined to state.json.corrupt-* and not overwritten on shutdown.
        assert!(session.shutdown());
        assert!(!profile.dir.join("state.json").exists());
        let quarantined = fs::read_dir(&profile.dir)
            .unwrap()
            .filter_map(Result::ok)
            .find(|entry| {
                entry
                    .file_name()
                    .to_string_lossy()
                    .starts_with("state.json.corrupt-")
            })
            .expect("expected quarantined corrupt state file");
        assert_eq!(fs::read_to_string(quarantined.path()).unwrap(), "{corrupt");

        // Write valid config and test reload + failed reload preservation.
        fs::write(&cfg_path, "[layout]\ngap = 28\n").unwrap();
        let StartOutcome::Started(mut session2) = Session::start(SessionOptions {
            profile: Some("work".into()),
            state_dir: Some(root.display().to_string()),
            config_path: Some(cfg_path.display().to_string()),
            ..Default::default()
        })
        .unwrap() else {
            panic!("expected restart");
        };
        assert_eq!(session2.config().koma_gap, 28.0);
        fs::write(&cfg_path, "broken = [").unwrap();
        assert!(session2.reload_config().is_err());
        assert_eq!(session2.config().koma_gap, 28.0);
        assert!(session2.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn run_palette_command_and_external_sessions_respect_shell() {
        let envs = vec![("KOMA_TEST_VAR".into(), "ok-line".into())];
        let msg = run_palette_command(
            "printf '%s\\nignored\\n' \"$KOMA_TEST_VAR\"",
            Some("/bin/sh"),
            &envs,
        );
        assert_eq!(msg, "ok-line");
        let sessions =
            query_external_sessions("printf ' alpha \\n\\nbeta\\n'", Some("/bin/sh")).unwrap();
        assert_eq!(sessions, vec!["alpha", "beta"]);
        let err = query_external_sessions("echo boom >&2; exit 2", Some("/bin/sh")).unwrap_err();
        assert!(err.contains("session_list_command failed"));
    }

    #[test]
    fn non_interactive_windows_commands_use_the_shells_command_flag() {
        assert_eq!(windows_command_flag(r"C:\Windows\System32\CMD.EXE"), "/c");
        assert_eq!(windows_command_flag("pwsh"), "-Command");
        assert_eq!(windows_command_flag("powershell.exe"), "-Command");
        assert_eq!(windows_command_flag("nu"), "-c");
    }

    #[cfg(windows)]
    #[test]
    fn run_palette_command_and_external_sessions_respect_shell() {
        let envs = vec![("KOMA_TEST_VAR".into(), "ok-line".into())];
        let msg = run_palette_command("echo %KOMA_TEST_VAR%", Some("cmd.exe"), &envs);
        assert_eq!(msg, "ok-line");
        let sessions = query_external_sessions("echo alpha & echo beta", Some("cmd.exe")).unwrap();
        assert_eq!(sessions, vec!["alpha", "beta"]);
        let err =
            query_external_sessions("echo boom 1>&2 & exit /b 2", Some("cmd.exe")).unwrap_err();
        assert!(err.contains("session_list_command failed"));
    }

    #[cfg(unix)]
    #[test]
    fn private_palette_run_sets_session_profile_and_clears_inherited_ids() {
        let root = tempfile::tempdir().unwrap();
        let session = start_test_session(root.path(), true);
        let envs = session.palette_run_envs();
        let profile = envs
            .iter()
            .find(|(k, _)| k == "KOMA_PROFILE_ID")
            .map(|(_, v)| v.as_str());
        assert_eq!(profile, Some(session.info().session_id.as_str()));

        let cmd = build_shell_command("true", Some("/bin/sh"), &[], None);
        let configured: std::collections::HashMap<_, _> = cmd.get_envs().collect();
        assert_eq!(
            configured.get(std::ffi::OsStr::new("KOMA_PROFILE_ID")),
            Some(&None)
        );
        assert_eq!(
            configured.get(std::ffi::OsStr::new("KOMA_KOMA_ID")),
            Some(&None)
        );

        let private_cmd = build_shell_command("true", Some("/bin/sh"), &envs, None);
        let private_configured: std::collections::HashMap<_, _> = private_cmd.get_envs().collect();
        assert_eq!(
            private_configured.get(std::ffi::OsStr::new("KOMA_PROFILE_ID")),
            Some(&Some(std::ffi::OsStr::new(
                session.info().session_id.as_str()
            )))
        );
    }
}
