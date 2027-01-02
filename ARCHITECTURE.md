# Koma のアーキテクチャ

用語は [GLOSSARY.md](GLOSSARY.md)、設計判断は [ADR](docs/adr/)、テスト方針は [テスト方針](docs/testing.md)、ソースからの起動手順は [開発環境](docs/development.md) を参照。

## 全体構成と依存境界

[ルートの Cargo.toml](Cargo.toml) が Rust ワークスペースを定義し、Electron アプリは [apps/desktop](apps/desktop/) に分離している。`xtask` は `icns` 生成と設定同期検査の補助ツール。

```mermaid
flowchart TD
    Electron["apps/desktop<br/>(Electron Main / Preload / Renderer)"] --> Desktop["koma-desktop (cdylib)<br/>Desktop アダプター"]
    Desktop --> App["koma-app (lib)<br/>アプリケーション層・data・runtime"]
    App --> Core["koma-core (lib)<br/>Workspace の状態と操作"]
    App --> IPC["koma-ipc (lib)<br/>通信形式とクライアント通信"]
    Desktop --> Core
    Desktop --> Term["koma-terminal (lib)<br/>libghostty-vt + lipan-pty"]
    Desktop -. dev .-> IPC
    CLI["koma-cli (bin: koma)<br/>CLI / MCP"] --> IPC
```

- [koma-core](crates/koma-core/) は本番コードで外部クレートに依存しない。Sheet の一覧・選択位置・ID の採番値は Core の操作か検証付きの復元を通じて設定する。
- [koma-cli](crates/koma-cli/) と [koma-ipc](crates/koma-ipc/) は `serde` / `serde_json` を使い、GUI・N-API に依存しない。`koma-ipc` は通信形式とクライアント通信に加え、共通の [`WebDOM.js`](crates/koma-ipc/assets/WebDOM.js) と [`workspaces`](crates/koma-ipc/src/workspaces.rs) のパス解決も持つ。
- [koma-terminal](crates/koma-terminal/) は UI 非依存の端末セッション（`libghostty-vt` + `lipan-pty`）と描画スナップショット出力を担う。
- [koma-app](crates/koma-app/) は GUI・CLI・MCP が共有するライブラリ層。状態操作・永続化・設定（[`data`](crates/koma-app/src/data/)）、IPC サーバー・ファイルロック（[`runtime`](crates/koma-app/src/runtime/)）、ヘッダ整形（[`koma_header.rs`](crates/koma-app/src/koma_header.rs)）を持つ。
- [koma-desktop](crates/koma-desktop/) は Electron と `koma-app` をつなぐ Desktop アダプター。[Ghostty 設定](crates/koma-desktop/src/ghostty_config.rs)の読み込みと端末エンジンの統合も担当する。[N-API の関数](crates/koma-desktop/src/napi/) は引数と戻り値の受け渡しに絞り、型変換や Desktop 固有の処理は Electron なしでテストできる Rust モジュールに置く。

### Rust の依存境界

- `just deny` は `cargo-deny` で推移的依存を含めて検査する。Core・IPC・CLI は許可リスト、App・Terminal・Desktop は禁止リストを使う。Core の開発依存は対象外とする。
- クレートを追加するときは `checks/deny-*.toml` に依存規則を定義し、[justfile](justfile) の `deny` に検査を追加する。App に PTY や VT を持ち込まない理由は [ADR 0018](docs/adr/0018-rust-dependency-boundaries.md) を参照。
- App 内では `profile` と `workspace` がユースケースを組み立てる。`data` と `runtime` は上位の両モジュールにも互いにも依存しない。`input` はこれら4モジュールに依存しない。[ast-grep](checks/rules/app-layer-boundary.yml) は参照の構文を検査し、型や別名の解決は行わない。

## Rust と Electron の責務

GUI・CLI・MCP のどこから操作しても同じ結果になる規則は Rust に置く。
画面上の一時的な状態と、実際のウィンドウや Web ページを見ないと判断できない処理は Electron が持つ。

| 対象 | Rust | Electron |
| --- | --- | --- |
| Workspace | Sheet・Koma の配置、フォーカス、Drawer、保存・復元 | 表示領域の計測、ビューの配置とフォーカスの反映、アニメーション |
| Notification・Status | 既読状態、優先順位、発生元の存在確認とフォーカス | 一覧の選択行、スクロール、キー操作 |
| Profile・設定 | Profile の検証と排他制御、設定の読み込み、Koma ごとの上書き値 | 起動引数の解析、現在の URL に応じた Vimium の適用 |
| Web | Koma API の有効化要求の検証、Workspace に保存する URL と設定 | 実行中のフレーム・遷移先の検証、サイト権限の判定と保存 |
| Terminal | PTY、端末状態、描画用スナップショット | 入力イベントの取得、Canvas への描画 |

### 状態の所有と保存

[Session](crates/koma-app/src/profile.rs) は、同じ Profile で復元する情報を [ProfileState](crates/koma-core/src/model.rs) にまとめる。
作業空間の配置は `WorkspaceState` が管理し、最近の入力と個人プリセットは配置から独立して持つ。
閉じた Koma や破棄した Drawer Item の履歴は、復元時に ID が衝突しないように `WorkspaceState` に残すが、[保存対象](crates/koma-app/src/data/persistence.rs) には含めない。
Private では最近の入力を記録せず、作業状態も保存しない。

入力モード、Notification、Status は `Session` が `ProfileState` とは別に持つ。
たとえば通知を開く操作は、通知の既読化と通常の Koma 選択を組み合わせる。
選択が変わったときだけ、その変更を保存する。
Koma を閉じたときは、その Koma の Status を消すが、通知は残す。

[IPC の処理](crates/koma-app/src/profile/ipc_dispatch.rs)では画面更新と保存を別々に扱う。
GUI と IPC で共通の操作は `WorkspaceOutcome` で変更内容を返す。
GUI は変更をその場で保存し、IPC は同じバッチに複数の編集があってもまとめて一度だけ保存する。
通知や入力モードだけが変わったときも、保存せずに Desktop に画面更新を伝える。

### 操作を追加するとき

- `koma-core` に状態とその変更規則を置く。たとえば一覧から発生元に移動するときは、表示順が変わっても別の項目を選ばないよう、Notification ID または Koma ID を渡す。
- GUI と IPC で共通の配置操作は `koma-app` の [Workspace 操作](crates/koma-app/src/workspace.rs) に置く。複数の機能にまたがる操作は `Session` で組み合わせる。Electron の DTO や N-API には依存しない。
- `koma-desktop` の [DesktopSession](crates/koma-desktop/src/desktop_session.rs) は `Session` を所有し、Desktop コマンドをアプリケーションの操作に変換する。Electron の `userData`、Web のパーティション、OS のテーマに依存する設定の反映もここで扱う。
- Electron と受け渡すオブジェクトは [desktop_types.rs](crates/koma-desktop/src/desktop_types.rs) と [terminal_types.rs](crates/koma-desktop/src/terminal_types.rs) に定義し、同じ Rust 型を `serde` で変換し、`ts-rs` で TypeScript に出力する。状態からの変換は [desktop_snapshot.rs](crates/koma-desktop/src/desktop_snapshot.rs) と [terminal_frame.rs](crates/koma-desktop/src/terminal_frame.rs) に置く。Electron が使わない設定や一覧はスナップショットに含めない。型生成は [DTO 定義だけを読み込むプログラム](crates/koma-desktop/examples/export-ts-types.rs) で行い、N-API をリンクしない。
- 入力時と実行時の検証は区別する。たとえば Rust が Koma API の有効化を許可した後でも、ページは遷移しうる。Electron は呼び出し時のフレームと URL を検証する。

## Electron デスクトップ

`apps/desktop/src` は Feature-First 構成を採用している。

- **アプリケーション統合（`apps/desktop/src/app`）**: [main.ts](apps/desktop/src/app/main.ts) は起動・機能の接続・終了を担う。機能をまたぐ処理は [コマンド実行](apps/desktop/src/app/execute-command.main.ts) や [IPC の接続](apps/desktop/src/app/desktop-ipc.main.ts) に分ける。Renderer の起動点は `strip.tsx`・`overlay.tsx`・`pie-menu.tsx`。Vite+（`vp build` / `vp pack`）で Preload と 3 つの Renderer（`strip.html`・`overlay.html`・`pie-menu.html`）を個別にバンドルする。
- **横断基盤（`apps/desktop/src/platform`）**: `crates/koma-desktop` から自動生成する N-API 型（`generated/native.ts`）、コマンド契約（`commands.shared.ts`）、型付き IPC マップと信頼送信元検証（`ipc.ts`・`ipc-handler.ts`）、N-API ローダ（`native.ts`）、パス解決（`paths.ts`）、ウィンドウ生成（`window.ts`）。
- **Preload（`apps/desktop/src/preload`）**: ローカル UI だけに型付き IPC API を公開する。外部 Web コンテンツ用 `WebContentsView` では `sandbox` / `contextIsolation` を有効にし、特権 IPC を公開しない。
- **機能モジュール（`apps/desktop/src/features`）**: `workspace`（`WorkspaceReconciler`・`host-actions`・ショートカット・入力ルータ）、`sheet`（`SheetStack`・`SheetStrip`・`SheetOverlay`・共通レイアウト計算）、`web`（`WebKomaRegistry` による単一所有・ナビゲーション・Bridge・権限）、`terminal`（`TerminalManager`・Canvas 2D 描画）、`overview`（撮影調整・カメラ/アニメーション）、`palette`・`pie-menu`・`overlays`（Preact UI）、`profile`（Profile 起動・CLI/MCP ランタイム）。
- **状態同期**: UI と CLI の操作は同じ `Session` に反映する。`WorkspaceReconciler` は `DesktopSession` が返すスナップショットからビュー配置とフォーカスを同期する。

### Desktop のコードを追加するとき

- 依存方向は `app → features → platform → shared` とする。途中の層は飛ばせる。`shared/` は ID や値の検証など、Electron や個別の機能を知らなくてよい定義に限る。
- 機能固有の状態は生成から後始末まで同じ Feature に置く。たとえば認証と画面共有の要求、応答元の検証、ウィンドウ終了時のキャンセルは [Web](apps/desktop/src/features/web/source-prompts.main.ts) が持つ。
- Feature 同士は直接参照できる。上位層の処理が必要な場合は、その処理だけをコールバックで受け取り、`app/` で接続する（[ADR 0017](docs/adr/0017-desktop-dependency-boundaries.md)）。
- `just architecture` は [ast-grep](checks/rules/desktop-boundary.yml) で各層から上位層への相対パスを検査する。型の import、再エクスポート、文字列リテラルの動的 import と require も対象にする。モジュール解決や循環依存の検出は行わない。

### Desktop テストの配置

機能の振る舞いを検証する `*.test.ts` は、その責務を持つ実装の隣に置く。
たとえば Web と Terminal の Pie Menu は、どちらも `features/pie-menu/` で検証する。
複数の機能で共有する IPC の検証は `platform/` に置く。

実際に Electron や CLI を起動してプロセス間の連携を検証するテストは `test/integration/` に置く。
起動時の `--smoke` で実行する検証は `test/smoke/`、複数のテストで使う補助コードは `test/helpers/` に置く。
配布時は `dist/test/` と `dist/src/` 内の `*.test.js` を除外する。

### Sheet の描画

[SheetStack](apps/desktop/src/features/sheet/sheet-stack.main.ts) は表示中と移動元の2つの描画領域を再利用する。各領域はヘッダと端末を描くローカルの `WebContentsView` と、外部 Web を表示する各 `WebContentsView` を同じ親 `View` にまとめる。縦横の移動では Main が親の座標を変える。

Main と Renderer は[共通のレイアウト計算](apps/desktop/src/features/sheet/layout.shared.ts)を使う。Main は横移動の座標と表示対象を管理し、Renderer は Sheet の DOM を Preact で描画する。Palette などを開くと、透明なオーバーレイを前面に移す。背後の Web と端末は表示を継続する。Overview は表示中の Web と端末を撮影して静止画で拡縮する。

## 実行時のプロセス境界

```mermaid
flowchart LR
    CLI["koma CLI / MCP"] <-->|"JSON IPC"| Main["Electron Main + koma-desktop"]
    Main <-->|"WebContentsView"| Web["Chromium レンダラー"]
    Main <-->|"PTY（疑似端末）"| Shell["シェルまたはコマンド"]
```

- **Profile**: 永続 Profile ごとに個別の Electron Main プロセスを持ち、`userData`・`KOMA_STATE_DIR`・IPC ソケットを分離する。ロックで二重起動を防ぎ、起動済みの Profile には IPC 経由で前面表示を依頼する。
- **CLI**: [IPC クライアント](crates/koma-ipc/src/transport.rs) がリクエストを送り、アプリ側の [IPC サーバー](crates/koma-app/src/runtime/ipc_server.rs) が受け取る。
- **MCP**: `koma mcp --http` がループバックで Streamable HTTP を受け付け、CLI と同じ IPC クライアントを使う。[MCP のツール定義](crates/koma-cli/src/mcp.rs) から、起動オプションに応じて公開するツールの一覧と入力スキーマを生成する。
