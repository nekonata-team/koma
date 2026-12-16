# テスト方針

テストを追加・変更するときは、守る契約に応じて 4 層を使い分ける。コマンドの詳細は [just/test.just](../just/test.just) を参照。

| 層 | 場所 | 守る契約 | 実行 |
| :--- | :--- | :--- | :--- |
| **Unit** | 各クレートの `#[test]` | 個別関数・パーサ・境界値 | `just test::unit` |
| **Property** | `koma-core/tests/workspace_proptest.rs` | 任意操作列に対する状態機械の不変条件 | `just test::core` |
| **Headless E2E** | `koma-app/tests/e2e/`、`koma-cli/tests/` | IPC・Terminal・起動など境界を跨ぐ結合 | `just test::e2e` |
| **Web / CEF E2E** | `koma-app/tests/e2e/web.rs`（`#[ignore]`、要 `just setup`） | CEF を伴う実ブラウザ操作 | `just test::e2e-web` |

## どの層に置くか

- 純粋ロジックや境界値は **Unit** に置く。
- 状態遷移の組み合わせ漏れは **Property** に置く。`WorkspaceState` の操作や遷移を変えたら、`workspace_proptest.rs` の `Op` と不変条件も更新する。
- 性能計測は [ベンチマーク一覧](benchmarks.md) に置く。

## E2E を追加する基準

**E2E に置くもの**

- 実プロセス境界を跨ぐ契約（アプリ起動・Profile 分離・UDS IPC・PTY・CEF/Browser Host）。
- Makepad のイベント配送・フォーカス・IME・座標系が絡む不具合の再発防止。
- ユーザー主要導線のスモーク（起動 → 作成 → 入力 → 保存/復元 → 終了）。

**E2E に置かないもの**

- 状態遷移・レイアウト計算・パーサ・設定読み込みの細かいバリエーション（Unit / Property に置く）。
- すでに E2E で配線確認済みの機能に対する細かなエッジケース。

## E2E の構成と書き方

- `koma-app/tests/e2e/main.rs` を単一の統合テストバイナリとし、機能領域ごとのモジュール（`profile.rs`, `sheet.rs`, `terminal.rs`, `palette.rs`, `ime.rs`, `web.rs`）に分割する。`tests/*.rs` に別ファイルを作るとバイナリリンクが増えるため避ける。
- 共通の起動・仮想クロック・入力・型付き IPC・HTTP テストサーバーは `e2e/harness.rs` に集約する。
- `-j 1` 直列実行を前提に、**関連する 1 ストーリー = 1 テスト**を基本とする。無関係な機能を起動コスト節約のために 1 テストへ詰め込まない。
- 各テストは `// Given` / `// When` / `// Then` の流れとドメイン語彙のヘルパーで、仕様として読める形に書く。
