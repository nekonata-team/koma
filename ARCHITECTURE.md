# Koma のアーキテクチャ

用語は [GLOSSARY.md](GLOSSARY.md)、設計判断は [ADR](docs/adr/)、テスト方針は [テスト方針](docs/testing.md)、ソースからの起動手順は [開発環境](docs/development.md) を参照。

## Cargo の依存境界

[ルートの Cargo.toml](Cargo.toml) はワークスペースを定義する。
Koma のアプリと CLI は4つのパッケージに分かれる。`koma-browser-host` と `koma-cef-fetch` は同じ Makepad フォークを参照する起動用パッケージ、[xtask](xtask/) はリリース補助用のワークスペースタスク。
下図の矢印は主なビルド時の依存を表す。

```mermaid
flowchart TD
    App["koma-app<br/>GUI と実行時の接続"] --> Core["koma-core<br/>Workspace の状態と操作"]
    App --> IPC["koma-ipc<br/>通信形式とクライアント通信"]
    App --> Term["koma-terminal<br/>libghostty-vt ベースの端末 Widget"]
    CLI["koma-cli<br/>実行ファイル: koma"] --> IPC
    App --> GUI["makepad-widgets / makepad-browser-view"]
    Term --> VT["libghostty-vt / makepad-app-terminal (PTY)"]
    Host["makepad-app-browser-host"] --> CEF["makepad-cef"]
```

- [koma-core](crates/koma-core/) は外部クレートに依存しない。Sheet の一覧と選択位置は Core の操作か検証付きの復元を通じて設定する。
- [koma-cli](crates/koma-cli/) と [koma-ipc](crates/koma-ipc/) は JSON の処理に `makepad-micro-serde` を使うが、Makepad の GUI に依存しない。`koma-ipc` は通信形式とクライアント通信に加え、共通の [`WebDOM.js`](crates/koma-ipc/assets/WebDOM.js) と [`workspaces`](crates/koma-ipc/src/workspaces.rs) のパス解決も持つ。
- [koma-app](crates/koma-app/) が Core の操作を呼び、画面と保存を同期する。保存と設定の読み書きは [`data`](crates/koma-app/src/data/)、外部 URL 起動や macOS FFI は [`runtime/platform.rs`](crates/koma-app/src/runtime/platform.rs) が担う。
- `koma-app` は Browser Host と通信するが、Host や CEF に依存しない。Browser Host も Koma のクレートに依存しない。

## koma-app の機能境界

[`app`](crates/koma-app/src/app/) が Makepad のイベントや IPC の要求を受ける。
下図の矢印は、`koma-app` 内の主な参照方向を表す。

```mermaid
flowchart TD
    Main["main.rs"] --> App["app<br/>イベント処理と機能の組み合わせ"]
    subgraph AppModules["app 内のモジュール"]
        Feature["app/feature<br/>機能ごとの操作と表示"]
        UI["app/ui<br/>SheetStrip と共通 Widget"]
        Web["app/feature/web<br/>Web Koma の Widget と View"]
    end
    App --> Feature
    App --> UI
    App --> Web
    App --> Data["data<br/>設定と保存データ"]
    App --> Runtime["runtime<br/>IPC の配送と OS 連携"]
    App --> Core["koma-core<br/>Workspace のモデルと操作ルール"]
    Feature --> Core
    Feature --> Data
    Feature --> Runtime
    Feature --> UI
    UI -->|WebKoma Widget API| Web
    Web -->|Host の応答待ち| Runtime
    Data --> Core
```

[`app/feature`](crates/koma-app/src/app/feature/) には Profile、Workspace、Web、Terminal、Drawer、Notification、Status、Palette、スクリーンショット、設定の操作を置く。
機能の実装を `app` の子モジュールに置くことで、既存の `App` の非公開状態を使いながら、操作を機能ごとにたどれる。
複数の機能にまたがる操作は `App` が組み合わせ、Workspace の状態を一貫して変更するルールは `koma-core` が持つ。
[`app/ui/sheet_strip`](crates/koma-app/src/app/ui/sheet_strip.rs) は `KomaTerm` と [`WebKoma`](crates/koma-app/src/app/feature/web/widget.rs) を並べる表示コンテナで、`WebViewRuntime` や `makepad_browser_view` を直接参照しない。Web ビューのバインドと破棄は `App` が担う。
[Web View の管理](crates/koma-app/src/app/feature/web/views.rs) は Koma とビューの対応、ページへのスクリプト注入、表示イベントを扱う。
[Browser Host の要求管理](crates/koma-app/src/runtime/browser_requests.rs) は JavaScript 評価、ページ読み込み、DevTools 接続先の応答を待ち、タイムアウトと取り消しを処理する。
[Web の IPC 処理](crates/koma-app/src/app/feature/web/ipc.rs) がその結果を CLI の応答に変換する。

## 実行時のプロセス境界

下図の線はプロセス間の通信を表す。

```mermaid
flowchart LR
    CLI["koma CLI"] <-->|"JSON IPC"| App["koma-app"]
    App <-->|"操作メッセージと描画フレーム"| Host["makepad-app-browser-host / CEF"]
    App <-->|"PTY（疑似端末）"| Shell["シェルまたはコマンド"]
```

- **Profile**：永続 Profile ごとに GUI プロセスを持ち、状態とブラウザデータを分離する。[Profile 機能](crates/koma-app/src/app/feature/profile.rs) は、UI と IPC が共有する起動・切り替えと、ロックや接続先ファイルの管理を担当する。ロックで二重起動を防ぎ、起動済みの Profile には専用の IPC エンドポイントで前面表示を依頼する。
- **CLI**：[IPC クライアント](crates/koma-ipc/src/transport.rs) がリクエストを送り、GUI 側の [IPC サーバー](crates/koma-app/src/runtime/ipc_server.rs) が受け取る。サーバーはキューと `SignalToUI` で UI スレッドに処理を渡す。
- **MCP**：`koma mcp --http` がループバックで Streamable HTTP を受け付け、CLI と同じ IPC クライアントを使う。[MCP のツール定義](crates/koma-cli/src/mcp.rs) から、起動オプションに応じて公開するツールの一覧と入力スキーマを生成する。
- **Web Koma**：[WebViewRuntime](crates/koma-app/src/app/feature/web/views.rs) が `makepad-browser-view` を使う。`makepad-browser-view` は最初のビューを開くときに別プロセスの Browser Host を起動し、共有テクスチャ経由でフレームを受け取る。
- **Terminal Koma**：[SheetStrip](crates/koma-app/src/app/ui/sheet_strip.rs) が GUI プロセス内に [`KomaTerm`](crates/koma-terminal/src/lib.rs) を持つ。`koma-terminal` は `libghostty-vt` で VT エミュレーション（Kitty Keyboard / Kitty Graphics 含む）を行い、PTY 経由でシェルまたはコマンドと入出力する。

GUI の起動は [`main.rs`](crates/koma-app/src/main.rs) の `app_main!(App)` から [`App`](crates/koma-app/src/app/mod.rs) を経由して、[初期化処理](crates/koma-app/src/app/lifecycle.rs) に進む。
