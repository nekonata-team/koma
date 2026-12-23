//! Desktop Profile / Private session registry and lifecycle bridge.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use koma_app::palette::DesktopPaletteCandidate;
use koma_app::profile::{
    DesktopCommandRequest, DesktopCommandResult, DesktopConfigSnapshot, DesktopEventBatch,
    DesktopSession, DesktopStartOptions, DesktopStartOutcome, DesktopTerminalLaunch,
    DesktopWorkspaceSnapshot,
};

static SESSIONS: OnceLock<Mutex<HashMap<String, DesktopSession>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, DesktopSession>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

#[derive(Clone, Debug, PartialEq)]
pub struct StartSessionResult {
    pub status: String,
    pub session_id: String,
    pub is_private: bool,
    pub profile_id: Option<String>,
    pub state_dir: Option<String>,
    pub user_data_dir: String,
    pub web_partition: String,
    pub socket_path: String,
    pub warnings: Vec<String>,
    pub config: DesktopConfigSnapshot,
    pub restored_terminals: Vec<DesktopTerminalLaunch>,
}

impl StartSessionResult {
    fn from_started(session: &DesktopSession) -> Self {
        let info = session.info().clone();
        Self {
            status: "started".to_owned(),
            session_id: info.session_id,
            is_private: info.is_private,
            profile_id: info.profile_id,
            state_dir: info.state_dir,
            user_data_dir: info.user_data_dir,
            web_partition: info.web_partition,
            socket_path: info.socket_path,
            warnings: info.warnings,
            config: info.config,
            restored_terminals: session.restored_terminals(),
        }
    }

    fn from_delegated(profile_id: String, socket: String) -> Self {
        Self {
            status: "delegated".to_owned(),
            session_id: profile_id.clone(),
            is_private: false,
            profile_id: Some(profile_id),
            state_dir: None,
            user_data_dir: String::new(),
            web_partition: String::new(),
            socket_path: socket,
            warnings: Vec::new(),
            restored_terminals: Vec::new(),
            config: DesktopConfigSnapshot::from_config(&koma_app::data::config::Config::default()),
        }
    }
}

pub fn start_session(options: DesktopStartOptions) -> Result<StartSessionResult, String> {
    match DesktopSession::start(options)? {
        DesktopStartOutcome::DelegatedToExisting { profile_id, socket } => {
            Ok(StartSessionResult::from_delegated(profile_id, socket))
        }
        DesktopStartOutcome::Started(session) => {
            let result = StartSessionResult::from_started(&session);
            let mut guard = sessions()
                .lock()
                .map_err(|_| "Desktop session registry poisoned".to_owned())?;
            guard.insert(result.session_id.clone(), session);
            Ok(result)
        }
    }
}

pub fn poll_events(session_id: &str) -> Result<DesktopEventBatch, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    Ok(session.poll_events())
}

pub fn reload_config(
    session_id: &str,
    host_dark: Option<bool>,
) -> Result<DesktopConfigSnapshot, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    session.reload_config_with_host_dark(host_dark)
}

pub fn get_workspace(session_id: &str) -> Result<DesktopWorkspaceSnapshot, String> {
    let guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    Ok(session.workspace_snapshot())
}

pub fn palette_candidates(
    session_id: &str,
    query: &str,
    profiles: bool,
) -> Result<Vec<DesktopPaletteCandidate>, String> {
    let guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    if profiles {
        return session.profile_candidates(query);
    }
    Ok(session.palette_candidates(query))
}

pub fn open_workspace(
    session_id: &str,
    action: &str,
    raw: Option<&str>,
    complete: impl FnOnce(Result<(), String>) + Send + 'static,
) {
    let Ok(guard) = sessions().lock() else {
        return complete(Err("Desktop session registry poisoned".into()));
    };
    let Some(session) = guard.get(session_id) else {
        return complete(Err(format!("Unknown desktop session: {session_id}")));
    };
    match (action, raw) {
        ("open-private-workspace", None) => {
            session.open_private_workspace(move |result| complete(result.map(|_| ())));
        }
        ("new-profile" | "switch-profile", Some(name)) => {
            let id = match koma_core::model::ProfileId::parse(name) {
                Ok(id) => id,
                Err(err) => return complete(Err(err)),
            };
            session.open_profile(id, action == "new-profile", move |result| {
                complete(result.map(|_| ()))
            });
        }
        _ => complete(Err("Invalid Workspace launch request".into())),
    }
}

pub fn execute_command(
    session_id: &str,
    req: DesktopCommandRequest,
) -> Result<DesktopCommandResult, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    session.execute_workspace_command(req)
}

pub fn update_web_url(
    session_id: &str,
    koma_id: &str,
    url: &str,
    label: Option<&str>,
) -> Result<bool, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    session.update_web_url(koma_id, url, label)
}

pub fn resolve_ipc_request(
    session_id: &str,
    request_id: u64,
    ok: bool,
    value: Option<String>,
    secondary: Option<String>,
    error: Option<String>,
) -> Result<bool, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    Ok(session.resolve_ipc_request(request_id, ok, value, secondary, error))
}

/// Shuts down and releases a session at most once. Returns `true` if released now.
pub fn shutdown_session(session_id: &str) -> bool {
    let Ok(mut guard) = sessions().lock() else {
        return false;
    };
    let Some(mut session) = guard.remove(session_id) else {
        return false;
    };
    session.shutdown()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    #[cfg(unix)]
    #[test]
    fn registry_enforces_single_release_on_shutdown() {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("koma-desktop-reg-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let started = start_session(DesktopStartOptions {
            private: true,
            state_dir: Some(root.display().to_string()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(started.status, "started");
        assert!(started.is_private);

        assert!(shutdown_session(&started.session_id));
        assert!(!shutdown_session(&started.session_id));
        assert!(poll_events(&started.session_id).is_err());

        let _ = fs::remove_dir_all(root);
    }

    #[cfg(unix)]
    #[test]
    fn workspace_commands_preserve_focus_order_and_restore_presets_on_restart() {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("ku01-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let sock = root.join("k.sock").display().to_string();

        let started = start_session(DesktopStartOptions {
            profile: Some("default".to_owned()),
            state_dir: Some(root.display().to_string()),
            socket_path: Some(sock.clone()),
            ..Default::default()
        })
        .unwrap();
        let sid = started.session_id;

        // Create two komas, resize first, reorder first after second, and save preset.
        let r1 = execute_command(
            &sid,
            DesktopCommandRequest {
                op: "create-koma".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: Some("alpha".to_owned()),
                focus: None,
                sheet_id: None,
                name: None,
                force: None,
                koma_id: None,
                target_sheet_id: None,
                target_index: None,
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: Some("terminal".to_owned()),
                target: Some("/tmp".to_owned()),
                ..Default::default()
            },
        )
        .unwrap();
        let k1 = r1.snapshot.sheets[0].komas[0].id.clone();

        let r2 = execute_command(
            &sid,
            DesktopCommandRequest {
                op: "create-koma".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: Some("beta".to_owned()),
                focus: None,
                sheet_id: None,
                name: None,
                force: None,
                koma_id: None,
                target_sheet_id: None,
                target_index: None,
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: Some("web".to_owned()),
                target: Some("https://example.com".to_owned()),
                ..Default::default()
            },
        )
        .unwrap();
        let k2 = r2.snapshot.sheets[0].komas[1].id.clone();
        assert_eq!(
            r2.snapshot.sheets[0].focused_koma_id.as_deref(),
            Some(k2.as_str())
        );

        // Resize k1 and move k1 to end (index 2).
        execute_command(
            &sid,
            DesktopCommandRequest {
                op: "set-koma-width".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: None,
                focus: None,
                sheet_id: None,
                name: None,
                force: None,
                koma_id: Some(k1.clone()),
                target_sheet_id: None,
                target_index: None,
                width: Some(720.0),
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: None,
                target: None,
                ..Default::default()
            },
        )
        .unwrap();

        let sheet_id = r2.snapshot.sheets[0].id.clone();
        let moved = execute_command(
            &sid,
            DesktopCommandRequest {
                op: "move-koma".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: None,
                focus: None,
                sheet_id: None,
                name: None,
                force: None,
                koma_id: Some(k1.clone()),
                target_sheet_id: Some(sheet_id),
                target_index: Some(2),
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: None,
                target: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(moved.snapshot.sheets[0].komas[0].id, k2);
        assert_eq!(moved.snapshot.sheets[0].komas[1].id, k1);
        assert_eq!(moved.snapshot.sheets[0].komas[1].width_value, 720.0);

        // Save preset, add & move sheet, then restart.
        execute_command(
            &sid,
            DesktopCommandRequest {
                op: "save-sheet-preset".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: None,
                focus: None,
                sheet_id: None,
                name: Some("dev-layout".to_owned()),
                force: None,
                koma_id: None,
                target_sheet_id: None,
                target_index: None,
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: None,
                target: None,
                ..Default::default()
            },
        )
        .unwrap();

        execute_command(
            &sid,
            DesktopCommandRequest {
                op: "add-named-sheet".to_owned(),
                index: None,
                delta: None,
                wrap: None,
                label: Some("Second".to_owned()),
                focus: Some(true),
                sheet_id: None,
                name: None,
                force: None,
                koma_id: None,
                target_sheet_id: None,
                target_index: None,
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: None,
                target: None,
                ..Default::default()
            },
        )
        .unwrap();

        let moved_sheet = execute_command(
            &sid,
            DesktopCommandRequest {
                op: "move-current-sheet".to_owned(),
                index: None,
                delta: Some(-1),
                wrap: None,
                label: None,
                focus: None,
                sheet_id: None,
                name: None,
                force: None,
                koma_id: None,
                target_sheet_id: None,
                target_index: None,
                width: None,
                step: None,
                usable_width: None,
                prefer_left: None,
                kind: None,
                target: None,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(moved_sheet.snapshot.active_sheet_index, 0);
        assert_eq!(moved_sheet.snapshot.sheets[0].label, "Second");

        assert!(shutdown_session(&sid));

        // Restart with the same state_dir and verify order and preset are restored.
        let restarted = start_session(DesktopStartOptions {
            profile: Some("default".to_owned()),
            state_dir: Some(root.display().to_string()),
            socket_path: Some(sock),
            ..Default::default()
        })
        .unwrap();
        let ws = get_workspace(&restarted.session_id).unwrap();
        assert_eq!(ws.sheets.len(), 2);
        assert_eq!(ws.sheets[0].label, "Second");
        assert_eq!(ws.sheets[1].komas[0].id, k2);
        assert_eq!(ws.sheets[1].komas[1].id, k1);
        assert_eq!(ws.sheets[1].komas[1].width_value, 720.0);
        assert!(ws
            .presets
            .iter()
            .any(|p| p.name == "dev-layout" && p.personal));

        assert!(shutdown_session(&restarted.session_id));
        let _ = fs::remove_dir_all(root);
    }
}
