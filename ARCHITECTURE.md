# Koma のアーキテクチャ

用語は [GLOSSARY.md](GLOSSARY.md)、設計判断は [ADR](docs/adr/)、テスト方針は [テスト方針](docs/testing.md)、ソースからの起動手順は [開発環境](docs/development.md) を参照。

## 全体構成と依存境界

[ルートの Cargo.toml](Cargo.toml) が Rust ワークスペースを定義し、Electron アプリは [apps/desktop](apps/desktop/) に分離している。`xtask` は `icns` 生成と設定同期検査の補助ツール。

```mermaid
flowchart TD
    Electron["apps/desktop<br/>(Electron Main / Preload / Renderer)"] --> Desktop["koma-desktop (cdylib)<br/>N-API 変換"]
    Desktop --> App["koma-app (lib)<br/>アプリケーション層・data・runtime"]
    App --> Core["koma-core (lib)<br/>Workspace の状態と操作"]
    App --> IPC["koma-ipc (lib)<br/>通信形式とクライアント通信"]
    App --> Term["koma-terminal (lib)<br/>libghostty-vt + portable-pty"]
    CLI["koma-cli (bin: koma)<br/>CLI / MCP"] --> IPC
```

- [koma-core](crates/koma-core/) は外部クレートに依存しない。Sheet の一覧と選択位置は Core の操作か検証付きの復元を通じて設定する。
- [koma-cli](crates/koma-cli/) と [koma-ipc](crates/koma-ipc/) は `serde` / `serde_json` を使い、GUI・N-API に依存しない。`koma-ipc` は通信形式とクライアント通信に加え、共通の [`WebDOM.js`](crates/koma-ipc/assets/WebDOM.js) と [`workspaces`](crates/koma-ipc/src/workspaces.rs) のパス解決も持つ。
- [koma-terminal](crates/koma-terminal/) は UI 非依存の端末セッション（`libghostty-vt` + `portable-pty`）と描画スナップショット出力を担う。
- [koma-app](crates/koma-app/) は GUI・CLI・MCP が共有するライブラリ層。状態操作・永続化・設定（[`data`](crates/koma-app/src/data/)）、IPC サーバー・ファイルロック（[`runtime`](crates/koma-app/src/runtime/)）、ヘッダ整形（[`koma_header.rs`](crates/koma-app/src/koma_header.rs)）を持つ。
- [koma-desktop](crates/koma-desktop/) は N-API の薄い `cdylib` 境界。ロジック本体は `koma-app` / `koma-terminal` に置き、`cargo test` から N-API シンボルを切り離す。

## Electron デスクトップ

`apps/desktop/src` は Feature-First 構成を採用している。

- **エントリ（`apps/desktop/src/app`）**: 各プロセスの薄い起動点（`main.ts`・`strip.tsx`・`overlay.tsx`・`pie-menu.tsx`）。Vite+（`vp build` / `vp pack`）で Preload と 3 つの Renderer（`strip.html`・`overlay.html`・`pie-menu.html`）を個別にバンドルする。
- **横断基盤（`apps/desktop/src/platform`）**: `crates/koma-desktop` から自動生成する N-API 型（`generated/native.ts`）、型付き IPC マップと信頼送信元検証（`ipc.ts`・`ipc-handler.ts`）、N-API ローダ（`native.ts`）、パス解決（`paths.ts`）、ウィンドウ生成（`window.ts`）。
- **Preload（`apps/desktop/src/preload`）**: ローカル UI だけに型付き IPC API を公開する。外部 Web コンテンツ用 `WebContentsView` では `sandbox` / `contextIsolation` を有効にし、特権 IPC を公開しない。
- **機能モジュール（`apps/desktop/src/features`）**: `workspace`（コマンド 3 分離・`WorkspaceReconciler`・`host-actions`・ショートカット・入力ルータ）、`sheet`（`SheetStack`・`SheetStrip`・`SheetOverlay`・共通レイアウト計算）、`web`（`WebKomaRegistry` による単一所有・ナビゲーション・Bridge・権限）、`terminal`（`TerminalManager`・Canvas 2D 描画）、`overview`（撮影調整・カメラ/アニメーション）、`palette`・`pie-menu`・`overlays`（Preact UI）、`profile`（Profile 起動・CLI/MCP ランタイム）。
- **状態同期**: `DesktopSession` が Workspace の状態と永続化を持つ。UI と CLI の操作はいずれも Rust 側に渡し、`WorkspaceReconciler` が同じ Workspace スナップショットからビュー配置とフォーカスを同期する。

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
