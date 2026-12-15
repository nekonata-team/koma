//! Headless E2E tests driving `koma-app` over Makepad's `--stdin-loop` protocol + UDS IPC.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use koma_core::model::{FixedWidth, KomaSizing, KomaWidth};
use koma_ipc::protocol::{
    DrawerCommand, IpcCommand, IpcPayload, KomaCommand, KomaListArgs, KomaPlacement, KomaTextArgs,
    SheetCommand, TerminalCommand, TerminalNewArgs, WebCommand, WebEvalArgs, WebNewArgs,
    WorkspaceCommand,
};
use makepad_app_host::hub::send_to_app;
use makepad_studio_protocol::{KeyCode, KeyEvent, KeyModifiers, StudioToApp, TextInputEvent};

mod support;

use support::{write_test_ghostty_config, TestApp};

impl TestApp {
    fn spawn(name: &str, prepare: impl FnOnce(&Path)) -> Self {
        Self::spawn_configured(name, |tmp, _| prepare(tmp))
    }

    fn profile_dir(&self) -> PathBuf {
        self.tmp.join("profiles/default")
    }

    fn send_primary_key(&self, key_code: KeyCode, time: f64) {
        self.send_primary_key_with_shift(key_code, false, time);
    }

    fn send_primary_key_with_shift(&self, key_code: KeyCode, shift: bool, time: f64) {
        self.send_batch(vec![
            StudioToApp::KeyDown(KeyEvent {
                key_code,
                modifiers: KeyModifiers {
                    logo: cfg!(target_os = "macos"),
                    control: !cfg!(target_os = "macos"),
                    shift,
                    ..Default::default()
                },
                time,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
    }

    fn send_koma_key(&self, key_code: KeyCode, time: f64) {
        self.send_koma_key_with_shift(key_code, false, time);
    }

    fn send_koma_key_with_shift(&self, key_code: KeyCode, shift: bool, time: f64) {
        let modifiers = KeyModifiers {
            shift,
            ..Default::default()
        };
        self.send_batch(vec![
            StudioToApp::KeyDown(KeyEvent {
                key_code: KeyCode::Comma,
                modifiers: KeyModifiers {
                    control: true,
                    ..Default::default()
                },
                is_repeat: false,
                time,
            }),
            StudioToApp::KeyDown(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: time + 0.05,
            }),
            StudioToApp::KeyUp(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: time + 0.06,
            }),
            StudioToApp::Tick,
        ]);
    }
}

#[test]
fn startup_profile_isolation_and_keyboard_flows() {
    let app = TestApp::spawn("startup-keys", |tmp| {
        let mut legacy = koma_core::model::WorkspaceState::new();
        legacy.add_sheet(false);
        koma_app::data::persistence::save(tmp, &legacy).unwrap();
        write_test_ghostty_config(tmp);
    });

    let saved = koma_app::data::persistence::load(&app.profile_dir())
        .unwrap()
        .unwrap();
    assert_eq!(saved.profile_id().unwrap().as_str(), "default");
    assert_eq!(saved.sheets().len(), 1);
    assert_eq!(
        koma_app::data::persistence::load(&app.tmp)
            .unwrap()
            .unwrap()
            .sheets()
            .len(),
        2
    );

    assert_eq!(
        app.ipc(IpcCommand::Workspace(WorkspaceCommand::ProfileList))
            .unwrap(),
        IpcPayload::ProfileList {
            profiles: vec!["default".into()]
        }
    );
    assert!(app
        .ipc(IpcCommand::Workspace(WorkspaceCommand::ProfileActivate {
            id: "other".into(),
        }))
        .is_err());

    let current = app
        .ipc(IpcCommand::Workspace(WorkspaceCommand::Inspect))
        .unwrap();
    assert_eq!(
        app.ipc(IpcCommand::Workspace(WorkspaceCommand::ProfileOpen {
            id: " DEFAULT ".into(),
        }))
        .unwrap(),
        current
    );

    let IpcPayload::Overview { sheets } =
        app.ipc(IpcCommand::Sheet(SheetCommand::Overview)).unwrap()
    else {
        panic!("expected overview payload");
    };
    assert!(sheets[0].komas.is_empty());

    // Drive UI via StudioToApp::KeyDown: Primary+Shift+T (CreateTerminal).
    app.send_primary_key_with_shift(KeyCode::KeyT, true, 1.0);
    app.wait_until(
        Duration::from_secs(5),
        "Primary+Shift+T via StudioToApp did not create a Terminal Koma",
        || {
            matches!(
                app.ipc(IpcCommand::Sheet(SheetCommand::Overview)).unwrap(),
                IpcPayload::Overview { sheets } if sheets[0].komas.len() == 1
            )
        },
    );

    // Send IME preedit (replace_last: true) followed by committed Japanese text (replace_last: false).
    app.send_batch(vec![
        StudioToApp::TextInput(TextInputEvent {
            input: "にほんご".into(),
            replace_last: true,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::TextInput(TextInputEvent {
            input: "日本語テスト".into(),
            replace_last: false,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);
    app.wait_for_text(None, "日本語テスト");

    // Rename the focused Koma via Palette using two consecutive IME commits, verifying
    // TextInput exits composition on commit instead of overwriting the previous commit.
    app.send_koma_key(KeyCode::KeyR, 1.10);
    app.tick();
    app.tick();
    app.send_batch(vec![
        StudioToApp::TextInput(TextInputEvent {
            input: "にほんご".into(),
            replace_last: true,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::TextInput(TextInputEvent {
            input: "日本語".into(),
            replace_last: false,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::TextInput(TextInputEvent {
            input: "こま".into(),
            replace_last: true,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::TextInput(TextInputEvent {
            input: "コマ".into(),
            replace_last: false,
            was_paste: false,
            ..Default::default()
        }),
        StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::ReturnKey,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 1.20,
        }),
        StudioToApp::Tick,
    ]);
    app.wait_until(
        Duration::from_secs(5),
        "Consecutive IME commits in Palette did not rename focused Koma",
        || {
            matches!(
                app.ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                    sheet_id: None,
                }))),
                Ok(IpcPayload::KomaList { komas, .. })
                    if komas.iter().any(|k| k.label == "日本語コマ")
            )
        },
    );

    // Stow the new Terminal Koma to Drawer via Ctrl+, then 'a'.
    app.send_koma_key(KeyCode::KeyA, 1.3);
    app.wait_until(
        Duration::from_secs(5),
        "Ctrl+, then 'a' via StudioToApp did not stow Koma to Drawer",
        || {
            matches!(
                app.ipc(IpcCommand::Drawer(DrawerCommand::List)).unwrap(),
                IpcPayload::DrawerList { items } if items.len() == 1
            )
        },
    );
}

#[test]
fn profile_restores_saved_sheet() {
    let app = TestApp::spawn("profile-restore", |tmp| {
        let mut state = koma_core::model::WorkspaceState::new();
        let sheet = state.current_sheet().id.clone();
        state.rename_sheet(&sheet, "Saved Sheet").unwrap();
        koma_app::data::persistence::save(&tmp.join("profiles/default"), &state).unwrap();
    });

    assert!(matches!(
        app.ipc(IpcCommand::Sheet(SheetCommand::Overview)).unwrap(),
        IpcPayload::Overview { sheets } if sheets[0].label == "Saved Sheet"
    ));
}

#[test]
fn private_workspace_discards_state_on_shutdown() {
    let app = TestApp::spawn_configured("private-shutdown", |tmp, cmd| {
        cmd.arg("--private")
            .env("TMPDIR", tmp)
            .env("TMP", tmp)
            .env("TEMP", tmp);
    });
    let IpcPayload::WorkspaceEndpoint(endpoint) = app
        .ipc(IpcCommand::Workspace(WorkspaceCommand::Inspect))
        .unwrap()
    else {
        panic!("expected workspace endpoint");
    };
    assert!(endpoint.is_private);
    let pid = endpoint
        .id
        .strip_prefix("private-")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let browser_dir = app.tmp.join(format!("koma-private-cef-{pid}"));
    std::fs::create_dir_all(&browser_dir).unwrap();

    app.ipc(IpcCommand::Sheet(SheetCommand::New {
        label: "Temporary".into(),
        focus: true,
    }))
    .unwrap();
    app.send_batch(vec![StudioToApp::Kill]);
    app.wait_until(
        Duration::from_secs(5),
        "Private Workspace did not remove its browser directory on shutdown",
        || !browser_dir.exists(),
    );
    assert!(!app.tmp.join("profiles").exists());
}

#[test]
fn palette_creates_sheet_with_optional_name() {
    let app = TestApp::spawn("new-sheet", |_| {});
    let text = |input: &str| {
        StudioToApp::TextInput(TextInputEvent {
            input: input.into(),
            ..Default::default()
        })
    };
    let press = |key_code, time| {
        let event = KeyEvent {
            key_code,
            time,
            ..Default::default()
        };
        [StudioToApp::KeyDown(event), StudioToApp::KeyUp(event)]
    };
    let open_new_sheet = |time| {
        app.send_primary_key(KeyCode::KeyT, time);
        app.tick();
        app.tick();
        let mut events = vec![text("> new sheet")];
        events.extend(press(KeyCode::ReturnKey, time + 0.05));
        app.send_batch(events);
        app.tick();
        app.tick();
    };
    let wait_for_sheet = |count, label: &str| {
        app.wait_until(Duration::from_secs(5), label, || {
            matches!(
                app.ipc(IpcCommand::Sheet(SheetCommand::Overview)),
                Ok(IpcPayload::Overview { sheets })
                    if sheets.len() == count
                        && sheets.last().is_some_and(|sheet| sheet.is_active && sheet.label == label)
            )
        });
    };

    open_new_sheet(1.0);
    app.send_batch(press(KeyCode::Escape, 1.1).to_vec());
    app.tick();
    open_new_sheet(2.0);
    let mut events = vec![text("調査メモ")];
    events.extend(press(KeyCode::ReturnKey, 2.1));
    app.send_batch(events);
    wait_for_sheet(2, "調査メモ");

    open_new_sheet(3.0);
    app.send_batch(press(KeyCode::ReturnKey, 3.1).to_vec());
    wait_for_sheet(3, "Sheet 3");
}

#[test]
fn ipc_sheet_koma_and_pty_lifecycle() {
    let app = TestApp::spawn("ipc-pty", write_test_ghostty_config);

    let IpcPayload::SheetId { sheet_id } = app
        .ipc(IpcCommand::Sheet(SheetCommand::New {
            label: "Checks".into(),
            focus: false,
        }))
        .unwrap()
    else {
        panic!("expected new Sheet ID");
    };
    let IpcPayload::KomaId { koma_id } = app
        .ipc(IpcCommand::Terminal(TerminalCommand::New(
            TerminalNewArgs {
                cwd: None,
                run: Some("echo FIRST-CHECK".into()),
                ..Default::default()
            },
        )))
        .unwrap()
    else {
        panic!("expected new Koma ID");
    };
    assert_eq!(
        app.ipc(IpcCommand::Koma(KomaCommand::Move {
            koma_id: koma_id.clone(),
            placement: KomaPlacement::EndOf(koma_id.clone()),
        }))
        .unwrap_err(),
        format!("Sheet not found: {koma_id}")
    );
    app.ipc(IpcCommand::Koma(KomaCommand::Move {
        koma_id: koma_id.clone(),
        placement: KomaPlacement::EndOf(sheet_id.clone()),
    }))
    .unwrap();
    let IpcPayload::SheetList { sheets } = app.ipc(IpcCommand::Sheet(SheetCommand::List)).unwrap()
    else {
        panic!("expected Sheet list");
    };
    assert!(sheets[0].is_active);
    assert_eq!(sheets[1].koma_count, 1);
    let IpcPayload::KomaList { komas, .. } = app
        .ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
            sheet_id: Some(sheet_id.clone()),
        })))
        .unwrap()
    else {
        panic!("expected Koma list");
    };
    assert_eq!(komas[0].id, koma_id);
    assert!(matches!(
        app.ipc(IpcCommand::Koma(KomaCommand::Resize {
            koma_id: koma_id.clone(),
            width: 900.0,
        }))
        .unwrap(),
        IpcPayload::KomaResized { width: 900.0, .. }
    ));
    app.ipc(IpcCommand::Koma(KomaCommand::Focus {
        koma_id: koma_id.clone(),
    }))
    .unwrap();
    let IpcPayload::KomaFocused(focused) = app.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
    else {
        panic!("expected focused Koma");
    };
    assert_eq!(focused.sheet_id, sheet_id);
    assert_eq!(focused.koma.unwrap().id, koma_id);
    let saved = koma_app::data::persistence::load(&app.profile_dir())
        .unwrap()
        .unwrap();
    assert_eq!(saved.current_sheet().id.as_str(), sheet_id);
    assert_eq!(saved.focused_koma().unwrap().id.as_str(), koma_id);

    let input = |text: &str| KomaTextArgs {
        koma_id: Some(koma_id.clone()),
        text: text.into(),
    };
    // Match at the start of an output line so the echoed command cannot satisfy the check.
    app.wait_for_text(Some(&koma_id), "\nFIRST-CHECK");
    app.ipc(IpcCommand::Terminal(TerminalCommand::Send(input(
        "echo SECOND-CHECK",
    ))))
    .unwrap();
    app.ipc(IpcCommand::Terminal(TerminalCommand::Press(input("Enter"))))
        .unwrap();
    app.wait_for_text(Some(&koma_id), "\nSECOND-CHECK");
    app.ipc(IpcCommand::Terminal(TerminalCommand::Run(input(
        "echo THIRD-CHECK",
    ))))
    .unwrap();
    app.wait_for_text(Some(&koma_id), "\nTHIRD-CHECK");

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let reported_cwd = app.tmp.join("terminal cwd");
        std::fs::create_dir(&reported_cwd).unwrap();
        let reported_uri =
            format!("file://localhost{}", reported_cwd.display()).replace(' ', "%20");
        app.ipc(IpcCommand::Terminal(TerminalCommand::Run(input(&format!(
            "/bin/sh -c 'trap \"echo FOREGROUND\"\"-DONE; exit 0\" TERM; printf \"\\033]2;Working label\\007\\033]7;%s\\007\" \"{reported_uri}\"; printf \"%s-%s\\n\" FOREGROUND READY; sleep 30'",
        )))))
        .unwrap();
        app.wait_for_text(Some(&koma_id), "FOREGROUND-READY");
        app.wait_until(
            Duration::from_secs(5),
            "terminal metadata did not persist",
            || {
                let saved = koma_app::data::persistence::load(&app.profile_dir())
                    .unwrap()
                    .unwrap();
                let terminal = saved.koma_by_id(&koma_id.as_str().into()).unwrap();
                terminal.label == "Working label"
                    && terminal.cwd().map(Path::new) == Some(reported_cwd.as_path())
            },
        );
        app.ipc(IpcCommand::Terminal(TerminalCommand::Kill(input("TERM"))))
            .unwrap();
        app.wait_for_text(Some(&koma_id), "FOREGROUND-DONE");
    }
}

#[test]
fn ipc_focus_returns_keyboard_input_from_overlays_to_terminal() {
    let app = TestApp::spawn("ipc-overlay-focus", write_test_ghostty_config);
    let IpcPayload::KomaId { koma_id } = app
        .ipc(IpcCommand::Terminal(TerminalCommand::New(
            TerminalNewArgs {
                run: Some("echo FOCUS-READY".into()),
                ..Default::default()
            },
        )))
        .unwrap()
    else {
        panic!("expected new Koma ID");
    };
    app.wait_for_text(Some(&koma_id), "\nFOCUS-READY");

    let focus = |id: &str| app.ipc(IpcCommand::Koma(KomaCommand::Focus { koma_id: id.into() }));
    focus(&koma_id).unwrap();

    for (index, (overlay, key)) in [
        ("Sheet menu", KeyCode::KeyS),
        ("Drawer", KeyCode::Tab),
        ("Notifications", KeyCode::KeyM),
        ("Status", KeyCode::KeyG),
        ("Shortcuts", KeyCode::Slash),
        ("Width mode", KeyCode::KeyW),
        ("Palette", KeyCode::KeyT),
    ]
    .into_iter()
    .enumerate()
    {
        let time = 1.0 + index as f64;
        match overlay {
            "Sheet menu" => app.send_primary_key_with_shift(key, true, time),
            "Shortcuts" => app.send_koma_key_with_shift(key, true, time),
            "Palette" => app.send_primary_key(key, time),
            _ => app.send_koma_key(key, time),
        }
        app.tick();

        assert!(focus("missing").is_err());
        app.send_batch(vec![StudioToApp::TextInput(TextInputEvent {
            input: "input-before-focus ".into(),
            ..Default::default()
        })]);
        app.tick();

        focus(&koma_id).unwrap();
        app.tick();
        let marker = format!("FOCUS-RETURNED-{index}");
        app.send_batch(vec![
            StudioToApp::TextInput(TextInputEvent {
                input: format!("echo {marker}"),
                ..Default::default()
            }),
            StudioToApp::KeyDown(KeyEvent {
                key_code: KeyCode::ReturnKey,
                time: time + 0.25,
                ..Default::default()
            }),
            StudioToApp::Tick,
        ]);
        app.wait_for_text(Some(&koma_id), &format!("\n{marker}"));
    }
}

#[test]
#[cfg(target_os = "macos")]
fn sheet_scroll_preserves_focus_and_drag_indices() {
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseMove, RemoteMouseUp, RemoteScroll};

    let app = TestApp::spawn("sheet-scroll-drag", write_test_ghostty_config);
    let ids: Vec<_> = (0..4)
        .map(|index| {
            let IpcPayload::KomaId { koma_id } = app
                .ipc(IpcCommand::Terminal(TerminalCommand::New(
                    TerminalNewArgs {
                        placement: Some(KomaPlacement::EndOf("sheet-1".into())),
                        width: Some(700.0),
                        run: Some("echo SHEET-READY".into()),
                        focus: index == 0,
                        ..Default::default()
                    },
                )))
                .unwrap()
            else {
                panic!("expected terminal Koma ID");
            };
            koma_id
        })
        .collect();
    app.wait_for_text(Some(&ids[0]), "\nSHEET-READY");

    app.send_batch(vec![
        StudioToApp::Tick,
        StudioToApp::Scroll(RemoteScroll {
            time: 1.0,
            sx: 4000.0,
            x: 320.0,
            y: 300.0,
            ..Default::default()
        }),
        StudioToApp::Tick,
        StudioToApp::TextInput(TextInputEvent {
            input: "FOCUS-AFTER-SCROLL".into(),
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);
    app.wait_for_text(Some(&ids[0]), "FOCUS-AFTER-SCROLL");

    // The last koma is now on the right. Drop it before the third koma.
    let y = 18.0;
    app.send_batch(vec![
        StudioToApp::MouseDown(RemoteMouseDown {
            time: 2.0,
            button_raw_bits: 1,
            x: 1000.0,
            y,
            ..Default::default()
        }),
        StudioToApp::MouseMove(RemoteMouseMove {
            time: 2.1,
            x: 120.0,
            y,
            ..Default::default()
        }),
        StudioToApp::MouseUp(RemoteMouseUp {
            time: 2.2,
            button_raw_bits: 1,
            x: 120.0,
            y,
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);
    app.wait_until(Duration::from_secs(5), "drag did not reorder komas", || {
        matches!(
            app.ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs { sheet_id: None }))),
            Ok(IpcPayload::KomaList { komas, .. })
                if komas.iter().map(|k| &k.id).eq([&ids[0], &ids[1], &ids[3], &ids[2]])
        )
    });
}

#[test]
#[cfg(target_os = "macos")]
fn dragging_koma_right_edge_saves_width() {
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseMove, RemoteMouseUp};

    let app = TestApp::spawn("koma-resize", write_test_ghostty_config);
    let width = 700.0;
    let IpcPayload::KomaId { koma_id } = app
        .ipc(IpcCommand::Terminal(TerminalCommand::New(
            TerminalNewArgs {
                width: Some(width),
                ..Default::default()
            },
        )))
        .unwrap()
    else {
        panic!("expected terminal Koma ID");
    };
    let x = width + koma_app::data::config::Config::default().koma_gap;
    let y = 200.0;
    app.tick();
    app.send_batch(vec![StudioToApp::MouseDown(RemoteMouseDown {
        time: 1.0,
        button_raw_bits: 1,
        x,
        y,
        ..Default::default()
    })]);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseMove(RemoteMouseMove {
        time: 1.1,
        x: x + 100.0,
        y,
        ..Default::default()
    })]);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
        time: 1.2,
        button_raw_bits: 1,
        x: x + 150.0,
        y,
        ..Default::default()
    })]);
    app.tick();
    app.wait_until(
        Duration::from_secs(5),
        "drag did not save the new width",
        || {
            koma_app::data::persistence::load(&app.profile_dir())
                .unwrap()
                .and_then(|state| {
                    state
                        .koma_by_id(&koma_id.as_str().into())
                        .map(|koma| koma.sizing)
                })
                == Some(KomaSizing::Normal(KomaWidth::Fixed(
                    FixedWidth::new(width + 150.0).unwrap(),
                )))
        },
    );
}

#[test]
fn terminal_zoom_and_reopen() {
    let app = TestApp::spawn("zoom-reopen", write_test_ghostty_config);

    let IpcPayload::KomaId { koma_id } = app
        .ipc(IpcCommand::Terminal(TerminalCommand::New(
            TerminalNewArgs::default(),
        )))
        .unwrap()
    else {
        panic!("expected new Koma ID");
    };
    app.ipc(IpcCommand::Koma(KomaCommand::Resize {
        koma_id: koma_id.clone(),
        width: 900.0,
    }))
    .unwrap();
    app.ipc(IpcCommand::Koma(KomaCommand::Focus {
        koma_id: koma_id.clone(),
    }))
    .unwrap();
    let IpcPayload::KomaFocused(initial_focus) =
        app.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
    else {
        panic!("expected focused Koma");
    };
    let origin_sheet_id = initial_focus.sheet_id;

    let input = |text: &str| KomaTextArgs {
        koma_id: Some(koma_id.clone()),
        text: text.into(),
    };

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use koma_ipc::protocol::TerminalTextArgs;
        use makepad_studio_protocol::{PinchPhase, RemotePinch};

        let grid = |mark: &str| -> Vec<usize> {
            app.ipc(IpcCommand::Terminal(TerminalCommand::Run(input(&format!(
                "printf '%s%s ' GRID- {mark}; stty size"
            )))))
            .unwrap();
            let prefix = format!("GRID-{mark} ");
            let mut parsed = Vec::new();
            app.wait_until(
                Duration::from_secs(5),
                &format!("stty size output for {mark}"),
                || {
                    let Ok(IpcPayload::Text { text, .. }) = app.ipc(IpcCommand::Terminal(
                        TerminalCommand::Text(TerminalTextArgs {
                            koma_id: Some(koma_id.clone()),
                            lines: Some(100),
                        }),
                    )) else {
                        return false;
                    };
                    if let Some(nums) = text.lines().find_map(|line| {
                        let rest = line.trim_start().strip_prefix(&prefix)?;
                        let nums: Vec<usize> = rest
                            .split_whitespace()
                            .filter_map(|n| n.parse::<usize>().ok())
                            .collect();
                        (nums.len() == 2).then_some(nums)
                    }) {
                        parsed = nums;
                        return true;
                    }
                    false
                },
            );
            parsed
        };
        let wait_grid = |label: &str, pred: &dyn Fn(&[usize]) -> bool| -> Vec<usize> {
            let mut attempt = 0usize;
            let mut last = Vec::new();
            app.wait_until(Duration::from_secs(5), label, || {
                attempt += 1;
                let mark = format!("{label}-{attempt}");
                let size = grid(&mark);
                let matched = pred(&size);
                last = size;
                matched
            });
            last
        };
        let base = grid("BASE");
        assert_eq!(base.len(), 2);

        let pinch = |phase, x, scale, time| {
            StudioToApp::Pinch(RemotePinch {
                phase,
                x,
                y: 300.0,
                scale,
                time,
                ..Default::default()
            })
        };
        app.send_batch(vec![
            pinch(PinchPhase::Begin, 450.0, 1.0, 2.0),
            // The pointer leaving the terminal does not retarget an active pinch.
            pinch(PinchPhase::Update, 1270.0, 1.5, 2.1),
            pinch(PinchPhase::End, 1270.0, 1.0, 2.2),
            StudioToApp::Tick,
        ]);
        let large = wait_grid("LARGE", &|g| g[0] < base[0] && g[1] < base[1]);
        assert!(
            large[0] < base[0] && large[1] < base[1],
            "{large:?} vs {base:?}"
        );
        app.send_batch(vec![
            pinch(PinchPhase::Begin, 450.0, 1.0, 2.3),
            pinch(PinchPhase::Update, 450.0, 2.0 / 3.0, 2.4),
            pinch(PinchPhase::End, 450.0, 1.0, 2.5),
            StudioToApp::Tick,
        ]);
        assert_eq!(wait_grid("SHRUNK", &|g| g == base.as_slice()), base);
        app.send_primary_key(KeyCode::Minus, 2.6);
        let small = wait_grid("KEYBOARD", &|g| g[0] > base[0] && g[1] > base[1]);
        assert!(
            small[0] > base[0] && small[1] > base[1],
            "{small:?} vs {base:?}"
        );
        app.send_primary_key(KeyCode::Key0, 2.7);
        assert_eq!(wait_grid("DEFAULT", &|g| g == base.as_slice()), base);
    }

    // Create a second Sheet so reopen verifies restoring focus across Sheets.
    app.ipc(IpcCommand::Sheet(SheetCommand::New {
        label: "Other".into(),
        focus: false,
    }))
    .unwrap();
    app.ipc(IpcCommand::Koma(KomaCommand::Close {
        koma_id: koma_id.clone(),
    }))
    .unwrap();
    assert!(matches!(
        app.ipc(IpcCommand::Koma(KomaCommand::Exists {
            koma_id: koma_id.clone()
        }))
        .unwrap(),
        IpcPayload::KomaExists { exists: false, .. }
    ));
    app.ipc(IpcCommand::Sheet(SheetCommand::Focus { sheet_index: 2 }))
        .unwrap();

    let reopen_koma = |time_base: f64| {
        app.send_koma_key(KeyCode::KeyU, time_base);
        app.wait_until(
            Duration::from_secs(5),
            "u did not reopen and focus the closed Koma",
            || {
                let IpcPayload::KomaFocused(focused) =
                    app.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
                else {
                    return false;
                };
                if focused.koma.as_ref().is_some_and(|koma| koma.id == koma_id) {
                    assert_eq!(focused.sheet_id, origin_sheet_id);
                    let saved = koma_app::data::persistence::load(&app.profile_dir())
                        .unwrap()
                        .unwrap();
                    assert_eq!(
                        saved.koma_by_id(&koma_id.as_str().into()).unwrap().sizing,
                        KomaSizing::Normal(KomaWidth::Fixed(FixedWidth::new(900.0).unwrap()))
                    );
                    true
                } else {
                    false
                }
            },
        );
    };
    reopen_koma(4.0);

    // Return from KomaMode to ContentInput before typing `exit` in the reopened terminal.
    app.send_batch(vec![
        StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::Escape,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 4.2,
        }),
        StudioToApp::Tick,
    ]);

    // Exited terminal (e.g. via C-d / exit) is also pushed to the reopen stack.
    app.ipc(IpcCommand::Terminal(TerminalCommand::Send(input("exit"))))
        .unwrap();
    app.ipc(IpcCommand::Terminal(TerminalCommand::Press(input("Enter"))))
        .unwrap();
    app.wait_until(
        Duration::from_secs(5),
        "exited terminal Koma was not removed",
        || {
            matches!(
                app.ipc(IpcCommand::Koma(KomaCommand::Exists {
                    koma_id: koma_id.clone()
                }))
                .unwrap(),
                IpcPayload::KomaExists { exists: false, .. }
            )
        },
    );
    reopen_koma(4.5);
}

#[test]
fn overview_mode_navigation_zoom_and_exit() {
    let app = TestApp::spawn("overview-mode", write_test_ghostty_config);

    let key = |key_code, time| {
        let event = KeyEvent {
            key_code,
            time,
            ..Default::default()
        };
        [StudioToApp::KeyDown(event), StudioToApp::KeyUp(event)]
    };
    let send_key = |key_code, time| {
        let mut events = key(key_code, time).to_vec();
        events.push(StudioToApp::Tick);
        app.send_batch(events);
    };
    let focused_id = || -> String {
        let IpcPayload::KomaFocused(focused) =
            app.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
        else {
            panic!("expected KomaFocused payload");
        };
        focused.koma.expect("expected focused koma").id
    };
    let spawn_term = || -> String {
        let IpcPayload::KomaId { koma_id } = app
            .ipc(IpcCommand::Terminal(TerminalCommand::New(
                TerminalNewArgs::default(),
            )))
            .unwrap()
        else {
            panic!("expected KomaId payload");
        };
        koma_id
    };

    let term_a = spawn_term();
    let term_b = spawn_term();
    app.ipc(IpcCommand::Sheet(SheetCommand::New {
        label: "Second".into(),
        focus: true,
    }))
    .unwrap();
    let term_c = spawn_term();
    assert_eq!(focused_id(), term_c);

    // Enter Overview via Primary+Shift+O, navigate sheets/komas, zoom, and verify text does not leak.
    app.send_primary_key_with_shift(KeyCode::KeyO, true, 1.0);
    app.tick();
    app.send_batch(vec![
        StudioToApp::TextInput(TextInputEvent {
            input: "OVERVIEW_LEAK".into(),
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);

    send_key(KeyCode::KeyK, 1.1);
    app.wait_until(
        Duration::from_secs(5),
        "k in Overview did not switch back to sheet 0",
        || focused_id() == term_b,
    );
    send_key(KeyCode::KeyH, 1.2);
    app.wait_until(
        Duration::from_secs(5),
        "h in Overview did not focus previous Koma",
        || focused_id() == term_a,
    );

    send_key(KeyCode::Minus, 1.3);
    send_key(KeyCode::Equals, 1.4);
    send_key(KeyCode::Key0, 1.5);
    app.tick();

    // Exit Overview via ReturnKey and let the settle animation finish before typing.
    send_key(KeyCode::ReturnKey, 1.6);
    for _ in 0..25 {
        std::thread::sleep(Duration::from_millis(20));
        app.tick();
    }
    app.send_batch(vec![
        StudioToApp::TextInput(TextInputEvent {
            input: "echo OVERVIEW_EXITED".into(),
            ..Default::default()
        }),
        StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::ReturnKey,
            time: 1.7,
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);
    app.wait_for_text(Some(&term_a), "OVERVIEW_EXITED");

    let IpcPayload::Text { text, .. } = app
        .ipc(IpcCommand::Terminal(TerminalCommand::Text(
            koma_ipc::protocol::TerminalTextArgs {
                koma_id: Some(term_c),
                lines: None,
            },
        )))
        .unwrap()
    else {
        panic!("expected Text payload");
    };
    assert!(!text.contains("OVERVIEW_LEAK"), "unexpected leak: {text}");
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_popup_notifications_survive_navigation() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use koma_ipc::protocol::{
        KomaTarget, NotificationCommand, NotificationListArgs, WebReadArgs, WebReloadArgs,
    };
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseUp};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut navigation = 0;
        for mut stream in listener.incoming().map_while(Result::ok) {
            stream
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut request = [0; 4096];
            let Ok(size) = stream.read(&mut request) else {
                continue;
            };
            let request = &request[..size];
            let body = if request.starts_with(b"GET /source ") {
                r#"<!doctype html><title>Open popup</title>
<button style="display:block;width:280px;height:200px">Open</button>
<script>
window.openerMessages = [];
window.addEventListener('message', (event) => {
  window.openerMessages.push(event.data);
});
document.querySelector('button').onclick = () => {
  window.child = window.open(window.openBlank ? '' : '/popup', '_blank', 'popup,width=500,height=600');
};
</script>"#.into()
            } else if request.starts_with(b"GET /popup ") {
                navigation += 1;
                format!(
                    r#"<!doctype html><title>Popup {navigation}</title>
<script>
window.komaInjectionAtStart = {{
  notification: globalThis.Notification?.name ?? 'absent',
  webNavigation: !!window.__komaWebNavigation,
}};
if (window.opener) {{
  window.opener.postMessage('popup-' + {navigation}, '*');
}}
</script>"#
                )
            } else {
                String::new()
            };
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            if navigation == 3 {
                break;
            }
        }
    });

    let app = TestApp::spawn("popup-notifications", write_test_ghostty_config);
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let tick_sender = app.sender.clone();
    let ticks = std::thread::spawn(move || {
        while stopped.recv_timeout(Duration::from_millis(16))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            send_to_app(&tick_sender, vec![StudioToApp::Tick]);
        }
    });
    let IpcPayload::WebKoma(source) = app
        .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
            url: format!("http://{addr}/source"),
            focus: true,
            wait: true,
            ..Default::default()
        })))
        .unwrap()
    else {
        panic!("expected opener Web Koma");
    };
    assert_eq!(
        source.url.as_deref(),
        Some(format!("http://{addr}/source").as_str())
    );
    app.wait_until(Duration::from_secs(10), "opener page did not load", || {
        matches!(
            app.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget { koma_id: Some(source.koma_id.clone()) }))),
            Ok(IpcPayload::WebUrl { title, .. }) if title == "Open popup"
        )
    });
    let read = app
        .ipc(IpcCommand::Web(WebCommand::Read(WebReadArgs {
            koma_id: Some(source.koma_id.clone()),
            within: None,
        })))
        .unwrap();
    let IpcPayload::WebRead(data) = read else {
        panic!("expected WebRead, got {read:?}");
    };
    assert_eq!(data.koma_id, source.koma_id);
    assert_eq!(data.title.as_deref(), Some("Open popup"));
    let eval = |id: &str, script: String| {
        app.ipc(IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
            koma_id: Some(id.into()),
            script,
        })))
    };
    let open_popup = |time| {
        app.send_batch(vec![
            StudioToApp::MouseDown(RemoteMouseDown {
                x: 100.0,
                y: 125.0,
                time,
                button_raw_bits: 1,
                ..Default::default()
            }),
            StudioToApp::MouseUp(RemoteMouseUp {
                x: 100.0,
                y: 125.0,
                time: time + 0.01,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
        let mut popup = None;
        app.wait_until(
            Duration::from_secs(10),
            &format!("popup {time} did not open"),
            || {
                let IpcPayload::KomaList { komas, .. } = app
                    .ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                        sheet_id: None,
                    })))
                    .unwrap()
                else {
                    panic!("expected Koma list")
                };
                popup = komas
                    .into_iter()
                    .find(|koma| koma.id != source.koma_id)
                    .map(|koma| koma.id);
                popup.is_some()
            },
        );
        popup.unwrap()
    };
    let assert_notification = |id: &str, navigation| {
        let title = format!("Popup {navigation}");
        let script = format!(
            r#"document.title === '{title}' && window.komaInjectionAtStart?.notification === 'KomaNotification' && window.komaInjectionAtStart?.webNavigation === true && globalThis.Notification?.name === 'KomaNotification' && (new Notification('{title}'), true)"#
        );
        app.wait_until(Duration::from_secs(5), &format!("{title} has no notification bridge"), || {
            matches!(eval(id, script.clone()), Ok(IpcPayload::WebEval { value, .. }) if value == "true")
        });
        app.wait_until(Duration::from_secs(5), &format!("{title} did not postMessage opener"), || {
            matches!(
                eval(&source.koma_id, format!("window.openerMessages.includes('popup-{navigation}')")),
                Ok(IpcPayload::WebEval { value, .. }) if value == "true"
            )
        });
        app.wait_until(
            Duration::from_secs(5),
            &format!("{title} notification was not delivered"),
            || {
                let IpcPayload::NotificationList { notifications } = app
                    .ipc(IpcCommand::Notification(NotificationCommand::List(
                        NotificationListArgs {
                            koma_id: Some(id.into()),
                            ..Default::default()
                        },
                    )))
                    .unwrap()
                else {
                    panic!("expected notification list")
                };
                notifications
                    .iter()
                    .any(|notification| notification.title == format!("{addr} — {title}"))
            },
        );
    };

    let popup = open_popup(1.0);
    assert_notification(&popup, 1);
    app.ipc(IpcCommand::Web(WebCommand::Reload(WebReloadArgs {
        koma_id: Some(popup.clone()),
        koma_api: None,
        wait: true,
    })))
    .unwrap();
    assert_notification(&popup, 2);
    app.ipc(IpcCommand::Koma(KomaCommand::Close { koma_id: popup }))
        .unwrap();
    app.ipc(IpcCommand::Koma(KomaCommand::Focus {
        koma_id: source.koma_id.clone(),
    }))
    .unwrap();
    eval(&source.koma_id, "window.openBlank = true".into()).unwrap();

    let blank = open_popup(2.0);
    app.wait_until(Duration::from_secs(5), "popup did not open at about:blank", || {
        matches!(
            app.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget { koma_id: Some(blank.clone()) }))),
            Ok(IpcPayload::WebUrl { url, .. }) if url == "about:blank"
        )
    });
    eval(&source.koma_id, "window.child.location = '/popup'".into()).unwrap();
    assert_notification(&blank, 3);
    drop(stop);
    ticks.join().unwrap();
    server.join().unwrap();
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_window_open_about_blank_without_popup_feature_navigates() {
    use std::io::{Read, Write};
    use std::net::TcpListener;

    use koma_ipc::protocol::KomaTarget;
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseUp};

    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let addr = listener.local_addr().unwrap();
    let server = std::thread::spawn(move || {
        let mut target_served = false;
        for mut stream in listener.incoming().map_while(Result::ok) {
            stream
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut request = [0; 4096];
            let Ok(size) = stream.read(&mut request) else {
                continue;
            };
            let request = &request[..size];
            let body = if request.starts_with(b"GET /source ") {
                r#"<!doctype html><title>Open blank</title>
<button style="display:block;width:280px;height:200px">Open</button>
<script>
document.querySelector('button').onclick = () => {
  const child = window.open('about:blank', '_blank');
  child.location.href = '/target';
};
</script>"#
            } else if request.starts_with(b"GET /target ") {
                target_served = true;
                r#"<!doctype html><title>Blank target</title><p>loaded</p>"#
            } else {
                ""
            };
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            if target_served {
                break;
            }
        }
    });

    let app = TestApp::spawn("about-blank-window-open", write_test_ghostty_config);
    let (stop, stopped) = std::sync::mpsc::channel::<()>();
    let tick_sender = app.sender.clone();
    let ticks = std::thread::spawn(move || {
        while stopped.recv_timeout(Duration::from_millis(16))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            send_to_app(&tick_sender, vec![StudioToApp::Tick]);
        }
    });
    let IpcPayload::WebKoma(source) = app
        .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
            url: format!("http://{addr}/source"),
            focus: true,
            wait: true,
            ..Default::default()
        })))
        .unwrap()
    else {
        panic!("expected opener Web Koma");
    };
    app.wait_until(Duration::from_secs(10), "opener page did not load", || {
        matches!(
            app.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget {
                koma_id: Some(source.koma_id.clone()),
            }))),
            Ok(IpcPayload::WebUrl { title, .. }) if title == "Open blank"
        )
    });

    app.send_batch(vec![
        StudioToApp::MouseDown(RemoteMouseDown {
            x: 100.0,
            y: 125.0,
            time: 1.0,
            button_raw_bits: 1,
            ..Default::default()
        }),
        StudioToApp::MouseUp(RemoteMouseUp {
            x: 100.0,
            y: 125.0,
            time: 1.01,
            button_raw_bits: 1,
            ..Default::default()
        }),
    ]);

    let mut popup_id = None;
    app.wait_until(
        Duration::from_secs(10),
        "about:blank window did not open",
        || {
            let IpcPayload::KomaList { komas, .. } = app
                .ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                    sheet_id: None,
                })))
                .unwrap()
            else {
                panic!("expected Koma list");
            };
            popup_id = komas
                .into_iter()
                .find(|koma| koma.id != source.koma_id)
                .map(|koma| koma.id);
            popup_id.is_some()
        },
    );
    let popup_id = popup_id.unwrap();
    app.wait_until(
        Duration::from_secs(10),
        "about:blank child did not navigate to /target",
        || {
            matches!(
                app.ipc(IpcCommand::Web(WebCommand::Url(KomaTarget {
                    koma_id: Some(popup_id.clone()),
                }))),
                Ok(IpcPayload::WebUrl { url, title, .. })
                    if url == format!("http://{addr}/target") && title == "Blank target"
            )
        },
    );

    drop(stop);
    ticks.join().unwrap();
    server.join().unwrap();
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_zoom() {
    use makepad_studio_protocol::{PinchPhase, RemotePinch};

    let app = TestApp::spawn("web-zoom", |_| {});

    std::thread::scope(|scope| {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let tick_sender = app.sender.clone();
        scope.spawn(move || {
            while stopped.recv_timeout(Duration::from_millis(16))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                send_to_app(&tick_sender, vec![StudioToApp::Tick]);
            }
        });

        let html = app.tmp.join("zoom.html");
        std::fs::write(&html, "<!doctype html><title>Zoom test</title>").unwrap();
        let new_page = || {
            let IpcPayload::WebKoma(web) = app
                .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
                    url: html.display().to_string(),
                    ..Default::default()
                })))
                .unwrap()
            else {
                panic!("expected Web Koma ID");
            };
            web.koma_id
        };
        let a = new_page();
        let b = new_page();
        let wait_number = |id: &str, expr: &str, accept: &dyn Fn(f64) -> bool| {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let outcome = app.ipc(IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
                    koma_id: Some(id.into()),
                    script: format!("document.title === 'Zoom test' ? ({expr}) : null"),
                })));
                if let Ok(IpcPayload::WebEval { value, .. }) = &outcome {
                    if let Ok(number) = value.parse::<f64>() {
                        if accept(number) {
                            return number;
                        }
                    }
                }
                assert!(Instant::now() < deadline, "{id} {expr}: {outcome:?}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        let width = wait_number(&a, "innerWidth", &|_| true);
        let base = wait_number(&b, "visualViewport.scale", &|_| true);
        let pinch = |scale| {
            let event = |phase, scale| {
                StudioToApp::Pinch(RemotePinch {
                    phase,
                    scale,
                    x: 280.0,
                    y: 300.0,
                    time: 5.0,
                    ..Default::default()
                })
            };
            app.send_batch(vec![event(PinchPhase::Begin, 1.0)]);
            for _ in 0..7 {
                app.send_batch(vec![event(PinchPhase::Update, scale)]);
                std::thread::sleep(Duration::from_millis(16));
            }
            app.send_batch(vec![event(PinchPhase::End, 1.0)]);
        };
        pinch(1.13);
        let enlarged = wait_number(&a, "visualViewport.scale", &|scale| scale > 1.1);
        assert_eq!(wait_number(&a, "innerWidth", &|_| true), width);
        assert_eq!(wait_number(&b, "visualViewport.scale", &|_| true), base);
        assert!(wait_number(&a, "visualViewport.offsetLeft", &|_| true) > 20.0);
        assert!(wait_number(&a, "visualViewport.offsetTop", &|_| true) > 20.0);
        pinch(0.86);
        wait_number(&a, "visualViewport.scale", &|scale| scale < enlarged - 0.1);

        pinch(1.13);
        let visual = wait_number(&a, "visualViewport.scale", &|scale| scale > 1.1);
        let other_width = wait_number(&b, "innerWidth", &|_| true);
        app.ipc(IpcCommand::Koma(KomaCommand::Focus { koma_id: a.clone() }))
            .unwrap();
        app.send_primary_key(KeyCode::Equals, 6.0);
        let zoomed_width = |value: f64| (value - width / 1.1).abs() <= 1.0;
        wait_number(&a, "innerWidth", &zoomed_width);
        assert_eq!(wait_number(&b, "innerWidth", &|_| true), other_width);
        assert!((wait_number(&a, "visualViewport.scale", &|_| true) - visual).abs() < 0.01);

        app.send_primary_key(KeyCode::Minus, 6.1);
        wait_number(&a, "innerWidth", &|value| value == width);
        app.send_primary_key(KeyCode::Equals, 6.2);
        wait_number(&a, "innerWidth", &zoomed_width);
        app.send_primary_key(KeyCode::Key0, 6.3);
        wait_number(&a, "innerWidth", &|value| value == width);
        wait_number(&a, "visualViewport.scale", &|scale| scale == base);
        pinch(1.13);
        wait_number(&a, "visualViewport.scale", &|scale| scale > 1.1);

        drop(stop);
    });
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_key_up_does_not_retrigger_key_down() {
    let app = TestApp::spawn("web-keyup", |_| {});

    std::thread::scope(|scope| {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let tick_sender = app.sender.clone();
        scope.spawn(move || {
            while stopped.recv_timeout(Duration::from_millis(16))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                send_to_app(&tick_sender, vec![StudioToApp::Tick]);
            }
        });

        let html = app.tmp.join("keyup.html");
        std::fs::write(
            &html,
            r#"<!doctype html><title>KeyUp test</title>
<input id="t" value="abcdef" autofocus />
<div style="height: 3000px"></div>
<script>
window.__log = [];
for (const ev of ['keydown', 'keyup']) {
  window.addEventListener(ev, (e) => {
    window.__log.push(ev + ':' + e.key);
  });
}
</script>"#,
        )
        .unwrap();

        let IpcPayload::WebKoma(web) = app
            .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
                url: html.display().to_string(),
                ..Default::default()
            })))
            .unwrap()
        else {
            panic!("expected Web Koma ID");
        };
        let id = web.koma_id;

        let eval = |script: &str| -> String {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let outcome = app.ipc(IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
                    koma_id: Some(id.clone()),
                    script: script.to_string(),
                })));
                if let Ok(IpcPayload::WebEval { value, .. }) = outcome {
                    return value;
                }
                assert!(Instant::now() < deadline, "eval failed: {script}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };

        let deadline = Instant::now() + Duration::from_secs(10);
        while eval("document.title === 'KeyUp test'") != "true" {
            assert!(Instant::now() < deadline, "page did not load");
            std::thread::sleep(Duration::from_millis(50));
        }

        app.ipc(IpcCommand::Koma(KomaCommand::Focus {
            koma_id: id.clone(),
        }))
        .unwrap();
        std::thread::sleep(Duration::from_millis(200));

        let wait_log_len = |expected: usize| {
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                if eval("window.__log.length").parse::<usize>() == Ok(expected) {
                    return;
                }
                assert!(
                    Instant::now() < deadline,
                    "timed out waiting for {expected} key events, got {}",
                    eval("JSON.stringify(window.__log)"),
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };

        // 1. ArrowRight in <input> moves the caret once on KeyDown, not again on KeyUp.
        eval("(() => { const t = document.getElementById('t'); t.focus(); t.setSelectionRange(0, 0); window.__log = []; return 0; })()");
        app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::ArrowRight,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 1.0,
        })]);
        wait_log_len(1);
        assert_eq!(eval("document.getElementById('t').selectionStart"), "1");
        app.send_batch(vec![StudioToApp::KeyUp(KeyEvent {
            key_code: KeyCode::ArrowRight,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 1.1,
        })]);
        wait_log_len(2);
        assert_eq!(eval("document.getElementById('t').selectionStart"), "1");
        assert_eq!(
            eval("JSON.stringify(window.__log)"),
            r#""[\"keydown:ArrowRight\",\"keyup:ArrowRight\"]""#,
        );

        // 2. ArrowDown scrolls once on KeyDown, not again on KeyUp.
        eval("(() => { document.getElementById('t').blur(); window.scrollTo(0, 0); window.__log = []; return 0; })()");
        app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::ArrowDown,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 2.0,
        })]);
        wait_log_len(1);
        let y_down = {
            let deadline = Instant::now() + Duration::from_secs(2);
            let mut prev = 0.0;
            loop {
                std::thread::sleep(Duration::from_millis(50));
                let cur: f64 = eval("window.scrollY").parse().unwrap();
                if cur > 0.0 && cur == prev {
                    break cur;
                }
                prev = cur;
                assert!(Instant::now() < deadline, "ArrowDown scroll did not settle");
            }
        };
        app.send_batch(vec![StudioToApp::KeyUp(KeyEvent {
            key_code: KeyCode::ArrowDown,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 2.1,
        })]);
        wait_log_len(2);
        std::thread::sleep(Duration::from_millis(100));
        let y_up: f64 = eval("window.scrollY").parse().unwrap();
        assert_eq!(y_up, y_down, "ArrowDown KeyUp must not scroll again");
        assert_eq!(
            eval("JSON.stringify(window.__log)"),
            r#""[\"keydown:ArrowDown\",\"keyup:ArrowDown\"]""#,
        );

        // 3. Function keys and modified keys dispatch keyup, not a second keydown.
        for (expected_key, key_code, modifiers) in [
            ("Escape", KeyCode::Escape, KeyModifiers::default()),
            ("Home", KeyCode::Home, KeyModifiers::default()),
            ("Delete", KeyCode::Delete, KeyModifiers::default()),
            ("F1", KeyCode::F1, KeyModifiers::default()),
            (
                "ArrowRight",
                KeyCode::ArrowRight,
                KeyModifiers {
                    alt: true,
                    ..Default::default()
                },
            ),
        ] {
            eval("(() => { window.__log = []; return 0; })()");
            app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: 3.0,
            })]);
            wait_log_len(1);
            app.send_batch(vec![StudioToApp::KeyUp(KeyEvent {
                key_code,
                modifiers,
                is_repeat: false,
                time: 3.1,
            })]);
            wait_log_len(2);
            assert_eq!(
                eval("JSON.stringify(window.__log)"),
                format!(r#""[\"keydown:{expected_key}\",\"keyup:{expected_key}\"]""#),
                "unexpected DOM events for {expected_key}",
            );
        }

        eval("(() => { window.__log = []; return 0; })()");
        let ctrl = KeyModifiers {
            control: true,
            ..Default::default()
        };
        app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::KeyA,
            modifiers: ctrl,
            is_repeat: false,
            time: 4.0,
        })]);
        wait_log_len(1);
        app.send_batch(vec![StudioToApp::KeyUp(KeyEvent {
            key_code: KeyCode::KeyA,
            modifiers: ctrl,
            is_repeat: false,
            time: 4.1,
        })]);
        wait_log_len(2);
        assert_eq!(
            eval("window.__log[window.__log.length - 1]"),
            r#""keyup:a""#,
            "Ctrl+KeyA KeyUp must dispatch keyup",
        );

        drop(stop);
    });
}

#[test]
#[ignore = "requires CEF distribution and browser host (run via `just test::e2e-web`)"]
fn web_links_remain_clickable_after_right_click_context_menu() {
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseMove, RemoteMouseUp};

    let app = TestApp::spawn("web-right-click", |_| {});

    std::thread::scope(|scope| {
        let (stop, stopped) = std::sync::mpsc::channel::<()>();
        let tick_sender = app.sender.clone();
        scope.spawn(move || {
            while stopped.recv_timeout(Duration::from_millis(16))
                == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
            {
                send_to_app(&tick_sender, vec![StudioToApp::Tick]);
            }
        });

        let target = app.tmp.join("target.html");
        std::fs::write(
            &target,
            r##"<!doctype html><title>Target page</title>
<style>html,body{margin:0;width:100%;height:100%}#tbtn{display:block;width:100%;height:100%;font-size:24px}</style>
<a id="tbtn" href="#ok">Target Link</a>
<script>
window.__log = [];
for (const ev of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click']) {
  document.getElementById('tbtn').addEventListener(ev, (e) => {
    window.__log.push(ev + ':b=' + e.button + ',bs=' + e.buttons);
  });
}
</script>"##,
        )
        .unwrap();

        let html = app.tmp.join("source.html");
        std::fs::write(
            &html,
            r##"<!doctype html><title>RightClick test</title>
<style>html,body{margin:0;width:100%;height:100%}#lnk{display:block;width:100%;height:100%;font-size:24px}</style>
<a id="lnk" href="target.html">Open target</a>
<script>
window.__log = [];
const lnk = document.getElementById('lnk');
for (const ev of ['pointerdown', 'pointerup', 'mousedown', 'mouseup', 'contextmenu', 'click']) {
  lnk.addEventListener(ev, (e) => {
    if (ev === 'click') e.preventDefault();
    window.__log.push(ev + ':b=' + e.button + ',bs=' + e.buttons);
  });
}
</script>"##,
        )
        .unwrap();

        let IpcPayload::WebKoma(web) = app
            .ipc(IpcCommand::Web(WebCommand::New(WebNewArgs {
                url: html.display().to_string(),
                ..Default::default()
            })))
            .unwrap()
        else {
            panic!("expected Web Koma ID");
        };
        let source_id = web.koma_id;

        let eval = |koma_id: &str, script: &str| -> String {
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                let outcome = app.ipc(IpcCommand::Web(WebCommand::Eval(WebEvalArgs {
                    koma_id: Some(koma_id.to_string()),
                    script: script.to_string(),
                })));
                if let Ok(IpcPayload::WebEval { value, .. }) = outcome {
                    return value;
                }
                assert!(Instant::now() < deadline, "eval failed: {script}");
                std::thread::sleep(Duration::from_millis(50));
            }
        };

        let deadline = Instant::now() + Duration::from_secs(10);
        while eval(&source_id, "document.title === 'RightClick test'") != "true" {
            assert!(Instant::now() < deadline, "page did not load");
            std::thread::sleep(Duration::from_millis(50));
        }

        // 1. Right-click -> dismiss outside -> left-click on the same Web Koma must not carry stuck right-button state.
        app.send_batch(vec![StudioToApp::MouseDown(RemoteMouseDown {
            x: 200.0,
            y: 200.0,
            time: 1.0,
            button_raw_bits: 2,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(150));
        app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x: 200.0,
            y: 200.0,
            time: 1.15,
            button_raw_bits: 2,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(150));

        app.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                x: 40.0,
                y: 80.0,
                time: 1.9,
                ..Default::default()
            }),
            StudioToApp::MouseDown(RemoteMouseDown {
                x: 40.0,
                y: 80.0,
                time: 2.0,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
        std::thread::sleep(Duration::from_millis(50));
        app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x: 40.0,
            y: 80.0,
            time: 2.05,
            button_raw_bits: 1,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(150));

        app.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                x: 200.0,
                y: 200.0,
                time: 2.9,
                ..Default::default()
            }),
            StudioToApp::MouseDown(RemoteMouseDown {
                x: 200.0,
                y: 200.0,
                time: 3.0,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
        std::thread::sleep(Duration::from_millis(50));
        app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x: 200.0,
            y: 200.0,
            time: 3.05,
            button_raw_bits: 1,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(200));

        let log = eval(&source_id, "JSON.stringify(window.__log || [])");
        assert!(
            log.contains("pointerdown:b=0,bs=1")
                && log.contains("pointerup:b=0,bs=0")
                && log.contains("click:b=0,bs=0"),
            "expected clean left click without stuck right button; log={log}"
        );

        // 2. Right-click -> Link (3) -> New Koma (1) -> left-click in the new Web Koma must deliver MouseUp/click.
        app.send_batch(vec![StudioToApp::MouseDown(RemoteMouseDown {
            x: 300.0,
            y: 300.0,
            time: 4.0,
            button_raw_bits: 2,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(150));
        app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x: 300.0,
            y: 300.0,
            time: 4.15,
            button_raw_bits: 2,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(150));

        // Menu order on a link: Reload (1), Back (2), Link (3) -> New Koma (1).
        app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::Key3,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 4.5,
        })]);
        std::thread::sleep(Duration::from_millis(100));
        app.send_batch(vec![StudioToApp::KeyDown(KeyEvent {
            key_code: KeyCode::Key1,
            modifiers: KeyModifiers::default(),
            is_repeat: false,
            time: 4.7,
        })]);

        let mut new_id = None;
        app.wait_until(Duration::from_secs(10), "new koma did not open", || {
            let IpcPayload::KomaList { komas, .. } = app
                .ipc(IpcCommand::Koma(KomaCommand::List(KomaListArgs {
                    sheet_id: None,
                })))
                .unwrap()
            else {
                panic!("expected Koma list");
            };
            new_id = komas.into_iter().find(|k| k.id != source_id).map(|k| k.id);
            new_id.is_some()
        });
        let new_id = new_id.unwrap();

        let deadline = Instant::now() + Duration::from_secs(10);
        while eval(&new_id, "document.title === 'Target page'") != "true" {
            assert!(Instant::now() < deadline, "target page did not load");
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(200));

        app.send_batch(vec![
            StudioToApp::MouseMove(RemoteMouseMove {
                x: 900.0,
                y: 300.0,
                time: 6.0,
                ..Default::default()
            }),
            StudioToApp::MouseDown(RemoteMouseDown {
                x: 900.0,
                y: 300.0,
                time: 6.05,
                button_raw_bits: 1,
                ..Default::default()
            }),
        ]);
        std::thread::sleep(Duration::from_millis(50));
        app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
            x: 900.0,
            y: 300.0,
            time: 6.1,
            button_raw_bits: 1,
            ..Default::default()
        })]);
        std::thread::sleep(Duration::from_millis(200));

        let new_log = eval(&new_id, "JSON.stringify(window.__log || [])");
        let hash = eval(&new_id, "location.hash");
        assert_eq!(hash, "\"#ok\"", "new koma link click failed; log={new_log}");
        assert!(
            new_log.contains("pointerup:b=0,bs=0") && new_log.contains("click:b=0,bs=0"),
            "expected pointerup and click in new koma; log={new_log}"
        );

        drop(stop);
    });
}

#[test]
fn ime_stays_active_across_focus_changes() {
    use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseMove, RemoteMouseUp};
    let app = TestApp::spawn("ime-focus", write_test_ghostty_config);

    // Create two Terminal Komas side by side.
    app.send_primary_key_with_shift(KeyCode::KeyT, true, 1.0);
    app.wait_until(
        Duration::from_secs(5),
        "first terminal did not appear",
        || {
            matches!(
                app.ipc(IpcCommand::Sheet(SheetCommand::Overview)),
                Ok(IpcPayload::Overview { sheets }) if sheets[0].komas.len() == 1
            )
        },
    );
    app.send_primary_key_with_shift(KeyCode::KeyT, true, 1.2);
    app.wait_until(
        Duration::from_secs(5),
        "second terminal did not appear",
        || {
            matches!(
                app.ipc(IpcCommand::Sheet(SheetCommand::Overview)),
                Ok(IpcPayload::Overview { sheets }) if sheets[0].komas.len() == 2
            )
        },
    );

    let focused_id = || -> String {
        let IpcPayload::KomaFocused(focused) =
            app.ipc(IpcCommand::Koma(KomaCommand::Focused)).unwrap()
        else {
            panic!("expected focused Koma");
        };
        focused.koma.expect("expected focused koma").id
    };
    let IpcPayload::Overview { sheets } =
        app.ipc(IpcCommand::Sheet(SheetCommand::Overview)).unwrap()
    else {
        panic!("expected overview");
    };
    let first_id = sheets[0].komas[0].id.clone();
    let second_id = sheets[0].komas[1].id.clone();
    assert_eq!(focused_id(), second_id);

    app.wait_until(
        Duration::from_secs(5),
        "IME did not become visible on focused terminal",
        || app.ime_visible() == Some(true),
    );

    // Open Command Palette (TextInput) and close it with Escape to return focus to the terminal.
    app.send_primary_key(KeyCode::KeyT, 2.0);
    app.tick();
    app.tick();
    let esc = KeyEvent {
        key_code: KeyCode::Escape,
        time: 2.2,
        ..Default::default()
    };
    app.send_batch(vec![StudioToApp::KeyDown(esc), StudioToApp::KeyUp(esc)]);
    app.tick();
    app.tick();
    assert_eq!(focused_id(), second_id);
    assert_eq!(
        app.ime_visible(),
        Some(true),
        "IME should stay active after returning from Command Palette TextInput"
    );

    // Click the first (left) terminal so focus moves backwards in widget tree order.
    app.send_batch(vec![
        StudioToApp::MouseMove(RemoteMouseMove {
            x: 150.0,
            y: 300.0,
            time: 3.0,
            ..Default::default()
        }),
        StudioToApp::MouseDown(RemoteMouseDown {
            x: 150.0,
            y: 300.0,
            time: 3.05,
            button_raw_bits: 1,
            ..Default::default()
        }),
    ]);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
        x: 150.0,
        y: 300.0,
        time: 3.1,
        button_raw_bits: 1,
        ..Default::default()
    })]);
    app.wait_until(
        Duration::from_secs(5),
        "click did not move focus to the first terminal",
        || focused_id() == first_id,
    );
    app.tick();
    assert_eq!(
        app.ime_visible(),
        Some(true),
        "IME should stay active after moving focus to another terminal"
    );
}
