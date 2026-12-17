#[cfg(target_os = "macos")]
use koma_core::model::{FixedWidth, KomaSizing, KomaWidth};
#[cfg(target_os = "macos")]
use koma_ipc::protocol::{KomaPlacement, TerminalNewArgs};
use makepad_studio_protocol::KeyCode;
#[cfg(target_os = "macos")]
use makepad_studio_protocol::{RemoteMouseDown, RemoteMouseMove, RemoteMouseUp, StudioToApp};

use crate::harness::{E2eApp, DEFAULT_TIMEOUT};

#[test]
#[cfg(target_os = "macos")]
fn sheet_scroll_preserves_focus_and_drag_indices() {
    // Given: 幅 700px の Terminal Koma を 4 つ並べ、先頭 Koma にフォーカスがある
    let app = E2eApp::start("sheet-scroll-drag");
    let ids: Vec<_> = (0..4)
        .map(|index| {
            app.new_terminal(TerminalNewArgs {
                placement: Some(KomaPlacement::EndOf("sheet-1".into())),
                width: Some(700.0),
                run: Some("echo SHEET-READY".into()),
                focus: index == 0,
                ..Default::default()
            })
        })
        .collect();
    app.wait_for_text(Some(&ids[0]), "\nSHEET-READY");

    // When: 右端まで横スクロールしてからテキストを入力する
    app.scroll(320.0, 300.0, 4000.0, 0.0);
    app.type_text("FOCUS-AFTER-SCROLL");

    // Then: フォーカスは先頭 Koma のまま維持され、入力が届く
    app.wait_for_text(Some(&ids[0]), "FOCUS-AFTER-SCROLL");

    // When: 右端に表示されている 4 番目の Koma のヘッダを 3 番目の前へドラッグする
    let y = 18.0;
    let t = app.next_time(0.3);
    app.send_batch(vec![
        StudioToApp::MouseDown(RemoteMouseDown {
            time: t,
            button_raw_bits: 1,
            x: 1000.0,
            y,
            ..Default::default()
        }),
        StudioToApp::MouseMove(RemoteMouseMove {
            time: t + 0.1,
            x: 120.0,
            y,
            ..Default::default()
        }),
        StudioToApp::MouseUp(RemoteMouseUp {
            time: t + 0.2,
            button_raw_bits: 1,
            x: 120.0,
            y,
            ..Default::default()
        }),
        StudioToApp::Tick,
    ]);

    // Then: Koma の並び順が [0, 1, 3, 2] に更新される
    app.wait_until(DEFAULT_TIMEOUT, "drag did not reorder komas", || {
        app.koma_list(None)
            .iter()
            .map(|k| &k.id)
            .eq([&ids[0], &ids[1], &ids[3], &ids[2]])
    });
}

#[test]
#[cfg(target_os = "macos")]
fn dragging_koma_right_edge_saves_width() {
    // Given: 幅 700px の Terminal Koma が 1 つある
    let app = E2eApp::start("koma-resize");
    let width = 700.0;
    let koma_id = app.new_terminal(TerminalNewArgs {
        width: Some(width),
        ..Default::default()
    });

    // When: Koma の右端ハンドルを右へ 150px ドラッグする
    let x = width + koma_app::data::config::Config::default().koma_gap;
    let y = 200.0;
    let t = app.next_time(0.3);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseDown(RemoteMouseDown {
        time: t,
        button_raw_bits: 1,
        x,
        y,
        ..Default::default()
    })]);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseMove(RemoteMouseMove {
        time: t + 0.1,
        x: x + 100.0,
        y,
        ..Default::default()
    })]);
    app.tick();
    app.send_batch(vec![StudioToApp::MouseUp(RemoteMouseUp {
        time: t + 0.2,
        button_raw_bits: 1,
        x: x + 150.0,
        y,
        ..Default::default()
    })]);
    app.tick();

    // Then: 新しい固定幅 (850px) が永続状態に保存される
    app.wait_until(DEFAULT_TIMEOUT, "drag did not save the new width", || {
        app.load_saved_state().and_then(|state| {
            state
                .koma_by_id(&koma_id.as_str().into())
                .map(|koma| koma.sizing)
        }) == Some(KomaSizing::Normal(KomaWidth::Fixed(
            FixedWidth::new(width + 150.0).unwrap(),
        )))
    });
}

#[test]
fn overview_mode_navigation_zoom_and_exit() {
    // Given: Sheet 1 に 2 つ、Sheet 2 に 1 つの Terminal Koma があり、Sheet 2 の Koma にフォーカスがある
    let app = E2eApp::start("overview-mode");
    let term_a = app.new_terminal_default();
    let term_b = app.new_terminal_default();
    app.new_sheet("Second", true);
    let term_c = app.new_terminal_default();
    assert_eq!(app.focused_koma_id(), term_c);

    // When: Overview に入り、文字入力・Sheet/Koma 移動 (k, h)・ズーム (-, =, 0) を行う
    app.press_primary_shift(KeyCode::KeyO);
    app.tick();
    app.type_text("OVERVIEW_LEAK");

    app.press_key(KeyCode::KeyK);
    app.wait_until(
        DEFAULT_TIMEOUT,
        "k in Overview did not switch back to sheet 0",
        || app.focused_koma_id() == term_b,
    );
    app.press_key(KeyCode::KeyH);
    app.wait_until(
        DEFAULT_TIMEOUT,
        "h in Overview did not focus previous Koma",
        || app.focused_koma_id() == term_a,
    );

    app.press_key(KeyCode::Minus);
    app.press_key(KeyCode::Equals);
    app.press_key(KeyCode::Key0);
    app.tick();

    // When: Enter で Overview を終了し、復帰アニメーション完了前からコマンドを入力する
    app.press_key(KeyCode::ReturnKey);
    app.type_and_enter("echo OVERVIEW_EXITED");

    // Then: 選択した term_a にコマンドが届き、Overview 中の入力は term_c に漏れていない
    app.wait_for_text(Some(&term_a), "\nOVERVIEW_EXITED");
    let leaked = app.terminal_text(Some(&term_c), None);
    assert!(
        !leaked.contains("OVERVIEW_LEAK"),
        "unexpected leak: {leaked}"
    );
}
