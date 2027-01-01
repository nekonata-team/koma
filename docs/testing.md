# テスト方針

テストを追加・変更するときは、守る契約に応じて層を使い分ける。コマンドの詳細は [just/test.just](../just/test.just) と [justfile](../justfile) を参照。

| 層 | 場所 | 守る契約 | 実行 |
| :--- | :--- | :--- | :--- |
| **Unit** | 各クレートの `#[test]` | 個別関数・パーサ・境界値 | `just test::unit` |
| **Property** | `koma-core/tests/workspace_proptest.rs` | 任意操作列に対する状態機械の不変条件 | `just test::core` |
| **CLI 統合** | `koma-cli/tests/` | IPC・Workspace 解決・MCP 境界 | `just test::rust` |
| **Desktop 機能・境界** | `apps/desktop/src/**/*.test.ts` | 機能ごとの動作・N-API 契約・IPC 検証 | `just test::desktop` / `just test::feature <name>` |
| **Desktop 統合・Smoke** | `apps/desktop/test/integration/`、`apps/desktop/test/smoke/` | CLI・MCP 連携・Sandbox 隔離・Chromium と非表示ビューの結合 | `just test::desktop` / `just test::smoke` |
| **Desktop 前面入力** | `apps/desktop/test/integration/electron-web-permissions-runner.ts` | フォーカスされたページで、信頼済みのキーから Vimium が動くこと | `just test::desktop-gui`（前面ウィンドウを使う） |

## 変更後の検証

変更が複数の層にまたがる場合は、該当する検証を組み合わせる。

- Rust の内部ロジックは `just test::unit`、Workspace の状態遷移は `just test::core` で検証する。
- CLI・IPC・MCP は `just test::rust` で検証する。このコマンドは上記の Rust テストも含む。
- Electron、N-API、または Electron と CLI の連携を変更したら `just test::desktop` も実行する。
- 実ウィンドウでの端末描画、WebView の分離、Overview の操作に影響する変更では `just test::smoke` を追加する。前面入力の検証には `just test::desktop-gui` を使う。

機能を絞るなら、`just test::feature terminal` のように `src/features/` 直下のディレクトリ名を渡す。
Web など一部の機能は Node.js から `koma.node` を呼ぶため、このレシピは N-API もビルドする。
端末のテストだけなら、`apps/desktop/` で `vp run build:ts` の後に `node --test dist/src/features/terminal` でも実行できる。

`just test::desktop` は `src/` と `test/` の `*.test.ts` をビルドして再帰的に実行する。
新しいテストは[配置方針](../ARCHITECTURE.md#desktop-テストの配置)に従い、実行対象を個別に列挙しない。

`just ci` は全体の静的検査に成功した後、`just test::all` を実行する。
macOS・Linux・Windows のいずれでも、Rust 全テスト、Desktop テスト、Smoke を同じ順序で実行する。
前面入力のテストは手動で実行する。

Smoke では [Node.js のテストプログラム](../apps/desktop/test/smoke/pty-fixture.ts) を実際の PTY で起動し、UTF-8 出力、描画、入力、Sheet 切り替え後のフォーカスを検証する。
Windows の ConPTY は Kitty 画像の制御シーケンスをそのまま転送しないため、PTY 経由の画像バイト列の検証だけを省く。
VT に直接画像を送る Rust のテストと、画像の型を検証する Desktop テストは Windows でも実行する。

## どの層に置くか

- 純粋ロジックや境界値は **Unit** に置く。N-API 関数が呼ぶ Rust の変換や入力処理も、Node.js を必要としないモジュールでテストする。N-API の読み込みや JS との値の受け渡しは **Desktop 境界** で検証する。
- 状態遷移の組み合わせ漏れは **Property** に置く。`WorkspaceState` の操作や遷移を変えたら、`workspace_proptest.rs` の `Op` と不変条件も更新する。
- IPC・DOM・Profile の結合テストは非表示で実行する。前面ウィンドウは、OS の入力フォーカスや実画面の合成が契約に含まれるケースだけで使う。
