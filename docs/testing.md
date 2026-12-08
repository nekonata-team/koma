# テスト方針

テストを追加・変更するときは、守る契約に応じて 4 層を使い分ける。コマンドの詳細は [just/test.just](../just/test.just) を参照。

| 層 | 場所 | 守る契約 | 実行 |
| :--- | :--- | :--- | :--- |
| **Unit** | 各クレートの `#[test]` | 個別関数・パーサ・境界値 | `just test::unit` |
| **Property** | `koma-core/tests/workspace_proptest.rs` | 任意操作列に対する状態機械の不変条件 | `just test::core` |
| **Headless E2E** | `koma-app/tests/e2e_stdin_loop.rs`、`koma-cli/tests/` | IPC・Terminal・起動など境界を跨ぐ結合 | `just test::e2e` |
| **Web / CEF E2E** | `e2e_stdin_loop.rs`（`#[ignore]`、要 `just setup`） | CEF を伴う実ブラウザ操作 | `just test::e2e-web` |

## 判断基準

- 純粋ロジックや境界値は **Unit** に置く。
- 状態遷移の組み合わせ漏れは **Property** に置く。`WorkspaceState` の操作や遷移を変えたら、`workspace_proptest.rs` の `Op` と不変条件も更新する。
- プロセス境界・PTY・ウィンドウ起動を跨ぐ結合を **E2E** に置く。
- 性能計測は [ベンチマーク一覧](benchmarks.md) に置く。
