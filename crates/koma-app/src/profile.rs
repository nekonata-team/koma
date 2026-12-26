//! UI-independent Profile / Private Workspace lifecycle, isolation, and IPC session handling.

mod desktop_types;
mod ipc_dispatch;

pub use desktop_types::*;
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

use koma_core::input::{parse_open_koma_input_with_engine, parse_run_command, KomaInput};
use koma_core::model::{
    InputMode, InsertKomaOptions, Koma, KomaContent, KomaId, KomaInsertFocus, KomaSizing,
    KomaWidth, NotificationId, ProfileId, ProgramStatusKind, ProgramStatusRecord,
    ProgramStatusState, ProgramStatusUpdate, TerminalLaunch, VimiumOverride, WorkspaceKind,
    WorkspaceState,
};
use koma_ipc::protocol::{IpcCommand, IpcPayload, IpcRequest, WorkspaceCommand, WorkspaceEndpoint};
use koma_ipc::transport::{resolve_socket_path, send_request, send_request_with_timeout};
use koma_ipc::workspaces;

use crate::data::config::{self, Config};
use crate::data::persistence;
use crate::data::sheet_presets::available_sheet_presets;
use crate::koma_header::{format_koma_header, format_koma_summary, home_dir};
use crate::palette::{desktop_candidates, DesktopPaletteCandidate};
use crate::runtime::file_lock;
use crate::runtime::ipc_server::IpcServer;
use crate::workspace::{
    duplicate_session_query, execute_workspace_command, WorkspaceCommand as AppWorkspaceCommand,
    WorkspaceEffect,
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

pub fn workspace_id(state: &WorkspaceState) -> String {
    match state.profile_id() {
        Some(id) => id.to_string(),
        None => private_id(std::process::id()),
    }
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

fn parse_private_env(raw: Option<&str>) -> bool {
    let Some(val) = raw.map(str::trim) else {
        return false;
    };
    if val.is_empty() {
        return false;
    }
    !matches!(
        val.to_ascii_lowercase().as_str(),
        "0" | "false" | "no" | "off"
    )
}

pub fn startup_profile() -> Result<Option<Profile>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let private_env = parse_private_env(std::env::var("KOMA_PRIVATE").ok().as_deref());
    startup_profile_from(&args, private_env, &root()?)
}

pub fn startup_profile_from(
    args: &[String],
    private_env: bool,
    state_root: &Path,
) -> Result<Option<Profile>, String> {
    let mut iter = args.iter();
    let mut id: Option<String> = None;
    let mut private = private_env;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--private" => private = true,
            "--profile" if id.is_none() => {
                let value = iter.next().ok_or("--profile requires a name")?;
                id = Some(value.clone());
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
    let id = id
        .as_deref()
        .map(ProfileId::parse)
        .transpose()?
        .unwrap_or_default();
    Ok(Some(Profile::find(state_root, id)?))
}

pub fn startup_socket(profile: Option<&Profile>) -> (String, bool) {
    let socket_env = std::env::var("KOMA_SOCKET").ok();
    startup_socket_with(profile, socket_env.as_deref())
}

pub fn startup_socket_with(profile: Option<&Profile>, socket_env: Option<&str>) -> (String, bool) {
    match profile {
        Some(profile) if profile.id.is_default() => (resolve_socket_path(None), true),
        Some(_) => (process_socket("profile"), false),
        None => match socket_env.map(str::trim).filter(|s| !s.is_empty()) {
            Some(path) => (path.to_owned(), true),
            None => (process_socket("private"), false),
        },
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

// ---------------------------------------------------------------------------
// Electron Desktop Session Lifecycle (ADR 0008 / 0010)
// ---------------------------------------------------------------------------

const SWITCH_SHEET_ACTIONS: [&str; 9] = [
    "switch-sheet-1",
    "switch-sheet-2",
    "switch-sheet-3",
    "switch-sheet-4",
    "switch-sheet-5",
    "switch-sheet-6",
    "switch-sheet-7",
    "switch-sheet-8",
    "switch-sheet-9",
];

fn mode_shortcut_action(action: crate::input::RouteDecision) -> Option<&'static str> {
    use crate::input::RouteDecision::*;
    Some(match action {
        FocusRelativeKoma(d) if d < 0 => "focus-prev-koma",
        FocusRelativeKoma(d) if d > 0 => "focus-next-koma",
        MoveFocusedKoma(d) if d < 0 => "move-koma-left",
        MoveFocusedKoma(d) if d > 0 => "move-koma-right",
        SwitchSheetRelative(d, false) if d < 0 => "switch-sheet-prev",
        SwitchSheetRelative(d, false) if d > 0 => "switch-sheet-next",
        SwitchSheetRelative(d, true) if d < 0 => "switch-sheet-prev-wrap",
        SwitchSheetRelative(d, true) if d > 0 => "switch-sheet-next-wrap",
        MoveFocusedKomaToSheet(d) if d < 0 => "move-koma-sheet-prev",
        MoveFocusedKomaToSheet(d) if d > 0 => "move-koma-sheet-next",
        SwitchSheet(i) => *SWITCH_SHEET_ACTIONS.get(i)?,
        OpenKomaPrompt => "palette",
        AddSheet => "add-sheet",
        DuplicateFocusedKoma => "duplicate-focused-koma",
        CloseFocusedKoma => "close-focused-koma",
        CloseFocusedKomaFocusLeft => "close-focused-koma-focus-left",
        CloseCurrentSheet => "request-close-current-sheet",
        ReopenClosedKoma => "reopen-closed-koma",
        ToggleOverview => "toggle-overview",
        ExitOverview => "exit-overview",
        ToggleMaximizeFocusedKoma => "toggle-maximize-focused-koma",
        ResizeFocusedKoma(d) if d > 0 => "resize-koma-wider",
        ResizeFocusedKoma(d) if d < 0 => "resize-koma-narrower",
        ToggleDrawer => "drawer",
        StowFocusedToDrawer => "stow-focused-to-drawer",
        ToggleNotifications => "notifications",
        ToggleStatus => "status",
        ToggleSheetMenu => "sheet-overlay",
        EnterContentInput => "enter-content-input",
        ToggleMode => "toggle-input-mode",
        OverviewZoom(d) if d > 0 => "overview-zoom-in",
        OverviewZoom(d) if d < 0 => "overview-zoom-out",
        OverviewZoomReset => "overview-zoom-reset",
        EditFocusedUrl => "edit-focused-url",
        RenameFocusedKoma => "rename-focused-koma",
        RenameCurrentSheet => "rename-current-sheet",
        EnterWidthMode => "width-mode",
        CenterFocusedKoma => "center-focused-koma",
        ToggleVimium => "toggle-vimium",
        HistoryBackFocusedWeb => "history-back-focused-web",
        HistoryForwardFocusedWeb => "history-forward-focused-web",
        ReloadFocusedWeb => "reload-focused-web",
        OpenDevTools => "open-devtools",
        ScreenshotFocusedKoma => "screenshot-focused-koma",
        CopyFocusedKomaScreenshot => "copy-focused-koma-screenshot",
        CopyFocusedKomaId => "copy-focused-koma-id",
        CopyCurrentSheetId => "copy-current-sheet-id",
        ToggleShortcuts => "shortcuts",
        CycleWidthPreset => "cycle-width-preset",
        CreateTerminal => "create-terminal",
        ReloadConfig => "reload-config",
        _ => return None,
    })
}

fn collect_mode_shortcuts(
    chords: Vec<(String, crate::input::RouteDecision)>,
) -> Vec<DesktopWorkspaceShortcut> {
    chords
        .into_iter()
        .filter_map(|(chord, action)| {
            Some(DesktopWorkspaceShortcut {
                chord,
                action: mode_shortcut_action(action)?.to_owned(),
            })
        })
        .collect()
}

fn center_focused_dto(mode: config::CenterFocused) -> DesktopCenterFocused {
    match mode {
        config::CenterFocused::Never => DesktopCenterFocused::Never,
        config::CenterFocused::OnOverflow => DesktopCenterFocused::OnOverflow,
        config::CenterFocused::Always => DesktopCenterFocused::Always,
    }
}

fn search_engine_dto(engine: koma_core::input::SearchEngine) -> DesktopSearchEngine {
    match engine {
        koma_core::input::SearchEngine::DuckDuckGo => DesktopSearchEngine::Duckduckgo,
        koma_core::input::SearchEngine::Google => DesktopSearchEngine::Google,
        koma_core::input::SearchEngine::Brave => DesktopSearchEngine::Brave,
    }
}

fn theme_appearance_dto(appearance: config::ThemeAppearance) -> DesktopThemeAppearance {
    match appearance {
        config::ThemeAppearance::Dark => DesktopThemeAppearance::Dark,
        config::ThemeAppearance::Light => DesktopThemeAppearance::Light,
        config::ThemeAppearance::System => DesktopThemeAppearance::System,
    }
}

fn format_accent_hex(accent: [f32; 4]) -> String {
    let channel = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!(
        "#{:02x}{:02x}{:02x}{:02x}",
        channel(accent[0]),
        channel(accent[1]),
        channel(accent[2]),
        channel(accent[3]),
    )
}

impl DesktopConfigSnapshot {
    pub fn from_config(cfg: &Config) -> Self {
        Self::from_config_with_host_dark(cfg, true)
    }

    pub fn from_config_with_host_dark(cfg: &Config, host_dark: bool) -> Self {
        let dark = cfg.theme.appearance.is_dark(host_dark);
        let (terminal, _) = crate::data::ghostty_config::load(home_dir().map(Path::new), dark);
        Self::from_config_and_terminal(cfg, &terminal)
    }

    pub(crate) fn from_config_and_terminal(
        cfg: &Config,
        terminal: &crate::data::ghostty_config::TerminalSettings,
    ) -> Self {
        let (cell_height_scale, cell_height_pixels) = match terminal.cell_height {
            Some(crate::data::ghostty_config::CellHeight::Pixels(px)) => (1.0, f64::from(px)),
            Some(crate::data::ghostty_config::CellHeight::Percent(percent)) => {
                ((1.0 + f64::from(percent) / 100.0).max(0.25), 0.0)
            }
            None => (1.0, 0.0),
        };
        Self {
            default_gap: cfg.koma_gap,
            default_radius: cfg.koma_radius,
            center_focused: center_focused_dto(cfg.center_focused),
            width_step: cfg.width_step,
            width_presets: cfg.width_presets.iter().map(|r| r.value()).collect(),
            web_zoom: cfg.scale.web,
            web_search_engine: search_engine_dto(cfg.search_engine),
            theme_appearance: theme_appearance_dto(cfg.theme.appearance),
            theme_accent: cfg.theme.accent.map(format_accent_hex),
            vimium_enabled: cfg.vimium_enabled,
            vimium_ignored_hosts: cfg.vimium_ignored_hosts.clone(),
            vimium_hint_characters: cfg.vimium_hint_characters.clone(),
            workspace_shortcuts: crate::input::effective_global_chords(&cfg.keybindings)
                .into_iter()
                .filter_map(|(chord, action)| {
                    use crate::input::RouteDecision::*;
                    let action = match action {
                        ToggleOverview => "toggle-overview",
                        OpenKomaPrompt => "palette",
                        ToggleMode => "toggle-input-mode",
                        ToggleSheetMenu => "sheet-overlay",
                        CreateTerminal => "create-terminal",
                        CloseFocusedKoma => "close-focused-koma",
                        CloseCurrentSheet => "request-close-current-sheet",
                        ReloadFocusedWeb => "reload-focused-web",
                        HistoryBackFocusedWeb => "history-back-focused-web",
                        HistoryForwardFocusedWeb => "history-forward-focused-web",
                        ContentZoom(d) if d > 0 => "content-zoom-in",
                        ContentZoom(d) if d < 0 => "content-zoom-out",
                        ContentZoom(_) => "content-zoom-reset",
                        OpenDevTools => "open-devtools",
                        other => mode_shortcut_action(other)?,
                    };
                    Some(DesktopWorkspaceShortcut {
                        chord,
                        action: action.to_owned(),
                    })
                })
                .collect(),
            koma_shortcuts: collect_mode_shortcuts(crate::input::effective_koma_chords(
                &cfg.keybindings,
            )),
            overview_shortcuts: collect_mode_shortcuts(crate::input::effective_overview_chords(
                &cfg.keybindings,
            )),
            terminal_shell: cfg.terminal.shell.clone(),
            terminal_copy_on_select: terminal.copy_on_select,
            terminal_font_family: terminal.font_family.clone(),
            terminal_font_family_bold: terminal.font_family_bold.clone(),
            terminal_bold_weight: terminal.bold_weight.map(f64::from),
            terminal_font_size: terminal.font_size.unwrap_or(13.0) * cfg.scale.terminal,
            terminal_cell_height_scale: cell_height_scale,
            terminal_cell_height_pixels: cell_height_pixels,
            terminal_ligatures: terminal.ligatures,
            shortcut_help: crate::input::shortcut_help_entries(&cfg.keybindings),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct DesktopSessionInfo {
    pub session_id: String,
    pub is_private: bool,
    pub profile_id: Option<String>,
    pub state_dir: Option<String>,
    pub user_data_dir: String,
    pub web_partition: String,
    pub socket_path: String,
    pub warnings: Vec<String>,
    pub config: DesktopConfigSnapshot,
}

#[expect(
    clippy::large_enum_variant,
    reason = "Started is the common path; DelegatedToExisting is rare"
)]
pub enum DesktopStartOutcome {
    Started(DesktopSession),
    DelegatedToExisting { profile_id: String, socket: String },
}

pub struct DesktopSession {
    state_root: PathBuf,
    app_path: Option<String>,
    info: DesktopSessionInfo,
    profile_dir: Option<PathBuf>,
    temp_user_data_dir: Option<tempfile::TempDir>,
    lock: Option<File>,
    ipc: Option<IpcServer>,
    config_path: Option<PathBuf>,
    config: Config,
    host_dark: bool,
    state: WorkspaceState,
    state_corrupt: bool,
    released: bool,
    next_request_id: u64,
    pending_replies: HashMap<u64, PendingRuntimeReply>,
    pending_toasts: Arc<Mutex<VecDeque<String>>>,
}

impl DesktopSession {
    pub fn start(options: DesktopStartOptions) -> Result<DesktopStartOutcome, String> {
        if options.private.unwrap_or(false) && options.profile.is_some() {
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

        if options.private.unwrap_or(false) {
            let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
            let session_id = private_id(std::process::id());
            let temp_root = std::env::var_os("KOMA_PRIVATE_TEMP_ROOT")
                .map(PathBuf::from)
                .unwrap_or_else(std::env::temp_dir);
            let user_data_dir = tempfile::Builder::new()
                .prefix("koma-private-userdata-")
                .tempdir_in(temp_root)
                .map_err(|e| format!("Could not create temporary userData: {e}"))?;
            // Ephemeral in-memory partition (no `persist:` prefix) keeps Private isolated.
            let web_partition = format!("koma-private-{session_id}-{seq}");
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

            let mut state = WorkspaceState::default();
            state.kind = WorkspaceKind::Private;

            let host_dark = options.host_dark.unwrap_or(true);
            let info = DesktopSessionInfo {
                session_id,
                is_private: true,
                profile_id: None,
                state_dir: None,
                user_data_dir: user_data_dir.path().display().to_string(),
                web_partition,
                socket_path,
                warnings,
                config: DesktopConfigSnapshot::from_config_with_host_dark(&cfg, host_dark),
            };

            return Ok(DesktopStartOutcome::Started(Self {
                info,
                state_root,
                app_path: options.app_path,
                profile_dir: None,
                temp_user_data_dir: Some(user_data_dir),
                lock: None,
                ipc: Some(ipc),
                config_path,
                config: cfg,
                host_dark,
                state,
                state_corrupt: false,
                released: false,
                next_request_id: 1,
                pending_replies: HashMap::new(),
                pending_toasts: Arc::new(Mutex::new(VecDeque::new())),
            }));
        }

        let profile_id = options
            .profile
            .as_deref()
            .map(ProfileId::parse)
            .transpose()?
            .unwrap_or_default();
        let profile = if options.create_profile.unwrap_or(false) {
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
            return Ok(DesktopStartOutcome::DelegatedToExisting {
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

        let mut state_corrupt = false;
        let (mut state, should_save_initial) = match persistence::load(&profile.dir) {
            Ok(Some(loaded)) => (loaded, false),
            Ok(None) => (WorkspaceState::default(), true),
            Err(err) => {
                warnings.push(err);
                state_corrupt = true;
                (WorkspaceState::default(), false)
            }
        };
        state.kind = WorkspaceKind::Profile(profile.id.clone());
        if should_save_initial {
            if let Err(err) = persistence::save(&profile.dir, &state) {
                warnings.push(err);
            }
        }

        let user_data_dir = profile.dir.join("electron-user-data");
        fs::create_dir_all(&user_data_dir)
            .map_err(|e| format!("Could not create userData {}: {e}", user_data_dir.display()))?;
        let web_partition = format!("persist:koma-profile-{}", profile.id.as_str());

        let host_dark = options.host_dark.unwrap_or(true);
        let info = DesktopSessionInfo {
            session_id: profile.id.to_string(),
            is_private: false,
            profile_id: Some(profile.id.to_string()),
            state_dir: Some(profile.dir.display().to_string()),
            user_data_dir: user_data_dir.display().to_string(),
            web_partition,
            socket_path,
            warnings,
            config: DesktopConfigSnapshot::from_config_with_host_dark(&cfg, host_dark),
        };

        Ok(DesktopStartOutcome::Started(Self {
            info,
            state_root,
            app_path: options.app_path,
            profile_dir: Some(profile.dir),
            temp_user_data_dir: None,
            lock: Some(lock),
            ipc: Some(ipc),
            config_path,
            config: cfg,
            host_dark,
            state,
            state_corrupt,
            released: false,
            next_request_id: 1,
            pending_replies: HashMap::new(),
            pending_toasts: Arc::new(Mutex::new(VecDeque::new())),
        }))
    }

    pub fn info(&self) -> &DesktopSessionInfo {
        &self.info
    }

    /// Launch plan for the saved terminal Komas, before accepting new IPC requests.
    pub fn restored_terminals(&self) -> Vec<DesktopTerminalLaunch> {
        self.state
            .sheets()
            .iter()
            .flat_map(|sheet| sheet.komas())
            .chain(self.state.drawer().items())
            .filter_map(|koma| self.restored_terminal(koma))
            .collect()
    }

    fn restored_terminal(&self, koma: &Koma) -> Option<DesktopTerminalLaunch> {
        let KomaContent::Terminal { cwd, command } = &koma.content else {
            return None;
        };
        let command = command.as_deref().filter(|cmd| {
            matches!(
                TerminalLaunch::classify(Some(cmd), &self.config.terminal.session_prefixes),
                TerminalLaunch::AttachSession { .. }
            )
        });
        Some(DesktopTerminalLaunch {
            koma_id: koma.id.clone(),
            cwd: cwd.as_ref().filter(|dir| Path::new(dir).is_dir()).cloned(),
            command: command.map(str::to_owned),
        })
    }

    pub fn reload_config(&mut self) -> Result<DesktopConfigSnapshot, String> {
        self.reload_config_with_host_dark(None)
    }

    pub fn reload_config_with_host_dark(
        &mut self,
        host_dark: Option<bool>,
    ) -> Result<DesktopConfigSnapshot, String> {
        if let Some(dark) = host_dark {
            self.host_dark = dark;
        }
        if let Some(path) = &self.config_path {
            self.config = config::Config::load(path)?;
        }
        let snapshot =
            DesktopConfigSnapshot::from_config_with_host_dark(&self.config, self.host_dark);
        self.info.config = snapshot.clone();
        Ok(snapshot)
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

    pub fn profile_candidates(&self, query: &str) -> Result<Vec<DesktopPaletteCandidate>, String> {
        let needle = query.trim().to_ascii_lowercase();
        Ok(Profile::list(&self.state_root)?
            .into_iter()
            .filter(|id| id.as_str().contains(&needle))
            .take(crate::palette::MAX_CANDIDATES)
            .map(|id| DesktopPaletteCandidate {
                label: id.label().to_owned(),
                action_kind: DesktopPaletteActionKind::SwitchProfile,
                payload: id.to_string(),
            })
            .collect())
    }

    pub fn palette_candidates(&self, query: &str) -> Vec<DesktopPaletteCandidate> {
        desktop_candidates(query, &self.state, &self.config)
    }

    fn notification_source_context(&self, koma_id: &KomaId) -> Option<String> {
        let (sheet_label, koma) = self
            .state
            .sheets()
            .iter()
            .find_map(|sheet| {
                sheet
                    .komas()
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some(sheet.label.as_str()), k))
            })
            .or_else(|| {
                self.state
                    .drawer()
                    .items()
                    .iter()
                    .find(|k| &k.id == koma_id)
                    .map(|k| (Some("Drawer"), k))
            })?;
        let detail = koma.url().or(koma.cwd()).unwrap_or("");
        let summary = format_koma_summary(
            sheet_label,
            &koma.content,
            &koma.label,
            detail,
            &self.config.terminal.session_prefixes,
            home_dir(),
        );
        (!summary.is_empty()).then_some(summary)
    }

    pub fn workspace_snapshot(&self) -> DesktopWorkspaceSnapshot {
        let home = home_dir();
        let mode = match self.state.mode {
            InputMode::ContentInput => DesktopInputMode::ContentInput,
            InputMode::KomaMode => DesktopInputMode::KomaMode,
            InputMode::WidthMode => DesktopInputMode::WidthMode,
            InputMode::Overview => DesktopInputMode::Overview,
        };

        let sheets = self
            .state
            .sheets()
            .iter()
            .map(|sheet| {
                let komas = sheet
                    .komas()
                    .iter()
                    .map(|koma| {
                        let (kind, detail, vimium_override, koma_api_enabled) = match &koma.content
                        {
                            KomaContent::Terminal { cwd, .. } => (
                                DesktopKomaKind::Terminal,
                                cwd.as_deref().unwrap_or("").to_owned(),
                                None,
                                false,
                            ),
                            KomaContent::Web {
                                url,
                                vimium_override,
                                koma_api_enabled,
                                ..
                            } => (
                                DesktopKomaKind::Web,
                                url.clone(),
                                match vimium_override {
                                    VimiumOverride::Inherit => None,
                                    VimiumOverride::Enabled => Some(true),
                                    VimiumOverride::Disabled => Some(false),
                                },
                                *koma_api_enabled,
                            ),
                        };
                        let (header_primary, header_secondary) = format_koma_header(
                            &koma.content,
                            &koma.label,
                            &detail,
                            &self.config.terminal.session_prefixes,
                            home,
                        );
                        let (width_kind, width_value) = match koma.sizing.display_width() {
                            KomaWidth::Fixed(w) => (DesktopWidthKind::Fixed, w.pixels()),
                            KomaWidth::Proportional(r) => {
                                (DesktopWidthKind::Proportional, r.value())
                            }
                        };
                        DesktopKomaSnapshot {
                            id: koma.id.clone(),
                            label: koma.label.clone(),
                            kind,
                            detail,
                            header_primary,
                            header_secondary,
                            width_kind,
                            width_value,
                            maximized: matches!(koma.sizing, KomaSizing::Maximized { .. }),
                            vimium_override,
                            koma_api_enabled,
                        }
                    })
                    .collect();
                DesktopSheetSnapshot {
                    id: sheet.id.clone(),
                    label: sheet.label.clone(),
                    focused_koma_id: sheet.focused_koma_id().cloned(),
                    komas,
                }
            })
            .collect();

        let presets =
            available_sheet_presets(&self.state.personal_presets, &self.config.sheet_presets)
                .map(|preset| DesktopSheetPresetSnapshot {
                    name: preset.name.to_owned(),
                    komas: preset.komas.to_vec(),
                    personal: preset.personal,
                })
                .collect();

        let drawer = self
            .state
            .drawer()
            .items()
            .iter()
            .map(|item| DesktopDrawerItemSnapshot {
                id: item.id.clone(),
                label: item.label.clone(),
                kind: match item.content {
                    KomaContent::Terminal { .. } => DesktopKomaKind::Terminal,
                    KomaContent::Web { .. } => DesktopKomaKind::Web,
                },
                detail: item.url().or(item.cwd()).unwrap_or("").to_owned(),
            })
            .collect();

        let notifications = self
            .state
            .notifications()
            .entries()
            .iter()
            .map(|entry| DesktopNotificationSnapshot {
                id: entry.id.to_string(),
                koma_id: entry.koma_id.clone(),
                title: entry.title.clone(),
                body: entry.body.clone(),
                unread: entry.unread,
                source_exists: self.state.koma_by_id(&entry.koma_id).is_some(),
                source_context: self.notification_source_context(&entry.koma_id),
            })
            .collect();

        let statuses = self
            .state
            .status_entries()
            .into_iter()
            .filter_map(|(koma_id, rec)| {
                let (sheet, koma) = self.state.sheets().iter().find_map(|sheet| {
                    sheet
                        .komas()
                        .iter()
                        .find(|k| k.id == koma_id)
                        .map(|k| (sheet, k))
                })?;
                let state = match rec.state {
                    ProgramStatusState::Idle => DesktopProgramStatusState::Idle,
                    ProgramStatusState::Working => DesktopProgramStatusState::Working,
                    ProgramStatusState::Blocked => DesktopProgramStatusState::Blocked,
                    ProgramStatusState::Done => DesktopProgramStatusState::Done,
                    ProgramStatusState::Error => DesktopProgramStatusState::Error,
                };
                let kind = match rec.kind {
                    ProgramStatusKind::None => DesktopProgramStatusKind::None,
                    ProgramStatusKind::Permission => DesktopProgramStatusKind::Permission,
                    ProgramStatusKind::Question => DesktopProgramStatusKind::Question,
                    ProgramStatusKind::Auth => DesktopProgramStatusKind::Auth,
                };
                Some(DesktopStatusSnapshot {
                    koma_id: koma.id.clone(),
                    sheet_id: sheet.id.clone(),
                    sheet_label: sheet.label.clone(),
                    koma_label: koma.label.clone(),
                    detail: koma.url().or(koma.cwd()).unwrap_or("").to_owned(),
                    id: rec.id.clone(),
                    state,
                    kind,
                    progress: rec.progress,
                    app: rec.app.clone(),
                    title: rec.title.clone(),
                    message: rec.message.clone(),
                })
            })
            .collect();

        DesktopWorkspaceSnapshot {
            mode,
            active_sheet_index: self.state.active_sheet_index(),
            sheets,
            presets,
            drawer,
            notifications,
            unread_notification_count: self.state.notifications().unread_count(),
            statuses,
            config: self.info.config.clone(),
        }
    }

    pub fn execute_workspace_command(
        &mut self,
        cmd: DesktopCommand,
    ) -> Result<DesktopCommandResult, String> {
        let is_place_drawer = matches!(cmd, DesktopCommand::PlaceDrawerItem { .. });
        let mut toast = None;
        let mut confirm_close_sheet = None;
        let mut launched_komas = Vec::new();
        let state_dirty;

        match cmd {
            DesktopCommand::UpdateTerminalCwd { koma_id, target } => {
                let path = Path::new(&target);
                state_dirty = path.is_absolute()
                    && path.is_dir()
                    && self
                        .state
                        .update_terminal_metadata(&koma_id, None, Some(target));
            }
            DesktopCommand::UpdateTerminalTitle { koma_id, label } => {
                state_dirty = self
                    .state
                    .update_terminal_metadata(&koma_id, Some(label), None);
            }
            DesktopCommand::MoveKoma {
                koma_id,
                target_sheet_id,
                target_index,
            } => {
                let target_sheet_idx = if let Some(sheet_id) = target_sheet_id {
                    self.state
                        .sheets()
                        .iter()
                        .position(|s| s.id == sheet_id)
                        .ok_or_else(|| format!("Sheet not found: {sheet_id}"))?
                } else {
                    self.state.active_sheet_index()
                };
                state_dirty =
                    self.state
                        .move_koma_to_position(&koma_id, target_sheet_idx, target_index);
            }
            DesktopCommand::ExitOverview {
                sheet_id,
                index,
                koma_id,
            } => {
                let mut dirty = false;
                if let Some(sheet_id) = sheet_id {
                    let idx = self
                        .state
                        .sheets()
                        .iter()
                        .position(|s| s.id == sheet_id)
                        .ok_or_else(|| format!("Sheet not found: {sheet_id}"))?;
                    dirty |= self.state.switch_sheet(idx);
                } else if let Some(idx) = index {
                    dirty |= self.state.switch_sheet(idx);
                }
                if let Some(koma_id) = koma_id {
                    dirty |= self.state.focus_koma_by_id(&koma_id);
                }
                if self.state.mode == InputMode::Overview {
                    self.state.mode = InputMode::ContentInput;
                }
                state_dirty = dirty;
            }
            DesktopCommand::PaletteOpen { target } => {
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
                    let mut envs = vec![
                        ("KOMA_SOCKET".to_owned(), self.info.socket_path.clone()),
                        (
                            "KOMA_SHEET_ID".to_owned(),
                            self.state.current_sheet().id.to_string(),
                        ),
                    ];
                    if let Some(koma_id) = self.state.focused_koma().map(|k| k.id.to_string()) {
                        envs.push(("KOMA_KOMA_ID".to_owned(), koma_id));
                    }
                    if let Some(profile_id) = self.info.profile_id.clone() {
                        envs.push(("KOMA_PROFILE".to_owned(), profile_id));
                    }
                    let pending_toasts = Arc::clone(&self.pending_toasts);
                    std::thread::spawn(move || {
                        let msg = run_palette_command(&cmd_owned, shell.as_deref(), &envs);
                        if let Ok(mut queue) = pending_toasts.lock() {
                            queue.push_back(msg);
                        }
                    });
                    self.state.mode = InputMode::ContentInput;
                    state_dirty = false;
                    toast = Some(format!("Running: {cmd}"));
                } else {
                    let input = parse_open_koma_input_with_engine(
                        &expanded,
                        home_dir(),
                        self.config.search_engine,
                    )?;
                    let outcome = execute_workspace_command(
                        &mut self.state,
                        &self.config,
                        AppWorkspaceCommand::CreateKoma {
                            input,
                            recent: Some(raw.to_owned()),
                            caller: None,
                            options: None,
                        },
                    )?;
                    self.state.mode = InputMode::ContentInput;
                    state_dirty = outcome.state_dirty;
                    toast = outcome.toast;
                    launched_komas.extend(outcome.created_koma);
                }
            }
            DesktopCommand::ReloadConfig => {
                self.reload_config()?;
                state_dirty = false;
                toast = Some("Config reloaded".to_owned());
            }
            DesktopCommand::SetInputMode { mode } => {
                let next = match mode {
                    DesktopInputMode::ContentInput => InputMode::ContentInput,
                    DesktopInputMode::KomaMode => InputMode::KomaMode,
                    DesktopInputMode::WidthMode => InputMode::WidthMode,
                    DesktopInputMode::Overview => InputMode::Overview,
                };
                if next == InputMode::WidthMode && self.state.mode != InputMode::WidthMode {
                    toast = Some(
                        "Width Mode: 1-9 preset, +/- resize, f max, c center, Esc exit".to_owned(),
                    );
                }
                self.state.mode = next;
                state_dirty = false;
            }
            DesktopCommand::ToggleInputMode => {
                self.state.mode = match self.state.mode {
                    InputMode::ContentInput => InputMode::KomaMode,
                    InputMode::KomaMode | InputMode::WidthMode | InputMode::Overview => {
                        InputMode::ContentInput
                    }
                };
                state_dirty = false;
            }
            DesktopCommand::StowFocusedToDrawer => {
                let koma = self.state.stow_focused_koma_to_drawer()?;
                toast = Some(format!("Stowed {} to Drawer", koma.label));
                state_dirty = true;
            }
            DesktopCommand::MoveFocusedKoma { delta } => {
                state_dirty = self.state.move_focused_koma(delta);
            }
            DesktopCommand::MoveFocusedKomaToSheet { delta } => {
                state_dirty = self.state.move_focused_koma_to_sheet(delta);
            }
            DesktopCommand::DuplicateFocusedKoma => {
                let (session_list_command, shell_notice) =
                    duplicate_session_query(&self.state, &self.config);
                let extra_sessions = if let Some(cmd) = session_list_command {
                    match query_external_sessions(cmd, self.config.terminal.shell.as_deref()) {
                        Ok(names) => Some(names),
                        Err(err) => {
                            toast = Some(err);
                            None
                        }
                    }
                } else {
                    Some(Vec::new())
                };
                if let Some(extra_sessions) = extra_sessions {
                    let koma = self.state.duplicate_focused_koma(
                        &self.config.terminal.session_prefixes,
                        &extra_sessions,
                        None,
                    )?;
                    if let Some(msg) = shell_notice.filter(|_| koma.command().is_none()) {
                        toast = Some(msg.to_owned());
                    }
                    launched_komas.push(koma);
                    state_dirty = true;
                } else {
                    state_dirty = false;
                }
            }
            DesktopCommand::PlaceDrawerItem { koma_id } => {
                launched_komas.push(self.state.place_drawer_item(koma_id.as_ref())?);
                self.state.mode = InputMode::ContentInput;
                state_dirty = true;
            }
            DesktopCommand::DiscardDrawerItem { koma_id } => {
                let item = self.state.discard_drawer_item(koma_id.as_ref())?;
                toast = Some(format!("Discarded {}", item.label));
                state_dirty = true;
            }
            DesktopCommand::RestoreDrawerItem => {
                let item = self.state.restore_discarded_drawer_item()?;
                toast = Some(format!("Restored {} to Drawer", item.label));
                state_dirty = true;
            }
            DesktopCommand::PushNotification {
                koma_id,
                label,
                target,
            } => {
                let source = koma_id
                    .filter(|id| !id.as_str().is_empty())
                    .or_else(|| self.state.focused_koma().map(|k| k.id.clone()))
                    .unwrap_or_else(|| KomaId::from("system"));
                let title = label.as_deref().filter(|s| !s.is_empty()).unwrap_or("Koma");
                let body = target.as_deref().unwrap_or("");
                self.state.push_notification(source, title, body);
                state_dirty = true;
            }
            DesktopCommand::MarkNotificationRead {
                notification_id,
                unread,
            } => {
                self.state.mark_notification_read(
                    &NotificationId::from(notification_id),
                    unread.unwrap_or(false),
                )?;
                state_dirty = true;
            }
            DesktopCommand::FocusNotificationSource { notification_id } => {
                let id = notification_id.map(NotificationId::from);
                self.state.focus_notification_source(id.as_ref())?;
                self.state.mode = InputMode::ContentInput;
                state_dirty = true;
            }
            DesktopCommand::ApplyProgramStatus {
                koma_id,
                status_id,
                status_state,
                status_kind,
                status_progress,
                status_app,
                status_title,
                status_message,
            } => {
                if self.state.koma_by_id(&koma_id).is_some() {
                    let update = match status_state {
                        DesktopProgramStatusStateInput::Clear => {
                            let id = status_id.unwrap_or_default();
                            if id.is_empty() {
                                ProgramStatusUpdate::ClearAll
                            } else {
                                ProgramStatusUpdate::ClearTree { id }
                            }
                        }
                        other => {
                            let parsed_state = match other {
                                DesktopProgramStatusStateInput::Idle => ProgramStatusState::Idle,
                                DesktopProgramStatusStateInput::Working => {
                                    ProgramStatusState::Working
                                }
                                DesktopProgramStatusStateInput::Blocked => {
                                    ProgramStatusState::Blocked
                                }
                                DesktopProgramStatusStateInput::Done => ProgramStatusState::Done,
                                DesktopProgramStatusStateInput::Error => ProgramStatusState::Error,
                                DesktopProgramStatusStateInput::Clear => unreachable!(),
                            };
                            let parsed_kind = match status_kind
                                .unwrap_or(DesktopProgramStatusKind::None)
                            {
                                DesktopProgramStatusKind::None => ProgramStatusKind::None,
                                DesktopProgramStatusKind::Permission => {
                                    ProgramStatusKind::Permission
                                }
                                DesktopProgramStatusKind::Question => ProgramStatusKind::Question,
                                DesktopProgramStatusKind::Auth => ProgramStatusKind::Auth,
                            };
                            ProgramStatusUpdate::Report(ProgramStatusRecord {
                                id: status_id.unwrap_or_default(),
                                state: parsed_state,
                                kind: parsed_kind,
                                progress: status_progress,
                                app: status_app.unwrap_or_default(),
                                title: status_title.unwrap_or_default(),
                                message: status_message.unwrap_or_default(),
                            })
                        }
                    };
                    self.state.apply_program_status(&koma_id, update);
                }
                state_dirty = false;
            }
            DesktopCommand::ClearCompletedStatus { koma_id } => {
                if let Some(koma_id) = koma_id {
                    self.state.clear_completed_program_statuses(&koma_id);
                }
                state_dirty = false;
            }
            DesktopCommand::ClearActiveStatus { koma_id } => {
                if let Some(koma_id) = koma_id {
                    self.state.clear_active_program_statuses(&koma_id);
                }
                state_dirty = false;
            }
            DesktopCommand::FocusStatusSource { koma_id, index } => {
                if let Some(koma_id) = koma_id {
                    let active = self
                        .state
                        .status_entries()
                        .into_iter()
                        .any(|(id, _)| id == koma_id);
                    if !active || self.state.koma_by_id(&koma_id).is_none() {
                        return Err(format!("Status source koma no longer exists: {koma_id}"));
                    }
                    self.state.focus_koma_by_id(&koma_id);
                } else {
                    self.state.focus_status_source(index)?;
                }
                self.state.mode = InputMode::ContentInput;
                state_dirty = true;
            }
            other => {
                let app_cmd = match other {
                    DesktopCommand::SwitchSheet { index } => {
                        AppWorkspaceCommand::SwitchSheet { index }
                    }
                    DesktopCommand::SwitchSheetRelative { delta, wrap } => {
                        AppWorkspaceCommand::SwitchSheetRelative {
                            delta,
                            wrap: wrap.unwrap_or(false),
                        }
                    }
                    DesktopCommand::AddSheet => AppWorkspaceCommand::AddSheet,
                    DesktopCommand::AddNamedSheet { label, focus } => {
                        AppWorkspaceCommand::AddNamedSheet {
                            label,
                            focus: focus.unwrap_or(true),
                        }
                    }
                    DesktopCommand::MoveCurrentSheet { delta } => {
                        AppWorkspaceCommand::MoveCurrentSheet { delta }
                    }
                    DesktopCommand::RenameSheet { sheet_id, name } => {
                        AppWorkspaceCommand::RenameSheet { sheet_id, name }
                    }
                    DesktopCommand::RequestCloseCurrentSheet => {
                        AppWorkspaceCommand::RequestCloseCurrentSheet
                    }
                    DesktopCommand::CloseCurrentSheet => AppWorkspaceCommand::CloseCurrentSheet,
                    DesktopCommand::CloseSheet { sheet_id, force } => {
                        AppWorkspaceCommand::CloseSheetById {
                            sheet_id,
                            force: force.unwrap_or(false),
                        }
                    }
                    DesktopCommand::SaveSheetPreset { name } => {
                        AppWorkspaceCommand::SaveSheetPreset { name }
                    }
                    DesktopCommand::ApplySheetPreset { name } => {
                        AppWorkspaceCommand::ApplySheetPreset {
                            name,
                            home_dir: home_dir().map(ToOwned::to_owned),
                        }
                    }
                    DesktopCommand::FocusKoma { koma_id } => {
                        AppWorkspaceCommand::FocusKoma { koma_id }
                    }
                    DesktopCommand::FocusRelativeKoma { delta } => {
                        AppWorkspaceCommand::FocusRelativeKoma { delta }
                    }
                    DesktopCommand::SetKomaWidth { koma_id, width } => {
                        AppWorkspaceCommand::SetKomaWidth { koma_id, width }
                    }
                    DesktopCommand::ResizeFocusedKoma { step, usable_width } => {
                        AppWorkspaceCommand::ResizeFocusedKoma { step, usable_width }
                    }
                    DesktopCommand::ToggleMaximizeFocusedKoma => {
                        AppWorkspaceCommand::ToggleMaximizeFocusedKoma
                    }
                    DesktopCommand::ApplyWidthPreset { index } => {
                        AppWorkspaceCommand::ApplyWidthPreset { index }
                    }
                    DesktopCommand::CycleWidthPreset => AppWorkspaceCommand::CycleWidthPreset,
                    DesktopCommand::CreateKoma {
                        kind,
                        target,
                        label,
                        koma_id,
                        focus,
                    } => {
                        let input = match kind.unwrap_or(DesktopKomaKind::Terminal) {
                            DesktopKomaKind::Web => {
                                let url = target.unwrap_or_else(|| "about:blank".to_owned());
                                KomaInput::Web {
                                    label: label.unwrap_or_else(|| url.clone()),
                                    url,
                                }
                            }
                            DesktopKomaKind::Terminal => KomaInput::Terminal {
                                cwd: target,
                                command: None,
                            },
                        };
                        AppWorkspaceCommand::CreateKoma {
                            input,
                            recent: None,
                            caller: koma_id,
                            options: focus.map(|focus| InsertKomaOptions {
                                focus: if focus {
                                    KomaInsertFocus::Focus
                                } else {
                                    KomaInsertFocus::Preserve
                                },
                                placement: None,
                                width: None,
                            }),
                        }
                    }
                    DesktopCommand::CloseKoma {
                        koma_id,
                        prefer_left,
                    } => AppWorkspaceCommand::CloseKoma {
                        koma_id,
                        prefer_left: prefer_left.unwrap_or(false),
                    },
                    DesktopCommand::RenameKoma { koma_id, name } => {
                        AppWorkspaceCommand::RenameKoma { koma_id, name }
                    }
                    DesktopCommand::SetWebVimiumOverride {
                        koma_id,
                        vimium_override,
                    } => AppWorkspaceCommand::SetWebVimiumOverride {
                        koma_id,
                        value: vimium_override,
                    },
                    DesktopCommand::CloseFocusedKoma { prefer_left } => {
                        AppWorkspaceCommand::CloseFocusedKoma {
                            prefer_left: prefer_left.unwrap_or(false),
                        }
                    }
                    DesktopCommand::ReopenClosedKoma => AppWorkspaceCommand::ReopenClosedKoma,
                    DesktopCommand::ToggleOverview => AppWorkspaceCommand::ToggleOverview,
                    _ => unreachable!(),
                };

                let outcome = execute_workspace_command(&mut self.state, &self.config, app_cmd)?;
                state_dirty = outcome.state_dirty;
                toast = outcome.toast;
                launched_komas.extend(outcome.created_koma);
                launched_komas.extend(outcome.created_komas);
                for effect in outcome.effects {
                    if let WorkspaceEffect::ConfirmCloseSheet {
                        sheet_id,
                        label,
                        koma_count,
                    } = effect
                    {
                        confirm_close_sheet = Some(DesktopConfirmCloseSheet {
                            sheet_id,
                            label,
                            koma_count,
                        });
                    }
                }
            }
        }

        if state_dirty {
            self.save_state_logged();
        }

        Ok(DesktopCommandResult {
            created_koma_id: launched_komas.first().map(|koma| koma.id.clone()),
            snapshot: self.workspace_snapshot(),
            toast,
            confirm_close_sheet,
            terminal_launches: launched_komas
                .into_iter()
                .filter_map(|koma| match koma.content {
                    // A discarded terminal has lost its PTY. Never replay a one-shot command on undo.
                    _ if is_place_drawer => self.restored_terminal(&koma),
                    KomaContent::Terminal { cwd, command } => Some(DesktopTerminalLaunch {
                        koma_id: koma.id,
                        cwd,
                        command,
                    }),
                    KomaContent::Web { .. } => None,
                })
                .collect(),
        })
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
        let changed =
            self.state
                .update_koma_url(&KomaId::from(koma_id), normalized_url, Some(label));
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

    pub fn save_state(&self) -> Result<(), String> {
        if self.released || self.state_corrupt {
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

        self.save_state_logged();
        self.shutdown_ipc();
        if let Some(dir) = &self.profile_dir {
            let _ = clear_endpoint(dir);
        }
        drop(self.lock.take());
        drop(self.temp_user_data_dir.take());
        true
    }
}

fn run_shell_output(
    cmd: &str,
    shell: Option<&str>,
    envs: &[(String, String)],
    cwd: Option<PathBuf>,
) -> io::Result<std::process::Output> {
    #[cfg(windows)]
    let mut command = {
        let _ = shell;
        let mut c = Command::new("cmd");
        c.args(["/C", cmd]);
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
    for (k, v) in envs {
        command.env(k, v);
    }
    command.output()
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

impl Drop for DesktopSession {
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

fn status_state_str(state: ProgramStatusState) -> &'static str {
    match state {
        ProgramStatusState::Idle => "idle",
        ProgramStatusState::Working => "working",
        ProgramStatusState::Blocked => "blocked",
        ProgramStatusState::Done => "done",
        ProgramStatusState::Error => "error",
    }
}

fn status_kind_str(kind: ProgramStatusKind) -> Option<&'static str> {
    match kind {
        ProgramStatusKind::None => None,
        ProgramStatusKind::Permission => Some("permission"),
        ProgramStatusKind::Question => Some("question"),
        ProgramStatusKind::Auth => Some("auth"),
    }
}

pub fn encode_png_rgba_base64(width: u32, height: u32, rgba: &[u8]) -> Result<String, String> {
    use base64::engine::general_purpose::STANDARD;
    use base64::Engine as _;

    if width == 0 || height == 0 {
        return Err("PNG dimensions must be non-zero".to_owned());
    }
    let row_bytes = (width as usize)
        .checked_mul(4)
        .ok_or_else(|| "PNG row size overflow".to_owned())?;
    let expected = row_bytes
        .checked_mul(height as usize)
        .ok_or_else(|| "PNG buffer size overflow".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "PNG RGBA buffer length mismatch: expected {expected}, got {}",
            rgba.len()
        ));
    }

    let mut raw = Vec::with_capacity((row_bytes + 1) * (height as usize));
    for row in rgba.chunks_exact(row_bytes) {
        raw.push(0); // filter type 0 (None)
        raw.extend_from_slice(row);
    }

    // Zlib stream with stored (uncompressed) DEFLATE blocks.
    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut chunks = raw.chunks(65_535).peekable();
    while let Some(chunk) = chunks.next() {
        let is_last = chunks.peek().is_none();
        zlib.push(u8::from(is_last));
        let len = chunk.len() as u16;
        zlib.extend_from_slice(&len.to_le_bytes());
        zlib.extend_from_slice(&(!len).to_le_bytes());
        zlib.extend_from_slice(chunk);
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let mut png = Vec::with_capacity(zlib.len() + 64);
    png.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.extend_from_slice(&[8, 6, 0, 0, 0]); // 8-bit RGBA
    push_png_chunk(&mut png, *b"IHDR", &ihdr);
    push_png_chunk(&mut png, *b"IDAT", &zlib);
    push_png_chunk(&mut png, *b"IEND", &[]);
    Ok(STANDARD.encode(png))
}

fn push_png_chunk(out: &mut Vec<u8>, chunk_type: [u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    out.extend_from_slice(&chunk_type);
    out.extend_from_slice(data);
    let mut crc = crc32_update(0xffff_ffff, &chunk_type);
    crc = crc32_update(crc, data);
    out.extend_from_slice(&(!crc).to_be_bytes());
}

fn crc32_update(mut crc: u32, data: &[u8]) -> u32 {
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    crc
}

fn adler32(data: &[u8]) -> u32 {
    const MOD_ADLER: u32 = 65_521;
    let mut a: u32 = 1;
    let mut b: u32 = 0;
    for &byte in data {
        a = (a + u32::from(byte)) % MOD_ADLER;
        b = (b + a) % MOD_ADLER;
    }
    (b << 16) | a
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(unix)]
    use koma_ipc::protocol::{
        DrawerCommand, DrawerKeepArgs, IpcResponse, NotificationCommand, NotificationSendArgs,
        StatusCommand, StatusListArgs, TerminalCommand, TerminalNewArgs, WebCommand, WebNewArgs,
    };

    fn temp_root(name: &str) -> PathBuf {
        let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("koma-a02-{name}-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_restore_launches_only_configured_session_commands() {
        let root = temp_root("restore");
        let options = DesktopStartOptions {
            state_dir: Some(root.to_string_lossy().into_owned()),
            config_path: Some(root.join("config.toml").to_string_lossy().into_owned()),
            socket_path: Some(process_socket("restore")),
            ..DesktopStartOptions::default()
        };
        fs::write(
            root.join("config.toml"),
            "[terminal]\nsession_prefixes = ['tmux attach -t ']\n",
        )
        .unwrap();
        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(options.clone()).unwrap()
        else {
            panic!("fresh Profile should start");
        };
        let saved_cwd = root.to_string_lossy().into_owned();
        let one_shot = session.state.insert_koma_after_focused(
            "Shell".into(),
            KomaContent::terminal(None, Some("echo once".into())),
        );
        let attach = session.state.keep_koma_in_drawer(
            "Session".into(),
            KomaContent::terminal(
                Some(root.join("gone").to_string_lossy().into_owned()),
                Some("tmux attach -t work".into()),
            ),
        );
        session
            .state
            .insert_koma_after_focused("Web".into(), KomaContent::web("about:blank"));
        for path in [saved_cwd.clone(), "relative-dir".into()] {
            session
                .execute_workspace_command(DesktopCommand::UpdateTerminalCwd {
                    koma_id: one_shot.id.clone(),
                    target: path,
                })
                .unwrap();
        }
        session.state.focus_koma_by_id(&one_shot.id);
        session.state.stow_focused_koma_to_drawer().unwrap();
        session
            .state
            .discard_drawer_item(Some(&one_shot.id))
            .unwrap();
        session.state.restore_discarded_drawer_item().unwrap();
        let placed = session
            .execute_workspace_command(DesktopCommand::PlaceDrawerItem {
                koma_id: Some(one_shot.id.clone()),
            })
            .unwrap();
        assert_eq!(placed.terminal_launches[0].command, None);
        drop(session);
        let DesktopStartOutcome::Started(session) = DesktopSession::start(options).unwrap() else {
            panic!("saved Profile should reopen");
        };
        assert_eq!(
            session.restored_terminals(),
            [
                DesktopTerminalLaunch {
                    koma_id: one_shot.id,
                    cwd: Some(saved_cwd),
                    command: None,
                },
                DesktopTerminalLaunch {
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
    fn desktop_shortcuts_reflect_global_overrides_and_unbinds() {
        let config = Config::parse(
            r#"
            [keybindings.global]
            "mod+shift+o" = "none"
            "mod+shift+y" = "toggle_overview"
            "mod+t" = "toggle_sheet_menu"

            [keybindings.koma]
            "x" = "none"
            "z" = "close_koma"
            "ctrl+alt+k" = "open_palette"

            [keybindings.overview]
            "o" = "none"
            "q" = "exit_overview"
            "#,
        )
        .unwrap();
        let snapshot = DesktopConfigSnapshot::from_config(&config);
        let bindings = &snapshot.workspace_shortcuts;
        let (primary, shifted_primary) = if crate::input::PRIMARY_IS_LOGO {
            ("cmd", "shift+cmd")
        } else {
            ("ctrl", "ctrl+shift")
        };
        fn chords<'a>(list: &'a [DesktopWorkspaceShortcut], action: &str) -> Vec<&'a str> {
            list.iter()
                .filter(|binding| binding.action == action)
                .map(|binding| binding.chord.as_str())
                .collect()
        }
        assert_eq!(
            chords(bindings, "toggle-overview"),
            [format!("{shifted_primary}+y")]
        );
        assert_eq!(chords(bindings, "toggle-input-mode"), ["ctrl+comma"]);
        assert!(chords(bindings, "palette").is_empty());
        let mut sheet_chords = [format!("{shifted_primary}+s"), format!("{primary}+t")];
        sheet_chords.sort();
        assert_eq!(chords(bindings, "sheet-overlay"), sheet_chords);
        assert_eq!(
            chords(&snapshot.koma_shortcuts, "close-focused-koma"),
            ["z"]
        );
        assert!(chords(&snapshot.koma_shortcuts, "palette").contains(&"ctrl+alt+k"));
        assert!(chords(&snapshot.overview_shortcuts, "exit-overview").contains(&"q"));
        assert!(!chords(&snapshot.overview_shortcuts, "exit-overview").contains(&"o"));
    }

    #[test]
    fn desktop_config_reflects_ghostty_settings() {
        let cfg = Config::parse("[scale]\nterminal = 1.5\n").unwrap();
        let ghostty = crate::data::ghostty_config::TerminalSettings {
            copy_on_select: true,
            font_family: vec!["JetBrains Mono".into(), "Symbols Nerd Font".into()],
            font_size: Some(14.0),
            cell_height: Some(crate::data::ghostty_config::CellHeight::Percent(20)),
            ..Default::default()
        };
        let snapshot = DesktopConfigSnapshot::from_config_and_terminal(&cfg, &ghostty);
        assert!(snapshot.terminal_copy_on_select);
        assert_eq!(
            snapshot.terminal_font_family,
            ["JetBrains Mono", "Symbols Nerd Font"]
        );
        assert!((snapshot.terminal_font_size - 21.0).abs() < 1e-6);
        assert!((snapshot.terminal_cell_height_scale - 1.2).abs() < 1e-6);
        assert!((snapshot.terminal_cell_height_pixels - 0.0).abs() < 1e-6);

        let px_ghostty = crate::data::ghostty_config::TerminalSettings {
            cell_height: Some(crate::data::ghostty_config::CellHeight::Pixels(3)),
            ..Default::default()
        };
        let px_snapshot = DesktopConfigSnapshot::from_config_and_terminal(&cfg, &px_ghostty);
        assert!((px_snapshot.terminal_cell_height_scale - 1.0).abs() < 1e-6);
        assert!((px_snapshot.terminal_cell_height_pixels - 3.0).abs() < 1e-6);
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
    #[test]
    fn desktop_session_isolates_two_profiles_and_private_and_delegates_duplicate() {
        let root = temp_root("isolation");
        let cfg_path = root.join("config.toml");
        fs::write(&cfg_path, "koma_gap = 20.0\n").unwrap();

        let DesktopStartOutcome::Started(mut work) = DesktopSession::start(DesktopStartOptions {
            profile: Some("work".into()),
            create_profile: Some(true),
            state_dir: Some(root.display().to_string()),
            config_path: Some(cfg_path.display().to_string()),
            ..Default::default()
        })
        .unwrap() else {
            panic!("expected work to start");
        };

        let DesktopStartOutcome::Started(mut personal) =
            DesktopSession::start(DesktopStartOptions {
                profile: Some("personal".into()),
                create_profile: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected personal to start");
        };

        let DesktopStartOutcome::Started(mut priv_session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected private to start");
        };

        let id = private_id(std::process::id());
        assert_eq!(priv_session.info().session_id, id);
        assert_eq!(
            fs::read_to_string(workspaces::private_endpoint_path(&root, &id))
                .unwrap()
                .trim(),
            priv_session.info().socket_path
        );
        assert_ne!(work.info().user_data_dir, personal.info().user_data_dir);
        assert_ne!(work.info().user_data_dir, priv_session.info().user_data_dir);
        assert_ne!(work.info().web_partition, personal.info().web_partition);
        assert_ne!(work.info().socket_path, personal.info().socket_path);
        assert_ne!(work.info().socket_path, priv_session.info().socket_path);
        assert!(work.info().web_partition.starts_with("persist:"));
        assert!(!priv_session.info().web_partition.starts_with("persist:"));
        assert!(priv_session.info().state_dir.is_none());

        // Re-requesting `work` delegates to the running instance via IPC.
        let handle = thread::spawn({
            let root = root.clone();
            move || {
                DesktopSession::start(DesktopStartOptions {
                    profile: Some("work".into()),
                    state_dir: Some(root.display().to_string()),
                    config_path: Some(cfg_path.display().to_string()),
                    ..Default::default()
                })
            }
        });

        let deadline = Instant::now() + Duration::from_secs(3);
        let mut focused = false;
        while Instant::now() < deadline {
            if work.poll_events().focus_window {
                focused = true;
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(
            focused,
            "expected existing work session to receive focus_window"
        );

        let delegated = handle.join().unwrap().unwrap();
        assert!(matches!(
            delegated,
            DesktopStartOutcome::DelegatedToExisting { ref profile_id, .. } if profile_id == "work"
        ));

        // Single-release idempotency
        let priv_user_data = PathBuf::from(&priv_session.info().user_data_dir);
        assert!(priv_user_data.exists());
        assert!(priv_session.shutdown());
        assert!(!priv_session.shutdown());
        assert!(!priv_user_data.exists());

        assert!(work.shutdown());
        assert!(!work.shutdown());
        assert!(personal.shutdown());
        let _ = fs::remove_dir_all(root);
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

        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                profile: Some("work".into()),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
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
        let DesktopStartOutcome::Started(mut session2) =
            DesktopSession::start(DesktopStartOptions {
                profile: Some("work".into()),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected restart");
        };
        assert_eq!(session2.info().config.default_gap, 28.0);
        fs::write(&cfg_path, "broken = [").unwrap();
        assert!(session2.reload_config().is_err());
        assert_eq!(session2.info().config.default_gap, 28.0);
        assert!(session2.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn desktop_session_palette_drawer_notifications_and_status_lifecycle() {
        let root = temp_root("u03-lifecycle");
        let cfg_path = root.join("config.toml");
        fs::write(&cfg_path, "[aliases]\ngh = \"https://github.com\"\n").unwrap();

        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected private session");
        };

        // 1. Palette open (alias, URL, search), reload-config, and mode switching.
        let alias_candidates = session.palette_candidates("gh");
        assert!(alias_candidates
            .iter()
            .any(|c| c.action_kind == DesktopPaletteActionKind::OpenInput
                && c.payload == "https://github.com"));

        let res_web = session
            .execute_workspace_command(DesktopCommand::PaletteOpen {
                target: ":gh".into(),
            })
            .unwrap();
        assert_eq!(res_web.snapshot.mode, DesktopInputMode::ContentInput);
        let k_web = res_web.snapshot.sheets[0].komas[0].id.clone();
        assert_eq!(
            res_web.snapshot.sheets[0].komas[0].detail,
            "https://github.com"
        );

        let res_search = session
            .execute_workspace_command(DesktopCommand::PaletteOpen {
                target: "rust lang".into(),
            })
            .unwrap();
        let k_search = res_search.snapshot.sheets[0]
            .focused_koma_id
            .clone()
            .unwrap();
        assert_ne!(k_search, k_web);

        // Closing the middle Koma in Koma Mode should select its right neighbor.
        session.state.focus_koma_by_id(&k_web);
        session
            .state
            .insert_koma_after_focused("Middle".into(), KomaContent::web("about:blank"));
        let closed = session
            .execute_workspace_command(DesktopCommand::CloseFocusedKoma { prefer_left: None })
            .unwrap();
        assert_eq!(
            closed.snapshot.sheets[0].focused_koma_id.as_ref(),
            Some(&k_search)
        );

        // Reload config picks up new gap.
        fs::write(
            &cfg_path,
            "[layout]\ngap = 24\n[aliases]\ngh = \"https://github.com\"\n",
        )
        .unwrap();
        let res_reload = session
            .execute_workspace_command(DesktopCommand::ReloadConfig)
            .unwrap();
        assert_eq!(res_reload.snapshot.config.default_gap, 24.0);
        assert_eq!(res_reload.toast.as_deref(), Some("Config reloaded"));

        // Mode toggle: ContentInput -> KomaMode -> ContentInput.
        let res_mode = session
            .execute_workspace_command(DesktopCommand::ToggleInputMode)
            .unwrap();
        assert_eq!(res_mode.snapshot.mode, DesktopInputMode::KomaMode);
        let res_mode2 = session
            .execute_workspace_command(DesktopCommand::SetInputMode {
                mode: DesktopInputMode::ContentInput,
            })
            .unwrap();
        assert_eq!(res_mode2.snapshot.mode, DesktopInputMode::ContentInput);

        // 2. Drawer stow, discard, restore, and place.
        let res_stow = session
            .execute_workspace_command(DesktopCommand::StowFocusedToDrawer)
            .unwrap();
        assert_eq!(res_stow.snapshot.drawer.len(), 1);
        assert_eq!(res_stow.snapshot.drawer[0].id, k_search);

        let res_discard = session
            .execute_workspace_command(DesktopCommand::DiscardDrawerItem {
                koma_id: Some(k_search.clone()),
            })
            .unwrap();
        assert!(res_discard.snapshot.drawer.is_empty());

        let res_restore = session
            .execute_workspace_command(DesktopCommand::RestoreDrawerItem)
            .unwrap();
        assert_eq!(res_restore.snapshot.drawer.len(), 1);
        assert_eq!(res_restore.snapshot.drawer[0].id, k_search);

        let res_place = session
            .execute_workspace_command(DesktopCommand::PlaceDrawerItem {
                koma_id: Some(k_search.clone()),
            })
            .unwrap();
        assert!(res_place.snapshot.drawer.is_empty());
        assert_eq!(
            res_place.snapshot.sheets[0].focused_koma_id.as_ref(),
            Some(&k_search)
        );

        // 3. Notifications: unread/read, focus source, and closed-Koma non-misdirection.
        let res_notif = session
            .execute_workspace_command(DesktopCommand::PushNotification {
                koma_id: Some(k_web.clone()),
                label: Some("Build".into()),
                target: Some("Ready".into()),
            })
            .unwrap();
        assert_eq!(res_notif.snapshot.unread_notification_count, 1);
        let nid = res_notif.snapshot.notifications[0].id.clone();

        let res_focus_n = session
            .execute_workspace_command(DesktopCommand::FocusNotificationSource {
                notification_id: Some(nid.clone()),
            })
            .unwrap();
        assert_eq!(res_focus_n.snapshot.unread_notification_count, 0);
        assert_eq!(
            res_focus_n.snapshot.sheets[0].focused_koma_id.as_ref(),
            Some(&k_web)
        );

        let res_unread = session
            .execute_workspace_command(DesktopCommand::MarkNotificationRead {
                notification_id: nid.clone(),
                unread: Some(true),
            })
            .unwrap();
        assert_eq!(res_unread.snapshot.unread_notification_count, 1);

        // 4. Status: progress, done, focus source, and closed-Koma guard.
        let res_status = session
            .execute_workspace_command(DesktopCommand::ApplyProgramStatus {
                koma_id: k_web.clone(),
                status_id: Some("cargo".into()),
                status_state: DesktopProgramStatusStateInput::Working,
                status_kind: None,
                status_progress: Some(60),
                status_app: Some("cargo".into()),
                status_title: Some("Building".into()),
                status_message: Some("compiling".into()),
            })
            .unwrap();
        assert_eq!(res_status.snapshot.statuses.len(), 1);
        assert_eq!(res_status.snapshot.statuses[0].progress, Some(60));

        // Focus k_search, then close k_web.
        session
            .execute_workspace_command(DesktopCommand::FocusKoma { koma_id: k_search })
            .unwrap();
        let res_closed = session
            .execute_workspace_command(DesktopCommand::CloseKoma {
                koma_id: k_web.clone(),
                prefer_left: None,
            })
            .unwrap();
        assert!(res_closed.snapshot.statuses.is_empty());
        assert!(!res_closed.snapshot.notifications[0].source_exists);

        // Focusing notification or status for closed k_web must fail and NOT focus k_search or any new koma.
        assert!(session
            .execute_workspace_command(DesktopCommand::FocusNotificationSource {
                notification_id: Some(nid),
            })
            .is_err());
        assert!(session
            .execute_workspace_command(DesktopCommand::FocusStatusSource {
                koma_id: Some(k_web.clone()),
                index: None,
            })
            .is_err());

        // Late status update for closed k_web is ignored.
        let res_late = session
            .execute_workspace_command(DesktopCommand::ApplyProgramStatus {
                koma_id: k_web,
                status_id: Some("cargo".into()),
                status_state: DesktopProgramStatusStateInput::Done,
                status_kind: None,
                status_progress: None,
                status_app: None,
                status_title: None,
                status_message: None,
            })
            .unwrap();
        assert!(res_late.snapshot.statuses.is_empty());

        assert!(session.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn desktop_session_ipc_dispatches_all_families_and_fails_fast_on_shutdown() {
        use koma_ipc::protocol::{KomaCommand, KomaListArgs, SheetCommand};

        let root = PathBuf::from("/tmp").join(format!("koma-ipc-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let cfg_path = root.join("config.toml");
        fs::write(&cfg_path, "[layout]\ngap = 12\n").unwrap();

        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                profile: Some("alpha".into()),
                create_profile: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(cfg_path.display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected Started");
        };
        let sock = session.info().socket_path.clone();

        let round_trip_with_batch = |session: &mut DesktopSession, req: IpcRequest| {
            let sock_clone = sock.clone();
            let handle = thread::spawn(move || send_request(&sock_clone, &req));
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let batch = session.poll_events();
                if batch.handled_requests > 0 {
                    break (handle.join().unwrap().unwrap(), batch);
                }
                assert!(Instant::now() < deadline, "timed out polling IPC request");
                thread::sleep(Duration::from_millis(5));
            }
        };
        let round_trip = |session: &mut DesktopSession, req: IpcRequest| -> IpcResponse {
            round_trip_with_batch(session, req).0
        };

        // 1. Profile mismatch rejection.
        let mut wrong_profile = IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::Health));
        wrong_profile.profile_id = Some("beta".into());
        let err = round_trip(&mut session, wrong_profile)
            .into_result()
            .unwrap_err();
        assert!(err.contains("different Profile"), "unexpected error: {err}");

        for expected in [DesktopInputMode::Overview, DesktopInputMode::ContentInput] {
            let (response, batch) = round_trip_with_batch(
                &mut session,
                IpcRequest::new(IpcCommand::Sheet(SheetCommand::OverviewToggle)),
            );
            assert!(matches!(response.into_result().unwrap(), IpcPayload::Ack));
            assert!(
                batch.state_changed,
                "a mode-only change must reach the window"
            );
            assert_eq!(session.workspace_snapshot().mode, expected);
        }

        // 2. Workspace, Sheet, Koma, Drawer, Notification, Status.
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::Health))
            )
            .into_result()
            .unwrap(),
            IpcPayload::Ack
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Sheet(SheetCommand::New {
                    label: "Work".into(),
                    focus: true,
                }))
            )
            .into_result()
            .unwrap(),
            IpcPayload::SheetId { .. }
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                    sheet_id: None,
                })))
            )
            .into_result()
            .unwrap(),
            IpcPayload::KomaList { .. }
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Drawer(DrawerCommand::Keep(DrawerKeepArgs {
                    input: "https://example.com".into(),
                    title: Some("Example".into()),
                    koma_api: false,
                })))
            )
            .into_result()
            .unwrap(),
            IpcPayload::WebKoma(_)
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Drawer(DrawerCommand::List))
            )
            .into_result()
            .unwrap(),
            IpcPayload::DrawerList { .. }
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Notification(NotificationCommand::Send(
                    NotificationSendArgs {
                        koma_id: None,
                        title: Some("Done".into()),
                        body: "OK".into(),
                    }
                )))
            )
            .into_result()
            .unwrap(),
            IpcPayload::NotificationSent { .. }
        ));
        assert!(matches!(
            round_trip(
                &mut session,
                IpcRequest::new(IpcCommand::Status(StatusCommand::List(
                    StatusListArgs::default()
                )))
            )
            .into_result()
            .unwrap(),
            IpcPayload::StatusList { .. }
        ));

        // 3. Terminal & Web runtime forwarding + resolve_ipc_request.
        let sock_term = sock.clone();
        let term_handle = thread::spawn(move || {
            send_request(
                &sock_term,
                &IpcRequest::new(IpcCommand::Terminal(TerminalCommand::New(
                    TerminalNewArgs {
                        cwd: Some("/tmp".into()),
                        run: Some("echo ok".into()),
                        ..Default::default()
                    },
                ))),
            )
        });
        let mut term_req_id = None;
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let batch = session.poll_events();
            if let Some(req) = batch.terminal_requests.first() {
                assert_eq!(req.op, "new");
                term_req_id = Some(req.request_id);
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert!(session.resolve_ipc_request(term_req_id.unwrap(), true, None, None, None));
        assert!(matches!(
            term_handle.join().unwrap().unwrap().into_result().unwrap(),
            IpcPayload::KomaId { .. }
        ));

        // 4. In-flight Web request fails fast on shutdown (no 10s timeout).
        let sock_web = sock.clone();
        let web_handle = thread::spawn(move || {
            send_request(
                &sock_web,
                &IpcRequest::new(IpcCommand::Web(WebCommand::New(WebNewArgs {
                    url: "https://example.com".into(),
                    wait: true,
                    ..Default::default()
                }))),
            )
        });
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            let batch = session.poll_events();
            if !batch.web_requests.is_empty() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let started_shutdown = Instant::now();
        assert!(session.shutdown());
        let shutdown_err = web_handle
            .join()
            .unwrap()
            .unwrap()
            .into_result()
            .unwrap_err();
        assert!(
            shutdown_err.contains("shutting down"),
            "unexpected shutdown error: {shutdown_err}"
        );
        assert!(started_shutdown.elapsed() < Duration::from_secs(2));
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn parse_private_env_handles_falsy_values() {
        for falsy in [
            None,
            Some(""),
            Some("0"),
            Some("false"),
            Some("FALSE"),
            Some("no"),
            Some("off"),
        ] {
            assert!(!parse_private_env(falsy), "expected false for {falsy:?}");
        }
        for truthy in [Some("1"), Some("true"), Some("yes")] {
            assert!(parse_private_env(truthy), "expected true for {truthy:?}");
        }
    }

    #[test]
    fn desktop_config_exposes_theme_search_engine_shell_and_ghostty_extras() {
        let cfg = Config::parse(
            r##"
[web]
search_engine = "brave"

[theme]
appearance = "system"
accent = "#3b82f6cc"

[terminal]
shell = "pwsh"
"##,
        )
        .unwrap();
        let ghostty = crate::data::ghostty_config::TerminalSettings {
            font_family_bold: vec!["JetBrains Mono Bold".into()],
            bold_weight: Some(700.0),
            ligatures: true,
            ..Default::default()
        };
        let snapshot = DesktopConfigSnapshot::from_config_and_terminal(&cfg, &ghostty);
        assert_eq!(snapshot.web_search_engine, DesktopSearchEngine::Brave);
        assert_eq!(snapshot.theme_appearance, DesktopThemeAppearance::System);
        assert_eq!(snapshot.theme_accent.as_deref(), Some("#3b82f6cc"));
        assert_eq!(snapshot.terminal_shell.as_deref(), Some("pwsh"));
        assert_eq!(snapshot.terminal_font_family_bold, ["JetBrains Mono Bold"]);
        assert_eq!(snapshot.terminal_bold_weight, Some(700.0));
        assert!(snapshot.terminal_ligatures);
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

    #[cfg(unix)]
    #[test]
    fn close_koma_defaults_to_right_and_supports_focus_left() {
        let root = temp_root("close-focus-dir");
        let config_path = root.join("config.toml");
        fs::create_dir_all(&root).unwrap();
        fs::write(&config_path, "").unwrap();
        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(config_path.display().to_string()),
                socket_path: Some(root.join("k.sock").display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected started session");
        };
        let a = session
            .execute_workspace_command(DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Web),
                target: None,
                label: None,
                koma_id: None,
                focus: None,
            })
            .unwrap();
        let a_id = a.created_koma_id.unwrap();
        assert_eq!(a.snapshot.sheets[0].komas[0].detail, "about:blank");
        let b_id = session
            .execute_workspace_command(DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Terminal),
                target: None,
                label: None,
                koma_id: None,
                focus: None,
            })
            .unwrap()
            .created_koma_id
            .unwrap();
        let c_id = session
            .execute_workspace_command(DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Terminal),
                target: None,
                label: None,
                koma_id: None,
                focus: None,
            })
            .unwrap()
            .created_koma_id
            .unwrap();
        // Focus middle koma B, then close it -> should focus right (C).
        session
            .execute_workspace_command(DesktopCommand::FocusKoma {
                koma_id: b_id.clone(),
            })
            .unwrap();
        let after_close = session
            .execute_workspace_command(DesktopCommand::CloseKoma {
                koma_id: b_id,
                prefer_left: None,
            })
            .unwrap();
        assert_eq!(
            after_close.snapshot.sheets[0].focused_koma_id.as_ref(),
            Some(&c_id)
        );
        // Close focused right koma C with prefer_left: true -> focuses A.
        let after_left = session
            .execute_workspace_command(DesktopCommand::CloseFocusedKoma {
                prefer_left: Some(true),
            })
            .unwrap();
        assert_eq!(
            after_left.snapshot.sheets[0].focused_koma_id.as_ref(),
            Some(&a_id)
        );
        assert!(session.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn duplicate_focused_koma_queries_session_list_command() {
        let root = temp_root("dup-session-query");
        let config_path = root.join("config.toml");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            &config_path,
            "[terminal]\nshell = \"/bin/sh\"\nsession_prefixes = [\"zmx attach \"]\nsession_list_command = \"printf 'work\\\\nwork-2\\\\n'\"\n",
        )
        .unwrap();
        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(config_path.display().to_string()),
                socket_path: Some(root.join("k.sock").display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected started session");
        };
        session
            .execute_workspace_command(DesktopCommand::PaletteOpen {
                target: ":terminal ~ zmx attach work".to_owned(),
            })
            .unwrap();
        let dup = session
            .execute_workspace_command(DesktopCommand::DuplicateFocusedKoma)
            .unwrap();
        assert_eq!(
            dup.terminal_launches
                .first()
                .and_then(|l| l.command.as_deref()),
            Some("zmx attach work-3")
        );
        assert!(session.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn reopen_and_sheet_preset_return_terminal_launches_and_metadata_updates() {
        let root = temp_root("term-launches");
        let config_path = root.join("config.toml");
        fs::write(
            &config_path,
            "[[sheet_presets]]\nname = \"Dev\"\nkomas = [\":terminal\", \":terminal\"]\n",
        )
        .unwrap();
        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                config_path: Some(config_path.display().to_string()),
                socket_path: Some(root.join("k.sock").display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected started session");
        };

        let applied = session
            .execute_workspace_command(DesktopCommand::ApplySheetPreset {
                name: "Dev".to_owned(),
            })
            .unwrap();
        assert_eq!(applied.terminal_launches.len(), 2);

        let first_id = applied.terminal_launches[0].koma_id.clone();
        let titled = session
            .execute_workspace_command(DesktopCommand::UpdateTerminalTitle {
                koma_id: first_id.clone(),
                label: "nvim".to_owned(),
            })
            .unwrap();
        let active_sheet = &titled.snapshot.sheets[titled.snapshot.active_sheet_index];
        assert_eq!(active_sheet.komas[0].label, "nvim");

        session
            .execute_workspace_command(DesktopCommand::ApplyProgramStatus {
                koma_id: first_id.clone(),
                status_state: DesktopProgramStatusStateInput::Working,
                status_id: Some("build".to_owned()),
                status_kind: None,
                status_progress: None,
                status_app: None,
                status_title: None,
                status_message: None,
            })
            .unwrap();
        let cleared = session
            .execute_workspace_command(DesktopCommand::ClearActiveStatus {
                koma_id: Some(first_id.clone()),
            })
            .unwrap();
        assert!(cleared.snapshot.statuses.is_empty());

        session
            .execute_workspace_command(DesktopCommand::CloseKoma {
                koma_id: first_id,
                prefer_left: None,
            })
            .unwrap();
        let reopened = session
            .execute_workspace_command(DesktopCommand::ReopenClosedKoma)
            .unwrap();
        assert_eq!(reopened.terminal_launches.len(), 1);
        assert!(session.shutdown());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn width_mode_transitions_through_desktop_session_sot() {
        let root = temp_root("width-mode-sot");
        let DesktopStartOutcome::Started(mut session) =
            DesktopSession::start(DesktopStartOptions {
                private: Some(true),
                state_dir: Some(root.display().to_string()),
                socket_path: Some(root.join("k.sock").display().to_string()),
                ..Default::default()
            })
            .unwrap()
        else {
            panic!("expected started session");
        };
        session
            .execute_workspace_command(DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Terminal),
                target: None,
                label: None,
                koma_id: None,
                focus: Some(true),
            })
            .unwrap();

        let entered = session
            .execute_workspace_command(DesktopCommand::SetInputMode {
                mode: DesktopInputMode::WidthMode,
            })
            .unwrap();
        assert_eq!(entered.snapshot.mode, DesktopInputMode::WidthMode);
        assert!(entered
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("Width Mode")));

        // Re-setting WidthMode (e.g. restoring after overlay Esc) does not repeat the help toast.
        let restored = session
            .execute_workspace_command(DesktopCommand::SetInputMode {
                mode: DesktopInputMode::WidthMode,
            })
            .unwrap();
        assert_eq!(restored.snapshot.mode, DesktopInputMode::WidthMode);
        assert_eq!(restored.toast, None);

        let applied = session
            .execute_workspace_command(DesktopCommand::ApplyWidthPreset { index: 0 })
            .unwrap();
        assert_eq!(applied.snapshot.mode, DesktopInputMode::ContentInput);

        session
            .execute_workspace_command(DesktopCommand::SetInputMode {
                mode: DesktopInputMode::WidthMode,
            })
            .unwrap();
        let toggled = session
            .execute_workspace_command(DesktopCommand::ToggleInputMode)
            .unwrap();
        assert_eq!(toggled.snapshot.mode, DesktopInputMode::ContentInput);

        assert!(session.shutdown());
        let _ = fs::remove_dir_all(root);
    }
}
