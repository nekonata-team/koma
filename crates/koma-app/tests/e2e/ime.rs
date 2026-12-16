use makepad_studio_protocol::KeyCode;

use crate::harness::{E2eApp, DEFAULT_TIMEOUT};

#[test]
fn ime_stays_active_across_focus_changes() {
    // Given: 横並びの Terminal Koma を 2 つ作成し、右側にフォーカスがある状態
    let app = E2eApp::start("ime-focus");

    app.press_primary_shift(KeyCode::KeyT);
    app.wait_until(DEFAULT_TIMEOUT, "first terminal did not appear", || {
        app.overview()[0].komas.len() == 1
    });
    app.press_primary_shift(KeyCode::KeyT);
    app.wait_until(DEFAULT_TIMEOUT, "second terminal did not appear", || {
        app.overview()[0].komas.len() == 2
    });

    let sheets = app.overview();
    let first_id = sheets[0].komas[0].id.clone();
    let second_id = sheets[0].komas[1].id.clone();
    assert_eq!(app.focused_koma_id(), second_id);

    app.wait_until(
        DEFAULT_TIMEOUT,
        "IME did not become visible on focused terminal",
        || app.ime_visible() == Some(true),
    );

    // When: Command Palette を開いて Escape で閉じ、Terminal にフォーカスを戻す
    app.press_primary(KeyCode::KeyT);
    app.ticks(2);
    app.press_key(KeyCode::Escape);
    app.ticks(2);

    // Then: フォーカスと IME 有効状態が維持される
    assert_eq!(app.focused_koma_id(), second_id);
    assert_eq!(
        app.ime_visible(),
        Some(true),
        "IME should stay active after returning from Command Palette TextInput"
    );

    // When: 左側の Terminal をクリックしてウィジェットツリー逆順にフォーカスを移す
    app.click(150.0, 300.0);

    // Then: 左側の Terminal にフォーカスが移り、IME も有効のまま維持される
    app.wait_until(
        DEFAULT_TIMEOUT,
        "click did not move focus to the first terminal",
        || app.focused_koma_id() == first_id,
    );
    app.tick();
    assert_eq!(
        app.ime_visible(),
        Some(true),
        "IME should stay active after moving focus to another terminal"
    );
}
