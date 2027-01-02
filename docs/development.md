# 開発環境

リポジトリのルートで実行します。

| コマンド | 用途 |
| :--- | :--- |
| `hk fix` | 変更ファイルに応じて整形と自動修正を行う |
| `hk check` | 変更ファイルに応じて静的検査を行う |
| `just run` | Electron 版 Koma をビルドして起動する |
| `just ci` | 全ファイルを対象に静的検査を行い、成功後にテストを実行する |

Desktop の依存関係は、対象のビルド、テスト、静的検査の前に自動でインストールされます。
Rust のバージョンは `rust-toolchain.toml`、Zig、Node.js、`vp` のバージョンは `mise.toml` を参照してください。
個別のテストは [テスト方針](testing.md)、レシピ一覧は `just --list --list-submodules` を参照してください。

一時 Workspace を起動するには `just run --private` を使います。
Terminal Koma から新しい Workspace を起動する場合は、既存のソケットを指定しないよう `KOMA_SOCKET` を解除してください。
実行中のアプリを操作するには `just koma --help` を参照してください。

## Desktop の依存関係の更新

自動インストールと `just desktop::install` は `--frozen-lockfile` を使います。package.json と pnpm-lock.yaml が一致しない場合は、ファイルを変更せずに失敗します。

依存関係を更新するときは apps/desktop で `vp add` や `vp update` を使います。package.json を直接編集した場合は、同じディレクトリで `vp install --no-frozen-lockfile` を実行して pnpm-lock.yaml を更新してください。リポジトリのルートで `just ci` を通し、両ファイルの変更をまとめてコミットします。

## N-API の型生成

crates/koma-desktop の Rust 側で N-API の公開インターフェースを変更したら、apps/desktop で `vp run gen:types` を実行してください。生成先の apps/desktop/src/platform/generated/native.ts は直接編集せず、Rust 側の変更と一緒にコミットしてください。

apps/desktop で `vp run check:types-gen` を実行すると、ファイルを書き換えずに生成結果との差分を検査できます。

## N-API の実行時検証

`vp run build:ts` は通常の `tsc` に続き、Main が読み込む N-API の検証コードだけを `ttsc` と Typia で生成し、`vp pack` で配布用にまとめます。`tsc` 単独では Typia の変換が走りません。

初回は `ttsc` が同梱の Go でプラグインをビルドします。mise を有効にすると、同じマシンの作業ツリー間で `TTSC_CACHE_DIR` を共有します。実際の保存先は `mise exec -- printenv TTSC_CACHE_DIR` で確認できます。

## リリース

リリースは macOS 上で `just release::ship <X.Y.Z>`（または `just release::prepare <X.Y.Z>` → `just release::publish <X.Y.Z>`）を実行します。`prepare` は `Cargo.toml` / `Cargo.lock` のバージョン更新、`just ci`、`Koma.app` のビルド・署名・公証・`.zip` 化、`flake.nix` の `version` / `darwinHash` 更新を行います。

`publish` はリリースコミットを `main` へ push し、macOS `.zip` を添付した Draft Release を作成してからタグ `v<X.Y.Z>` を push します。タグ push で `.github/workflows/release.yml` が起動し、対象 SHA の CI 通過後に Windows（`.zip`）・Linux（`.tar.gz`）をビルド・添付して公開し、`flake.nix` の `linuxHash` を `main` へ更新します。`publish` の途中で失敗した場合は、作業ツリーをクリーンなまま `just release::publish <X.Y.Z>` を再実行すると途中から再開します。

ローカル確認や事前検証は `CODESIGN_IDENTITY=- just release::macos`、`just release::windows`、`just release::linux`、および GitHub Actions の `Release` ワークフロー手動実行（`workflow_dispatch`）で行えます。

## 依存ライブラリの出典

- Electron: デスクトップシェル・`WebContentsView`（Chromium）ランタイム。
- Preact: ローカル UI レンダラー。
- `libghostty-vt`: Ghostty 由来の端末 VT 実装（ルート `Cargo.toml` の `[workspace.dependencies]` で固定）。
