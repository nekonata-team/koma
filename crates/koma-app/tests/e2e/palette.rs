use makepad_studio_protocol::KeyCode;

use crate::harness::{E2eApp, DEFAULT_TIMEOUT};

#[test]
fn palette_creates_sheet_with_optional_name() {
    // Given: 初期状態の Workspace
    let app = E2eApp::start_bare("new-sheet");

    let open_new_sheet_prompt = || {
        app.press_primary(KeyCode::KeyT);
        app.ticks(2);
        app.type_and_enter("> new sheet");
        app.ticks(2);
    };
    let wait_for_active_sheet = |count: usize, label: &str| {
        app.wait_until(DEFAULT_TIMEOUT, label, || {
            let sheets = app.overview();
            sheets.len() == count
                && sheets
                    .last()
                    .is_some_and(|sheet| sheet.is_active && sheet.label == label)
        });
    };

    // When: "> new sheet" の入力プロンプトを Escape でキャンセルする
    open_new_sheet_prompt();
    app.press_key(KeyCode::Escape);

    // When: 再度開いて "調査メモ" と入力して確定する
    open_new_sheet_prompt();
    app.type_and_enter("調査メモ");

    // Then: "調査メモ" がアクティブな 2 枚目の Sheet になる
    wait_for_active_sheet(2, "調査メモ");

    // When: 名前を空のまま Enter で確定する
    open_new_sheet_prompt();
    app.press_key(KeyCode::ReturnKey);

    // Then: 既定名 "Sheet 3" がアクティブな 3 枚目の Sheet になる
    wait_for_active_sheet(3, "Sheet 3");
}
