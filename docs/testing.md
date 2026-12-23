# テスト方針

テストを追加・変更するときは、守る契約に応じて層を使い分ける。コマンドの詳細は [just/test.just](../just/test.just) と [justfile](../justfile) を参照。

| 層 | 場所 | 守る契約 | 実行 |
| :--- | :--- | :--- | :--- |
| **Unit** | 各クレートの `#[test]` | 個別関数・パーサ・境界値 | `just test::unit` |
| **Property** | `koma-core/tests/workspace_proptest.rs` | 任意操作列に対する状態機械の不変条件 | `just test::core` |
| **CLI 統合** | `koma-cli/tests/` | IPC・Workspace 解決・MCP 境界 | `just test::all` |
| **Desktop 境界・Smoke** | `apps/desktop/test/`、`apps/desktop/src/app/main.ts --smoke` | N-API 契約・IPC・Sandbox 隔離・Chromium と非表示ビューの結合 | `just desktop::check` / `just test::desktop` / `just test::smoke` |
| **Desktop 前面入力** | `apps/desktop/test/electron-web-permissions-runner.ts` | フォーカスされたページで、信頼済みのキーから Vimium が動くこと | `just test::desktop-gui`（前面ウィンドウを使う） |

## どの層に置くか

- 純粋ロジックや境界値は **Unit** に置く。
- 状態遷移の組み合わせ漏れは **Property** に置く。`WorkspaceState` の操作や遷移を変えたら、`workspace_proptest.rs` の `Op` と不変条件も更新する。
- IPC・DOM・Profile の結合テストは非表示で実行する。前面ウィンドウは、OS の入力フォーカスや実画面の合成が契約に含まれるケースだけで使う。
- 性能計測は [ベンチマーク](benchmarks.md) を参照。
