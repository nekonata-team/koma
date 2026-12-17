#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::path::Path;

use koma_core::model::{FixedWidth, KomaSizing, KomaWidth};
use koma_ipc::protocol::{IpcCommand, KomaCommand, KomaPlacement, TerminalNewArgs};
use makepad_studio_protocol::KeyCode;

use crate::harness::{E2eApp, DEFAULT_TIMEOUT};

#[test]
fn keyboard_creates_terminal_accepts_ime_renames_via_palette_and_stows_to_drawer() {
    // Given: 空の Sheet を持つ Workspace
    let app = E2eApp::start("keyboard-terminal-flow");
    assert!(app.overview()[0].komas.is_empty());

    // When: Primary+Shift+T で Terminal Koma を作成する
    app.press_primary_shift(KeyCode::KeyT);

    // Then: Sheet 1 に Terminal Koma が 1 つ作られる
    app.wait_until(
        DEFAULT_TIMEOUT,
        "Primary+Shift+T via StudioToApp did not create a Terminal Koma",
        || app.overview()[0].komas.len() == 1,
    );

    // When: IME 変換前テキストと確定テキストを送信する
    app.ime_commit("にほんご", "日本語テスト");

    // Then: 確定した日本語テキストが端末に表示される
    app.wait_for_text(None, "日本語テスト");

    // When: Ctrl+, r で Palette リネームを開き、2 回連続で IME 確定してから Enter を押す
    app.press_koma(KeyCode::KeyR);
    app.ticks(2);
    app.ime_commits_and_enter(&[("にほんご", "日本語"), ("こま", "コマ")]);

    // Then: 前の確定を上書きせず "日本語コマ" にリネームされる
    app.wait_until(
        DEFAULT_TIMEOUT,
        "Consecutive IME commits in Palette did not rename focused Koma",
        || app.koma_list(None).iter().any(|k| k.label == "日本語コマ"),
    );

    // When: Ctrl+, a で Koma を Drawer に収納する
    app.press_koma(KeyCode::KeyA);

    // Then: Drawer に 1 件追加される
    app.wait_until(
        DEFAULT_TIMEOUT,
        "Ctrl+, then 'a' via StudioToApp did not stow Koma to Drawer",
        || app.drawer_list().len() == 1,
    );
}

#[test]
fn ipc_sheet_koma_and_pty_lifecycle() {
    // Given: 初期状態の Workspace
    let app = E2eApp::start("ipc-pty");

    // When: バックグラウンドの Sheet "Checks" と初期コマンド付き Terminal Koma を作成し、移動・リサイズ・フォーカスする
    let sheet_id = app.new_sheet("Checks", false);
    let koma_id = app.new_terminal(TerminalNewArgs {
        cwd: None,
        run: Some("echo FIRST-CHECK".into()),
        ..Default::default()
    });
    assert_eq!(
        app.move_koma(&koma_id, KomaPlacement::EndOf(koma_id.clone()))
            .unwrap_err(),
        format!("Sheet not found: {koma_id}")
    );
    app.move_koma(&koma_id, KomaPlacement::EndOf(sheet_id.clone()))
        .unwrap();

    // Then: Sheet 一覧・Koma 一覧・リサイズ・フォーカス・永続化が一致する
    let sheets = app.sheet_list();
    assert!(sheets[0].is_active);
    assert_eq!(sheets[1].koma_count, 1);
    assert_eq!(app.koma_list(Some(&sheet_id))[0].id, koma_id);
    assert_eq!(app.resize_koma(&koma_id, 900.0), 900.0);

    app.focus_koma(&koma_id);
    let focused = app.focused_koma();
    assert_eq!(focused.sheet_id, sheet_id);
    assert_eq!(focused.koma.unwrap().id, koma_id);

    let saved = app.load_saved_state().unwrap();
    assert_eq!(saved.current_sheet().id.as_str(), sheet_id);
    assert_eq!(saved.focused_koma().unwrap().id.as_str(), koma_id);

    // When / Then: 初期コマンド・Send+Press・Run の出力が PTY に反映される
    app.wait_for_text(Some(&koma_id), "\nFIRST-CHECK");
    app.terminal_send(&koma_id, "echo SECOND-CHECK");
    app.terminal_press(&koma_id, "Enter");
    app.wait_for_text(Some(&koma_id), "\nSECOND-CHECK");
    app.terminal_run(&koma_id, "echo THIRD-CHECK");
    app.wait_for_text(Some(&koma_id), "\nTHIRD-CHECK");

    // When / Then: OSC 2/7 で通知されたラベル・cwd が永続化され、TERM シグナルで終了できる
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let reported_cwd = app.tmp().join("terminal cwd");
        std::fs::create_dir(&reported_cwd).unwrap();
        let reported_uri =
            format!("file://localhost{}", reported_cwd.display()).replace(' ', "%20");
        app.terminal_run(
            &koma_id,
            &format!(
                "/bin/sh -c 'trap \"echo FOREGROUND\"\"-DONE; exit 0\" TERM; printf \"\\033]2;Working label\\007\\033]7;%s\\007\" \"{reported_uri}\"; printf \"%s-%s\\n\" FOREGROUND READY; sleep 30'"
            ),
        );
        app.wait_for_text(Some(&koma_id), "FOREGROUND-READY");
        app.wait_until(DEFAULT_TIMEOUT, "terminal metadata did not persist", || {
            let saved = app.load_saved_state().unwrap();
            let terminal = saved.koma_by_id(&koma_id.as_str().into()).unwrap();
            terminal.label == "Working label"
                && terminal.cwd().map(Path::new) == Some(reported_cwd.as_path())
        });
        app.terminal_kill(&koma_id, "TERM");
        app.wait_for_text(Some(&koma_id), "FOREGROUND-DONE");
    }
}

#[test]
fn ipc_focus_returns_keyboard_input_from_overlays_to_terminal() {
    // Given: フォーカスされた Terminal Koma が 1 つある
    let app = E2eApp::start("ipc-overlay-focus");
    let koma_id = app.new_terminal(TerminalNewArgs {
        run: Some("echo FOCUS-READY".into()),
        ..Default::default()
    });
    app.wait_for_text(Some(&koma_id), "\nFOCUS-READY");
    app.focus_koma(&koma_id);

    // When / Then: 各 Overlay を開いた後でも IPC の focus で Terminal へキーボード入力が戻る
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
        match overlay {
            "Sheet menu" => app.press_primary_shift(key),
            "Shortcuts" => app.press_koma_shift(key),
            "Palette" => app.press_primary(key),
            _ => app.press_koma(key),
        }
        app.tick();

        assert!(app
            .ipc(IpcCommand::Koma(KomaCommand::Focus {
                koma_id: "missing".into(),
            }))
            .is_err());
        app.type_text("input-before-focus ");

        app.focus_koma(&koma_id);
        app.tick();

        let marker = format!("FOCUS-RETURNED-{index}");
        app.type_and_enter(&format!("echo {marker}"));
        app.wait_for_text(Some(&koma_id), &format!("\n{marker}"));
    }
}

#[test]
fn terminal_zoom_and_reopen() {
    // Given: 幅 900px に設定されたフォーカス済み Terminal Koma がある
    let app = E2eApp::start("zoom-reopen");
    let koma_id = app.new_terminal_default();
    app.resize_koma(&koma_id, 900.0);
    app.focus_koma(&koma_id);
    let origin_sheet_id = app.focused_koma().sheet_id;

    // When / Then: ピンチ・キーボードでフォントサイズを変更すると PTY グリッドサイズが追従し、0 で元に戻る
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        let grid = |mark: &str| -> Vec<usize> {
            app.terminal_run(&koma_id, &format!("printf '%s%s ' GRID- {mark}; stty size"));
            let prefix = format!("GRID-{mark} ");
            let mut parsed = Vec::new();
            app.wait_until(
                DEFAULT_TIMEOUT,
                &format!("stty size output for {mark}"),
                || {
                    let text = app.terminal_text(Some(&koma_id), Some(100));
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
            app.wait_until(DEFAULT_TIMEOUT, label, || {
                attempt += 1;
                let size = grid(&format!("{label}-{attempt}"));
                let matched = pred(&size);
                last = size;
                matched
            });
            last
        };

        let base = grid("BASE");
        assert_eq!(base.len(), 2);

        // ピンチ中にポインタが端末外へ出ても同じ端末のズームが継続する
        app.pinch_once(450.0, 1270.0, 300.0, 1.5);
        let large = wait_grid("LARGE", &|g| g[0] < base[0] && g[1] < base[1]);
        assert!(
            large[0] < base[0] && large[1] < base[1],
            "{large:?} vs {base:?}"
        );

        app.pinch_once(450.0, 450.0, 300.0, 2.0 / 3.0);
        assert_eq!(wait_grid("SHRUNK", &|g| g == base.as_slice()), base);

        app.press_primary(KeyCode::Minus);
        let small = wait_grid("KEYBOARD", &|g| g[0] > base[0] && g[1] > base[1]);
        assert!(
            small[0] > base[0] && small[1] > base[1],
            "{small:?} vs {base:?}"
        );

        app.press_primary(KeyCode::Key0);
        assert_eq!(wait_grid("DEFAULT", &|g| g == base.as_slice()), base);
    }

    // When: 2 枚目の Sheet を作った状態で Koma を閉じ、Sheet 2 に移ってから Ctrl+, u で復元する
    app.new_sheet("Other", false);
    app.close_koma(&koma_id);
    assert!(!app.koma_exists(&koma_id));
    app.focus_sheet(2);

    let assert_reopen = || {
        app.press_koma(KeyCode::KeyU);
        app.wait_until(
            DEFAULT_TIMEOUT,
            "u did not reopen and focus the closed Koma",
            || {
                let focused = app.focused_koma();
                if focused.koma.as_ref().is_some_and(|koma| koma.id == koma_id) {
                    assert_eq!(focused.sheet_id, origin_sheet_id);
                    let saved = app.load_saved_state().unwrap();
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

    // Then: 元の Sheet と固定幅 900px が復元される
    assert_reopen();

    // When: KomaMode を抜けてシェルを `exit` で終了させてから再度 Ctrl+, u で復元する
    app.press_key(KeyCode::Escape);
    app.terminal_send(&koma_id, "exit");
    app.terminal_press(&koma_id, "Enter");
    app.wait_until(
        DEFAULT_TIMEOUT,
        "exited terminal Koma was not removed",
        || !app.koma_exists(&koma_id),
    );

    // Then: 自然終了した端末も reopen スタックから復元できる
    assert_reopen();
}
