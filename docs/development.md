# 開発環境

`just run` は Electron 版 Koma をビルドして起動します。Desktop の依存関係は、ビルドやテスト、静的検査の前に自動でインストールされます。
Rust のバージョンは `rust-toolchain.toml`、Zig・Node.js・`vp` のバージョンは `mise.toml` を参照してください。

```sh
just run
```

一時 Workspace を起動するには `just run --private` を使います。Terminal Koma から新しい Workspace を起動する場合は、既存のソケットを指定しないよう `KOMA_SOCKET` を解除してください。実行中のアプリを操作するには `just koma --help` を参照してください。

## よく使うコマンド

| 用途 | コマンド |
| :--- | :--- |
| Electron の依存関係だけをインストール | `just desktop::install` |
| Electron ビルド（TS + N-API） | `just desktop::build` |
| Electron 静的検査 | `just desktop::check` |
| Electron 単体・境界テスト | `just test::desktop` |
| Electron スモークテスト | `just test::smoke` |
| Rust 単体テスト | `just test::unit` |
| Rust 全テスト（統合含む） | `just test::all` |
| Rust 静的検査・整形 | `just fmt-check` / `just clippy` / `just architecture` / `just deny` |

## Desktop の依存関係の更新

自動インストールと `just desktop::install` は `--frozen-lockfile` を使います。package.json と pnpm-lock.yaml が一致しない場合は、ファイルを変更せずに失敗します。

依存関係を更新するときは apps/desktop で `vp add` や `vp update` を使います。package.json を直接編集した場合は、同じディレクトリで `vp install --no-frozen-lockfile` を実行して pnpm-lock.yaml を更新してください。リポジトリのルートで `just ci` を通し、両ファイルの変更をまとめてコミットします。

## N-API の型生成

crates/koma-desktop の Rust 側で N-API の公開インターフェースを変更したら、apps/desktop で `vp run gen:types` を実行してください。生成先の apps/desktop/src/platform/generated/native.ts は直接編集せず、Rust 側の変更と一緒にコミットしてください。

apps/desktop で `vp run check:types-gen` を実行すると、ファイルを書き換えずに生成結果との差分を検査できます。

## N-API の実行時検証

`vp run build:ts` は通常の `tsc` に続き、Main が読み込む N-API の検証コードだけを `ttsc` と Typia で生成し、`vp pack` で配布用にまとめます。`tsc` 単独では Typia の変換が走りません。

初回は `ttsc` が同梱の Go でプラグインをビルドします。mise を有効にすると、同じマシンの作業ツリー間で `TTSC_CACHE_DIR` を共有します。実際の保存先は `mise exec -- printenv TTSC_CACHE_DIR` で確認できます。

## macOS のリリース

Nix 向けの macOS リリースは `just release::ship <X.Y.Z>`（または `just release::prepare <X.Y.Z>` → `just release::publish <X.Y.Z>`）で実行します。`prepare` は `Cargo.toml` / `Cargo.lock` のバージョン更新、`just ci`、`@electron/packager` + `@electron/osx-sign` による `Koma.app` 作成と署名、`notarytool` 公証・`staple`・`ditto` による `.zip` 化、`flake.nix` の `version` / `hash` 更新を行います。

`publish` の途中で `git push`（タグ push を含む）や GitHub Releases への公開が失敗した場合は、別のコミットを積まずに作業ツリーをクリーンな状態のまま `just release::publish <X.Y.Z>` を再実行してください。ローカルタグ `v<X.Y.Z>` が `HEAD` のリリースコミットを指している場合、push から途中再開します。

署名なしのローカル確認は `CODESIGN_IDENTITY=- just release::macos` で実行できます。

## 依存ライブラリの出典

- Electron: デスクトップシェル・`WebContentsView`（Chromium）ランタイム。
- Preact: ローカル UI レンダラー。
- `libghostty-vt`: Ghostty 由来の端末 VT 実装（ルート `Cargo.toml` の `[workspace.dependencies]` で固定）。
