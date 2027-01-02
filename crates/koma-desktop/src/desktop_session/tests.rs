use super::*;
use koma_app::data::config::Config;
#[cfg(unix)]
use koma_app::profile::private_id;
#[cfg(unix)]
use koma_ipc::protocol::{
    DrawerCommand, DrawerKeepArgs, IpcResponse, NotificationCommand, NotificationSendArgs,
    StatusCommand, StatusListArgs, TerminalCommand, TerminalNewArgs, WebCommand, WebNewArgs,
};
#[cfg(unix)]
use koma_ipc::protocol::{IpcCommand, IpcPayload, IpcRequest, WorkspaceCommand};
#[cfg(unix)]
use koma_ipc::{transport::send_request, workspaces};
#[cfg(unix)]
use std::{
    thread,
    time::{Duration, Instant},
};

use std::fs;

fn temp_root(name: &str) -> PathBuf {
    static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);
    let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("koma-a02-{name}-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct OkCommandResult {
    #[cfg(unix)]
    created_koma_id: Option<koma_core::model::KomaId>,
    snapshot: DesktopWorkspaceSnapshot,
    toast: Option<String>,
    terminal_launches: Vec<DesktopTerminalLaunch>,
}

fn exec_ok(session: &mut DesktopSession, cmd: DesktopCommand) -> OkCommandResult {
    match session.execute_workspace_command(cmd) {
        DesktopCommandResult::Ok {
            #[cfg(unix)]
            created_koma_id,
            snapshot,
            toast,
            terminal_launches,
            ..
        } => OkCommandResult {
            #[cfg(unix)]
            created_koma_id,
            snapshot,
            toast,
            terminal_launches,
        },
        DesktopCommandResult::Error { error, .. } => {
            panic!("expected ok command, got error: {error}")
        }
    }
}

#[cfg(unix)]
fn exec_err(
    session: &mut DesktopSession,
    cmd: DesktopCommand,
) -> (DesktopWorkspaceSnapshot, String) {
    match session.execute_workspace_command(cmd) {
        DesktopCommandResult::Error { snapshot, error } => (snapshot, error),
        DesktopCommandResult::Ok { .. } => panic!("expected error command, got ok"),
    }
}

#[test]
fn desktop_shortcuts_reflect_global_overrides_and_unbinds() {
    let config = Config::parse(
        r#"
        [aliases]
        zmx-new = ":terminal ~ zmx attach {profile_id}-{sheet_id}-{koma_id}"

        [keybindings.global]
        "mod+shift+o" = "none"
        "mod+shift+y" = "toggle_overview"
        "mod+shift+t" = ":zmx-new"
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
    let (primary, shifted_primary) = if koma_app::input::PRIMARY_IS_LOGO {
        ("cmd", "shift+cmd")
    } else {
        ("ctrl", "ctrl+shift")
    };
    fn chords(list: &[DesktopWorkspaceShortcut], action: DesktopAction) -> Vec<&str> {
        list.iter()
            .filter(|binding| binding.action == Some(action))
            .map(|binding| binding.chord.as_str())
            .collect()
    }
    assert_eq!(
        chords(bindings, DesktopAction::ToggleOverview),
        [format!("{shifted_primary}+y")]
    );
    assert_eq!(
        chords(bindings, DesktopAction::ToggleInputMode),
        ["ctrl+comma"]
    );
    assert!(chords(bindings, DesktopAction::Palette).is_empty());
    assert_eq!(
        chords(bindings, DesktopAction::SheetOverlay),
        [format!("{primary}+t"), format!("{shifted_primary}+s")]
    );
    assert!(chords(bindings, DesktopAction::CreateTerminal).is_empty());
    assert!(bindings.iter().any(|binding| {
        binding.chord == format!("{shifted_primary}+t")
            && binding.action.is_none()
            && binding.input.as_deref() == Some(":zmx-new")
    }));
    assert_eq!(
        chords(&snapshot.koma_shortcuts, DesktopAction::CloseFocusedKoma),
        ["z"]
    );
    assert!(chords(&snapshot.koma_shortcuts, DesktopAction::Palette).contains(&"ctrl+alt+k"));
    assert!(chords(&snapshot.overview_shortcuts, DesktopAction::ExitOverview).contains(&"q"));
    assert!(!chords(&snapshot.overview_shortcuts, DesktopAction::ExitOverview).contains(&"o"));
}

#[test]
fn desktop_config_reflects_ghostty_settings() {
    let cfg = Config::parse("[scale]\nterminal = 1.5\n").unwrap();
    let ghostty = crate::ghostty_config::TerminalSettings {
        copy_on_select: true,
        font_family: vec!["JetBrains Mono".into(), "Symbols Nerd Font".into()],
        font_size: Some(14.0),
        cell_height: Some(crate::ghostty_config::CellHeight::Percent(20)),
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

    let px_ghostty = crate::ghostty_config::TerminalSettings {
        cell_height: Some(crate::ghostty_config::CellHeight::Pixels(3)),
        ..Default::default()
    };
    let px_snapshot = DesktopConfigSnapshot::from_config_and_terminal(&cfg, &px_ghostty);
    assert!((px_snapshot.terminal_cell_height_scale - 1.0).abs() < 1e-6);
    assert!((px_snapshot.terminal_cell_height_pixels - 3.0).abs() < 1e-6);
}

#[cfg(unix)]
#[test]
fn desktop_session_isolates_two_profiles_and_private_and_delegates_duplicate() {
    let root = temp_root("isolation");
    let cfg_path = root.join("config.toml");
    fs::write(&cfg_path, "koma_gap = 20.0\n").unwrap();

    let StartOutcome::Started(mut work) = DesktopSession::start(DesktopStartOptions {
        profile: Some("work".into()),
        create_profile: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(cfg_path.display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected work to start");
    };

    let StartOutcome::Started(mut personal) = DesktopSession::start(DesktopStartOptions {
        profile: Some("personal".into()),
        create_profile: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(cfg_path.display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected personal to start");
    };

    let StartOutcome::Started(mut priv_session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(cfg_path.display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected private to start");
    };

    let id = private_id(std::process::id());
    assert_eq!(priv_session.app.info().session_id, id);
    assert_eq!(
        fs::read_to_string(workspaces::private_endpoint_path(&root, &id))
            .unwrap()
            .trim(),
        priv_session.app.info().socket_path
    );
    assert_ne!(work.user_data_dir, personal.user_data_dir);
    assert_ne!(work.user_data_dir, priv_session.user_data_dir);
    assert_ne!(work.web_partition, personal.web_partition);
    assert_ne!(work.app.info().socket_path, personal.app.info().socket_path);
    assert_ne!(
        work.app.info().socket_path,
        priv_session.app.info().socket_path
    );
    assert!(work.web_partition.starts_with("persist:"));
    assert!(!priv_session.web_partition.starts_with("persist:"));
    assert!(priv_session.app.info().state_dir.is_none());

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
        StartOutcome::DelegatedToExisting { ref profile_id, .. } if profile_id == "work"
    ));

    // Single-release idempotency
    let priv_user_data = priv_session.user_data_dir.clone();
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
fn desktop_session_palette_drawer_notifications_and_status_lifecycle() {
    let root = temp_root("u03-lifecycle");
    let cfg_path = root.join("config.toml");
    fs::write(&cfg_path, "[aliases]\ngh = \"https://github.com\"\n").unwrap();

    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(cfg_path.display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected private session");
    };

    // 1. Palette open (alias, URL, search), reload-config, and mode switching.
    let alias_candidates = session.palette_candidates("gh");
    assert!(alias_candidates.iter().any(|c| matches!(
        c,
        DesktopPaletteCandidate::OpenInput { payload, .. } if payload == "https://github.com"
    )));

    let res_web = exec_ok(
        &mut session,
        DesktopCommand::PaletteOpen {
            target: ":gh".into(),
        },
    );
    assert_eq!(res_web.snapshot.mode, DesktopInputMode::ContentInput);
    let k_web = res_web.snapshot.sheets[0].komas[0].id.clone();
    assert_eq!(
        res_web.snapshot.sheets[0].komas[0].detail,
        "https://github.com"
    );

    let res_search = exec_ok(
        &mut session,
        DesktopCommand::PaletteOpen {
            target: "rust lang".into(),
        },
    );
    let k_search = res_search.snapshot.sheets[0]
        .focused_koma_id
        .clone()
        .unwrap();
    assert_ne!(k_search, k_web);

    // Closing the middle Koma in Koma Mode should select its right neighbor.
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma {
            koma_id: k_web.clone(),
        },
    );
    exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Web),
            target: Some("about:blank".into()),
            label: Some("Middle".into()),
            koma_id: None,
            focus: Some(true),
        },
    );
    let closed = exec_ok(
        &mut session,
        DesktopCommand::CloseFocusedKoma { prefer_left: None },
    );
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
    let res_reload = exec_ok(&mut session, DesktopCommand::ReloadConfig);
    assert_eq!(res_reload.snapshot.config.default_gap, 24.0);
    assert_eq!(res_reload.toast.as_deref(), Some("Config reloaded"));

    // Mode toggle: ContentInput -> KomaMode -> ContentInput.
    let res_mode = exec_ok(&mut session, DesktopCommand::ToggleInputMode);
    assert_eq!(res_mode.snapshot.mode, DesktopInputMode::KomaMode);
    let res_mode2 = exec_ok(
        &mut session,
        DesktopCommand::SetInputMode {
            mode: DesktopInputMode::ContentInput,
        },
    );
    assert_eq!(res_mode2.snapshot.mode, DesktopInputMode::ContentInput);

    // 2. Drawer stow, discard, restore, and place.
    let res_stow = exec_ok(&mut session, DesktopCommand::StowFocusedToDrawer);
    assert_eq!(res_stow.snapshot.drawer.len(), 1);
    assert_eq!(res_stow.snapshot.drawer[0].id, k_search);

    let res_discard = exec_ok(
        &mut session,
        DesktopCommand::DiscardDrawerItem {
            koma_id: Some(k_search.clone()),
        },
    );
    assert!(res_discard.snapshot.drawer.is_empty());

    let res_restore = exec_ok(&mut session, DesktopCommand::RestoreDrawerItem);
    assert_eq!(res_restore.snapshot.drawer.len(), 1);
    assert_eq!(res_restore.snapshot.drawer[0].id, k_search);

    let res_place = exec_ok(
        &mut session,
        DesktopCommand::PlaceDrawerItem {
            koma_id: Some(k_search.clone()),
        },
    );
    assert!(res_place.snapshot.drawer.is_empty());
    assert_eq!(
        res_place.snapshot.sheets[0].focused_koma_id.as_ref(),
        Some(&k_search)
    );

    // 3. Notifications: unread/read, focus source, and closed-Koma non-misdirection.
    let res_notif = exec_ok(
        &mut session,
        DesktopCommand::PushNotification {
            koma_id: Some(k_web.clone()),
            label: Some("Build".into()),
            target: Some("Ready".into()),
        },
    );
    assert!(res_notif.snapshot.notifications[0].unread);
    let nid = res_notif.snapshot.notifications[0].id.clone();

    let res_focus_n = exec_ok(
        &mut session,
        DesktopCommand::FocusNotificationSource {
            notification_id: nid.clone(),
        },
    );
    assert!(!res_focus_n.snapshot.notifications[0].unread);
    assert_eq!(
        res_focus_n.snapshot.sheets[0].focused_koma_id.as_ref(),
        Some(&k_web)
    );

    let res_unread = exec_ok(
        &mut session,
        DesktopCommand::MarkNotificationRead {
            notification_id: nid.clone(),
            unread: Some(true),
        },
    );
    assert!(res_unread.snapshot.notifications[0].unread);

    // 4. Status: progress, done, focus source, and closed-Koma guard.
    let res_status = exec_ok(
        &mut session,
        DesktopCommand::ApplyProgramStatus {
            koma_id: k_web.clone(),
            status_id: Some("cargo".into()),
            status_state: DesktopProgramStatusStateInput::Working,
            status_kind: None,
            status_progress: Some(60),
            status_app: Some("cargo".into()),
            status_title: Some("Building".into()),
            status_message: Some("compiling".into()),
        },
    );
    assert_eq!(res_status.snapshot.statuses.len(), 1);
    assert_eq!(res_status.snapshot.statuses[0].progress, Some(60));

    // Focus k_search, then close k_web.
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma {
            koma_id: k_search.clone(),
        },
    );
    let res_closed = exec_ok(
        &mut session,
        DesktopCommand::CloseKoma {
            koma_id: k_web.clone(),
            prefer_left: None,
        },
    );
    assert!(res_closed.snapshot.statuses.is_empty());
    assert!(!res_closed.snapshot.notifications[0].source_exists);

    // Focusing notification or status for closed k_web must return Error with updated snapshot
    // (notification marked read) and NOT focus any other koma.
    let (notif_err_snap, notif_err) = exec_err(
        &mut session,
        DesktopCommand::FocusNotificationSource {
            notification_id: nid,
        },
    );
    assert!(notif_err.contains("Source koma no longer exists"));
    assert!(!notif_err_snap.notifications[0].unread);
    assert_eq!(
        notif_err_snap.sheets[0].focused_koma_id.as_ref(),
        Some(&k_search)
    );
    let (_, status_err) = exec_err(
        &mut session,
        DesktopCommand::FocusStatusSource {
            koma_id: k_web.clone(),
        },
    );
    assert!(status_err.contains("Status source koma no longer exists"));

    // Late status update for closed k_web is ignored.
    let res_late = exec_ok(
        &mut session,
        DesktopCommand::ApplyProgramStatus {
            koma_id: k_web,
            status_id: Some("cargo".into()),
            status_state: DesktopProgramStatusStateInput::Done,
            status_kind: None,
            status_progress: None,
            status_app: None,
            status_title: None,
            status_message: None,
        },
    );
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

    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        profile: Some("alpha".into()),
        create_profile: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(cfg_path.display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected Started");
    };
    let sock = session.app.info().socket_path.clone();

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

    // An IPC reload must refresh the Desktop projection, not just the app's Config.
    fs::write(&cfg_path, "[layout]\ngap = 23\n").unwrap();
    let (response, batch) = round_trip_with_batch(
        &mut session,
        IpcRequest::new(IpcCommand::Workspace(WorkspaceCommand::SettingsReload)),
    );
    assert!(matches!(response.into_result().unwrap(), IpcPayload::Ack));
    assert!(batch.config_reloaded);
    assert_eq!(session.workspace_snapshot().config.default_gap, 23.0);

    // 2. Workspace, Sheet, Koma, Drawer, Notification.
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
    // Keep the original file open so an atomic replacement cannot reuse its inode.
    use std::os::unix::fs::MetadataExt;
    let path = PathBuf::from(session.app.info().state_dir.as_ref().unwrap()).join("state.json");
    let original = fs::File::open(&path).unwrap();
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

    let notify = |session: &mut DesktopSession, cmd| {
        let (response, batch) =
            round_trip_with_batch(session, IpcRequest::new(IpcCommand::Notification(cmd)));
        assert!(batch.state_changed);
        response.into_result().unwrap()
    };
    let IpcPayload::NotificationSent {
        notification_id: id,
        ..
    } = notify(
        &mut session,
        NotificationCommand::Send(NotificationSendArgs {
            koma_id: None,
            title: Some("Done".into()),
            body: "OK".into(),
        }),
    )
    else {
        panic!("expected notification");
    };
    notify(&mut session, NotificationCommand::Read { id: id.clone() });
    notify(&mut session, NotificationCommand::Unread { id });
    assert_eq!(
        fs::metadata(&path).unwrap().ino(),
        original.metadata().unwrap().ino()
    );

    let result = exec_ok(
        &mut session,
        DesktopCommand::PushNotification {
            koma_id: None,
            label: Some("Build".into()),
            target: Some("Ready".into()),
        },
    );
    exec_ok(
        &mut session,
        DesktopCommand::MarkNotificationRead {
            notification_id: result.snapshot.notifications[0].id.clone(),
            unread: Some(false),
        },
    );
    assert_eq!(
        fs::metadata(&path).unwrap().ino(),
        original.metadata().unwrap().ino()
    );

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
    assert!(session
        .app
        .resolve_ipc_request(term_req_id.unwrap(), true, None, None, None));
    let IpcPayload::KomaId { koma_id } =
        term_handle.join().unwrap().unwrap().into_result().unwrap()
    else {
        panic!("expected terminal id");
    };

    // Desktop and IPC must identify the same source, even across different DTOs.
    let snapshot = exec_ok(
        &mut session,
        DesktopCommand::ApplyProgramStatus {
            koma_id: koma_id.clone().into(),
            status_id: Some("build".into()),
            status_state: DesktopProgramStatusStateInput::Working,
            status_kind: None,
            status_progress: None,
            status_app: None,
            status_title: None,
            status_message: None,
        },
    )
    .snapshot;
    let IpcPayload::StatusList { statuses } = round_trip(
        &mut session,
        IpcRequest::new(IpcCommand::Status(StatusCommand::List(
            StatusListArgs::default(),
        ))),
    )
    .into_result()
    .unwrap() else {
        panic!("expected status list");
    };
    assert_eq!(statuses.len(), 1);
    assert_eq!(statuses[0].koma_id, koma_id);
    assert_eq!(statuses[0].sheet_label, "Work");
    assert_eq!(statuses[0].sheet_id, snapshot.statuses[0].sheet_id.as_str());
    assert_eq!(statuses[0].koma_id, snapshot.statuses[0].koma_id.as_str());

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
    let ghostty = crate::ghostty_config::TerminalSettings {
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
fn close_koma_defaults_to_right_and_supports_focus_left() {
    let root = temp_root("close-focus-dir");
    let config_path = root.join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(&config_path, "").unwrap();
    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(config_path.display().to_string()),
        socket_path: Some(root.join("k.sock").display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected started session");
    };
    let a = exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Web),
            target: None,
            label: None,
            koma_id: None,
            focus: None,
        },
    );
    let a_id = a.created_koma_id.unwrap();
    assert_eq!(a.snapshot.sheets[0].komas[0].detail, "about:blank");
    let b_id = exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Terminal),
            target: None,
            label: None,
            koma_id: None,
            focus: None,
        },
    )
    .created_koma_id
    .unwrap();
    let c_id = exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Terminal),
            target: None,
            label: None,
            koma_id: None,
            focus: None,
        },
    )
    .created_koma_id
    .unwrap();
    // Focus middle koma B, then close it -> should focus right (C).
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma {
            koma_id: b_id.clone(),
        },
    );
    let after_close = exec_ok(
        &mut session,
        DesktopCommand::CloseKoma {
            koma_id: b_id,
            prefer_left: None,
        },
    );
    assert_eq!(
        after_close.snapshot.sheets[0].focused_koma_id.as_ref(),
        Some(&c_id)
    );
    // Close focused right koma C with prefer_left: true -> focuses A.
    let after_left = exec_ok(
        &mut session,
        DesktopCommand::CloseFocusedKoma {
            prefer_left: Some(true),
        },
    );
    assert_eq!(
        after_left.snapshot.sheets[0].focused_koma_id.as_ref(),
        Some(&a_id)
    );
    assert!(session.shutdown());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
fn wait_for_event_batch<F>(session: &mut DesktopSession, mut pred: F) -> DesktopEventBatch
where
    F: FnMut(&DesktopEventBatch) -> bool,
{
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while std::time::Instant::now() < deadline {
        let batch = session.poll_events();
        if pred(&batch) {
            return batch;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("timed out waiting for desktop event batch");
}

#[cfg(unix)]
#[test]
fn duplicate_focused_koma_queries_session_list_command_async_and_keeps_plain_sync() {
    let root = temp_root("dup-session-query");
    let config_path = root.join("config.toml");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config_path,
        "[terminal]\nshell = \"/bin/sh\"\nsession_prefixes = [\"zmx attach \"]\nsession_list_command = \"printf 'work\\\\nwork-2\\\\n'\"\n",
    )
    .unwrap();
    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(config_path.display().to_string()),
        socket_path: Some(root.join("k.sock").display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected started session");
    };
    exec_ok(
        &mut session,
        DesktopCommand::PaletteOpen {
            target: ":terminal ~ zmx attach work".to_owned(),
        },
    );
    let dup = exec_ok(&mut session, DesktopCommand::DuplicateFocusedKoma);
    assert!(dup.terminal_launches.is_empty());

    let batch = wait_for_event_batch(&mut session, |b| !b.terminal_launches.is_empty());
    assert!(batch.state_changed);
    assert_eq!(
        batch
            .terminal_launches
            .first()
            .and_then(|l| l.command.as_deref()),
        Some("zmx attach work-3")
    );

    // Plain shell duplication remains synchronous with no external query.
    exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Terminal),
            target: Some("/tmp".to_owned()),
            label: Some("plain".to_owned()),
            koma_id: None,
            focus: Some(true),
        },
    );
    let plain_dup = exec_ok(&mut session, DesktopCommand::DuplicateFocusedKoma);
    assert_eq!(plain_dup.terminal_launches.len(), 1);
    assert_eq!(plain_dup.terminal_launches[0].command, None);

    assert!(session.shutdown());
    let _ = fs::remove_dir_all(root);
}

#[cfg(unix)]
#[test]
fn duplicate_focused_koma_non_blocking_handles_ipc_focus_change_close_and_error() {
    use koma_ipc::protocol::{IpcCommand, IpcRequest, SheetCommand};
    use koma_ipc::transport::send_request;

    let root = temp_root("dup-session-async");
    let config_path = root.join("config.toml");
    let gate = root.join("gate");
    let sock = root.join("k.sock").display().to_string();
    fs::create_dir_all(&root).unwrap();
    fs::write(
        &config_path,
        format!(
            "[terminal]\nshell = \"/bin/sh\"\nsession_prefixes = [\"zmx attach \"]\nsession_list_command = \"while [ ! -f '{}' ]; do sleep 0.01; done; printf 'work\\\\nwork-2\\\\n'\"\n",
            gate.display()
        ),
    )
    .unwrap();
    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(config_path.display().to_string()),
        socket_path: Some(sock.clone()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected started session");
    };

    let a = exec_ok(
        &mut session,
        DesktopCommand::PaletteOpen {
            target: ":terminal ~ zmx attach work".to_owned(),
        },
    )
    .created_koma_id
    .unwrap();
    let b = exec_ok(
        &mut session,
        DesktopCommand::PaletteOpen {
            target: ":terminal ~ zmx attach other".to_owned(),
        },
    )
    .created_koma_id
    .unwrap();
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma { koma_id: a.clone() },
    );

    // Starts async query without blocking even though the gate file does not exist yet.
    let started = exec_ok(&mut session, DesktopCommand::DuplicateFocusedKoma);
    assert!(started.terminal_launches.is_empty());

    // IPC remains responsive while the external query is waiting.
    let ipc_handle = std::thread::spawn(move || {
        send_request(
            &sock,
            &IpcRequest::new(IpcCommand::Sheet(SheetCommand::List)),
        )
    });
    let ipc_batch = wait_for_event_batch(&mut session, |b| b.handled_requests > 0);
    assert_eq!(ipc_batch.handled_requests, 1);
    assert!(ipc_handle.join().unwrap().unwrap().into_result().is_ok());

    // Change focus to B while A's query is still in flight; A should be duplicated, not B.
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma { koma_id: b.clone() },
    );
    fs::write(&gate, "go").unwrap();
    let batch = wait_for_event_batch(&mut session, |b| !b.terminal_launches.is_empty());
    assert_eq!(batch.terminal_launches.len(), 1);
    assert_eq!(
        batch.terminal_launches[0].command.as_deref(),
        Some("zmx attach work-3")
    );
    let snap = session.workspace_snapshot();
    assert_eq!(snap.sheets[0].focused_koma_id.as_ref(), Some(&b));

    // Close A while A's query is in flight: must not duplicate B or anything else.
    fs::remove_file(&gate).unwrap();
    exec_ok(
        &mut session,
        DesktopCommand::FocusKoma { koma_id: a.clone() },
    );
    let count_before_close = session.workspace_snapshot().sheets[0].komas.len();
    exec_ok(&mut session, DesktopCommand::DuplicateFocusedKoma);
    exec_ok(
        &mut session,
        DesktopCommand::CloseKoma {
            koma_id: a,
            prefer_left: None,
        },
    );
    fs::write(&gate, "go").unwrap();
    for _ in 0..15 {
        let batch = session.poll_events();
        assert!(batch.terminal_launches.is_empty());
        assert!(!batch.state_changed);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(
        session.workspace_snapshot().sheets[0].komas.len(),
        count_before_close - 1
    );

    // Query failure surfaces as toast and does not duplicate.
    fs::write(
        &config_path,
        "[terminal]\nshell = \"/bin/sh\"\nsession_prefixes = [\"zmx attach \"]\nsession_list_command = \"echo boom >&2; exit 2\"\n",
    )
    .unwrap();
    session.reload_config_with_host_dark(None).unwrap();
    exec_ok(&mut session, DesktopCommand::FocusKoma { koma_id: b });
    let count_before_err = session.workspace_snapshot().sheets[0].komas.len();
    exec_ok(&mut session, DesktopCommand::DuplicateFocusedKoma);
    let err_batch = wait_for_event_batch(&mut session, |b| b.toast.is_some());
    assert!(
        err_batch
            .toast
            .as_deref()
            .is_some_and(|t| t.contains("session_list_command failed")),
        "unexpected toast: {:?}",
        err_batch.toast
    );
    assert!(err_batch.terminal_launches.is_empty());
    assert!(!err_batch.state_changed);
    assert_eq!(
        session.workspace_snapshot().sheets[0].komas.len(),
        count_before_err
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
    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        config_path: Some(config_path.display().to_string()),
        socket_path: Some(root.join("k.sock").display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected started session");
    };

    let applied = exec_ok(
        &mut session,
        DesktopCommand::ApplySheetPreset {
            name: "Dev".to_owned(),
        },
    );
    assert_eq!(applied.terminal_launches.len(), 2);

    let first_id = applied.terminal_launches[0].koma_id.clone();
    let titled = exec_ok(
        &mut session,
        DesktopCommand::UpdateTerminalTitle {
            koma_id: first_id.clone(),
            label: "nvim".to_owned(),
        },
    );
    let active_sheet = &titled.snapshot.sheets[titled.snapshot.active_sheet_index];
    assert_eq!(active_sheet.komas[0].label, "nvim");

    exec_ok(
        &mut session,
        DesktopCommand::ApplyProgramStatus {
            koma_id: first_id.clone(),
            status_state: DesktopProgramStatusStateInput::Working,
            status_id: Some("build".to_owned()),
            status_kind: None,
            status_progress: None,
            status_app: None,
            status_title: None,
            status_message: None,
        },
    );
    let cleared = exec_ok(
        &mut session,
        DesktopCommand::ClearActiveStatus {
            koma_id: first_id.clone(),
        },
    );
    assert!(cleared.snapshot.statuses.is_empty());

    exec_ok(
        &mut session,
        DesktopCommand::CloseKoma {
            koma_id: first_id,
            prefer_left: None,
        },
    );
    let reopened = exec_ok(&mut session, DesktopCommand::ReopenClosedKoma);
    assert_eq!(reopened.terminal_launches.len(), 1);
    assert!(session.shutdown());
    let _ = fs::remove_dir_all(root);
}

#[test]
fn width_mode_transitions_through_desktop_session_sot() {
    let root = temp_root("width-mode-sot");
    let StartOutcome::Started(mut session) = DesktopSession::start(DesktopStartOptions {
        private: Some(true),
        state_dir: Some(root.display().to_string()),
        socket_path: Some(root.join("k.sock").display().to_string()),
        ..Default::default()
    })
    .unwrap() else {
        panic!("expected started session");
    };
    exec_ok(
        &mut session,
        DesktopCommand::CreateKoma {
            kind: Some(DesktopKomaKind::Terminal),
            target: None,
            label: None,
            koma_id: None,
            focus: Some(true),
        },
    );

    let entered = exec_ok(
        &mut session,
        DesktopCommand::SetInputMode {
            mode: DesktopInputMode::WidthMode,
        },
    );
    assert_eq!(entered.snapshot.mode, DesktopInputMode::WidthMode);
    assert!(entered
        .toast
        .as_deref()
        .is_some_and(|t| t.contains("Width Mode")));

    // Re-setting WidthMode (e.g. restoring after overlay Esc) does not repeat the help toast.
    let restored = exec_ok(
        &mut session,
        DesktopCommand::SetInputMode {
            mode: DesktopInputMode::WidthMode,
        },
    );
    assert_eq!(restored.snapshot.mode, DesktopInputMode::WidthMode);
    assert_eq!(restored.toast, None);

    let applied = exec_ok(&mut session, DesktopCommand::ApplyWidthPreset { index: 0 });
    assert_eq!(applied.snapshot.mode, DesktopInputMode::ContentInput);

    exec_ok(
        &mut session,
        DesktopCommand::SetInputMode {
            mode: DesktopInputMode::WidthMode,
        },
    );
    let toggled = exec_ok(&mut session, DesktopCommand::ToggleInputMode);
    assert_eq!(toggled.snapshot.mode, DesktopInputMode::ContentInput);

    assert!(session.shutdown());
    let _ = fs::remove_dir_all(root);
}
