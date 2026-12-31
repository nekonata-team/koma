//! Desktop Profile / Private session registry and lifecycle bridge.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use crate::desktop_session::DesktopSession;
use crate::desktop_types::*;
use koma_app::profile::StartOutcome;

static SESSIONS: OnceLock<Mutex<HashMap<String, DesktopSession>>> = OnceLock::new();

fn sessions() -> &'static Mutex<HashMap<String, DesktopSession>> {
    SESSIONS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn start_result_from_started(session: &DesktopSession) -> DesktopStartResult {
    let info = session.app.info().clone();
    DesktopStartResult {
        status: DesktopStartStatus::Started,
        session_id: info.session_id,
        is_private: info.is_private,
        profile_id: info.profile_id,
        state_dir: info.state_dir,
        user_data_dir: session.user_data_dir.display().to_string(),
        web_partition: session.web_partition.clone(),
        socket_path: info.socket_path,
        warnings: info.warnings,
        config: session.config.clone(),
        restored_terminals: session
            .app
            .restored_terminals()
            .into_iter()
            .map(Into::into)
            .collect(),
    }
}

fn start_result_from_delegated(profile_id: String, socket: String) -> DesktopStartResult {
    DesktopStartResult {
        status: DesktopStartStatus::Delegated,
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

pub fn start_session(options: DesktopStartOptions) -> Result<DesktopStartResult, String> {
    match DesktopSession::start(options)? {
        StartOutcome::DelegatedToExisting { profile_id, socket } => {
            Ok(start_result_from_delegated(profile_id, socket))
        }
        StartOutcome::Started(session) => {
            let result = start_result_from_started(&session);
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
            session
                .app
                .open_private_workspace(move |result| complete(result.map(|_| ())));
        }
        ("new-profile" | "switch-profile", Some(name)) => {
            let id = match koma_core::model::ProfileId::parse(name) {
                Ok(id) => id,
                Err(err) => return complete(Err(err)),
            };
            session
                .app
                .open_profile(id, action == "new-profile", move |result| {
                    complete(result.map(|_| ()))
                });
        }
        _ => complete(Err("Invalid Workspace launch request".into())),
    }
}

pub fn execute_command(
    session_id: &str,
    cmd: DesktopCommand,
) -> Result<DesktopCommandResult, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    session.execute_workspace_command(cmd)
}

pub fn update_web_url(session_id: &str, koma_id: &str, url: &str) -> Result<bool, String> {
    let mut guard = sessions()
        .lock()
        .map_err(|_| "Desktop session registry poisoned".to_owned())?;
    let session = guard
        .get_mut(session_id)
        .ok_or_else(|| format!("Unknown desktop session: {session_id}"))?;
    session.app.update_web_url(koma_id, url)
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
    Ok(session
        .app
        .resolve_ipc_request(request_id, ok, value, secondary, error))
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

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(1);

    #[test]
    fn registry_enforces_single_release_on_shutdown() {
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("koma-desktop-reg-{}-{seq}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();

        let started = start_session(DesktopStartOptions {
            private: Some(true),
            state_dir: Some(root.display().to_string()),
            ..Default::default()
        })
        .unwrap();
        assert_eq!(started.status, DesktopStartStatus::Started);
        assert!(started.is_private);

        assert!(shutdown_session(&started.session_id));
        assert!(!shutdown_session(&started.session_id));
        assert!(poll_events(&started.session_id).is_err());

        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn readme_terminal_shortcut_restores_the_same_zmx_session_after_restart() {
        let root = tempfile::tempdir().unwrap();
        let config = include_str!("../../../README.md")
            .split("```toml\n")
            .skip(1)
            .filter_map(|block| block.split_once("```").map(|(toml, _)| toml))
            .find(|toml| toml.contains("[keybindings.global]"))
            .expect("README shortcut example");
        let path = root.path().join("config.toml");
        fs::write(&path, config).unwrap();
        let options = DesktopStartOptions {
            profile: Some("shortcut".into()),
            state_dir: Some(root.path().display().to_string()),
            config_path: Some(path.display().to_string()),
            socket_path: Some(root.path().join("k.sock").display().to_string()),
            ..Default::default()
        };
        let started = start_session(DesktopStartOptions {
            create_profile: Some(true),
            ..options.clone()
        })
        .unwrap();
        let chord = if koma_app::input::PRIMARY_IS_LOGO {
            "shift+cmd+t"
        } else {
            "ctrl+shift+t"
        };
        let target = started
            .config
            .workspace_shortcuts
            .iter()
            .find(|binding| binding.chord == chord)
            .and_then(|binding| binding.input.clone())
            .expect("terminal shortcut should open a Palette input");
        // Reject a regression to :run before it can spawn an external command.
        let expanded = koma_app::data::config::Config::parse(config)
            .unwrap()
            .expand_alias(&target)
            .unwrap();
        assert!(
            koma_core::input::parse_run_command(expanded.as_deref().unwrap_or(&target))
                .unwrap()
                .is_none()
        );
        let opened =
            execute_command(&started.session_id, DesktopCommand::PaletteOpen { target }).unwrap();
        let sheet = &opened.snapshot.sheets[opened.snapshot.active_sheet_index];
        let id = sheet.focused_koma_id.as_ref().unwrap();
        let expected = format!("zmx attach shortcut-{}-{id}", sheet.id);
        let launch = opened
            .terminal_launches
            .iter()
            .find(|launch| &launch.koma_id == id)
            .unwrap();
        assert_eq!(launch.command.as_deref(), Some(expected.as_str()));
        assert!(shutdown_session(&started.session_id));

        let restarted = start_session(options).unwrap();
        assert!(restarted.restored_terminals.contains(launch));
        assert!(shutdown_session(&restarted.session_id));
    }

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
            DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Terminal),
                target: Some("/tmp".to_owned()),
                label: Some("alpha".to_owned()),
                koma_id: None,
                focus: None,
            },
        )
        .unwrap();
        let k1 = r1.snapshot.sheets[0].komas[0].id.clone();

        let r2 = execute_command(
            &sid,
            DesktopCommand::CreateKoma {
                kind: Some(DesktopKomaKind::Web),
                target: Some("https://example.com".to_owned()),
                label: Some("beta".to_owned()),
                koma_id: None,
                focus: None,
            },
        )
        .unwrap();
        let k2 = r2.snapshot.sheets[0].komas[1].id.clone();
        assert_eq!(r2.snapshot.sheets[0].focused_koma_id.as_ref(), Some(&k2));

        // Resize k1 and move k1 to end (index 2).
        execute_command(
            &sid,
            DesktopCommand::SetKomaWidth {
                koma_id: k1.clone(),
                width: 720.0,
            },
        )
        .unwrap();

        let sheet_id = r2.snapshot.sheets[0].id.clone();
        let moved = execute_command(
            &sid,
            DesktopCommand::MoveKoma {
                koma_id: k1.clone(),
                target_sheet_id: Some(sheet_id),
                target_index: 2,
            },
        )
        .unwrap();
        assert_eq!(moved.snapshot.sheets[0].komas[0].id, k2);
        assert_eq!(moved.snapshot.sheets[0].komas[1].id, k1);
        assert_eq!(moved.snapshot.sheets[0].komas[1].width_value, 720.0);

        // Save preset, add & move sheet, then restart.
        execute_command(
            &sid,
            DesktopCommand::SaveSheetPreset {
                name: "dev-layout".to_owned(),
            },
        )
        .unwrap();

        execute_command(
            &sid,
            DesktopCommand::AddNamedSheet {
                label: "Second".to_owned(),
                focus: Some(true),
            },
        )
        .unwrap();

        let moved_sheet =
            execute_command(&sid, DesktopCommand::MoveCurrentSheet { delta: -1 }).unwrap();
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
        assert!(
            palette_candidates(&restarted.session_id, "dev-layout", false)
                .unwrap()
                .iter()
                .any(|candidate| matches!(candidate,
                    DesktopPaletteCandidate::ApplyPreset { payload, .. } if payload == "dev-layout"
                ))
        );

        assert!(shutdown_session(&restarted.session_id));
        let _ = fs::remove_dir_all(root);
    }
}
