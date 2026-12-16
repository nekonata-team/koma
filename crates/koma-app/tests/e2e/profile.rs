use koma_core::model::WorkspaceState;
use koma_ipc::protocol::{IpcCommand, IpcPayload, WorkspaceCommand};
use makepad_studio_protocol::StudioToApp;

use crate::harness::{E2eApp, DEFAULT_TIMEOUT};
use crate::support::write_test_ghostty_config;

#[test]
fn legacy_state_is_isolated_from_default_profile_and_profile_ipc_works() {
    // Given: ルート直下に 2 Sheet を持つレガシー状態が存在する状態でデフォルト Profile を起動する
    let app = E2eApp::start_with("startup-profile", |tmp| {
        let mut legacy = WorkspaceState::new();
        legacy.add_sheet(false);
        koma_app::data::persistence::save(tmp, &legacy).unwrap();
        write_test_ghostty_config(tmp);
    });

    // Then: profiles/default には新規の 1 Sheet 状態が保存され、レガシー状態は破壊されない
    let saved = app.load_saved_state().unwrap();
    assert_eq!(saved.profile_id().unwrap().as_str(), "default");
    assert_eq!(saved.sheets().len(), 1);
    assert_eq!(
        koma_app::data::persistence::load(app.tmp())
            .unwrap()
            .unwrap()
            .sheets()
            .len(),
        2
    );

    // Then: Profile IPC で default のみ列挙され、未起動の Profile への activate は失敗する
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

    // When / Then: 大文字・空白混じりの " DEFAULT " を開いても現在の Workspace に解決される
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
    assert!(app.overview()[0].komas.is_empty());
}

#[test]
fn profile_restores_saved_sheet() {
    // Given: "Saved Sheet" という名前の Sheet がデフォルト Profile に保存されている
    let app = E2eApp::start_with("profile-restore", |tmp| {
        let mut state = WorkspaceState::new();
        let sheet = state.current_sheet().id.clone();
        state.rename_sheet(&sheet, "Saved Sheet").unwrap();
        koma_app::data::persistence::save(&tmp.join("profiles/default"), &state).unwrap();
    });

    // Then: 起動後の Overview に保存済みの Sheet 名が復元される
    assert_eq!(app.overview()[0].label, "Saved Sheet");
}

#[test]
fn private_workspace_discards_state_on_shutdown() {
    // Given: --private で起動した Private Workspace とそのブラウザディレクトリが存在する
    let app = E2eApp::start_configured("private-shutdown", |tmp, cmd| {
        cmd.arg("--private")
            .env("TMPDIR", tmp)
            .env("TMP", tmp)
            .env("TEMP", tmp);
    });
    let endpoint = app.inspect();
    assert!(endpoint.is_private);
    let pid = endpoint
        .id
        .strip_prefix("private-")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    let browser_dir = app.tmp().join(format!("koma-private-cef-{pid}"));
    std::fs::create_dir_all(&browser_dir).unwrap();

    // When: 一時 Sheet を作成してからアプリを終了する
    app.new_sheet("Temporary", true);
    app.send_batch(vec![StudioToApp::Kill]);

    // Then: ブラウザディレクトリは削除され、永続 profiles ディレクトリも作られない
    app.wait_until(
        DEFAULT_TIMEOUT,
        "Private Workspace did not remove its browser directory on shutdown",
        || !browser_dir.exists(),
    );
    assert!(!app.tmp().join("profiles").exists());
}
