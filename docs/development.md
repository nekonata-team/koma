# 開発環境

`just run` は Electron 版 Koma をビルドして起動します。
Rust のバージョンは `rust-toolchain.toml`、Zig・Node.js・`vp` のバージョンは `mise.toml` を参照してください。

```sh
just desktop::install
just run
```

一時 Workspace を起動するには `just run --private` を使います。Terminal Koma から新しい Workspace を起動する場合は、既存のソケットを指定しないよう `KOMA_SOCKET` を解除してください。実行中のアプリを操作するには `just koma --help` を参照してください。

## よく使うコマンド

| 用途 | コマンド |
| :--- | :--- |
| Electron 依存インストール | `just desktop::install` |
| Electron ビルド（TS + N-API） | `just desktop::build` |
| Electron 静的検査 | `just desktop::check` |
| Electron 単体・境界テスト | `just test::desktop` |
| Electron スモークテスト | `just test::smoke` |
| Rust 単体テスト | `just test::unit` |
| Rust 全テスト（統合含む） | `just test::all` |
| Rust 静的検査・整形 | `just fmt-check` / `just clippy` / `just architecture` / `just deny` |

## N-API の実行時検証

`vp run build:ts` は通常の `tsc` に続き、Main が読み込む N-API の検証コードだけを `ttsc` と Typia で生成し、`vp pack` で配布用にまとめます。`tsc` 単独では Typia の変換が走りません。

初回は `ttsc` が同梱の Go でプラグインをビルドします。mise を有効にすると、同じマシンの作業ツリー間で `TTSC_CACHE_DIR` を共有します。実際の保存先は `mise exec -- printenv TTSC_CACHE_DIR` で確認できます。

## macOS のリリース

Nix 向けの macOS リリースは `just release::ship <X.Y.Z>`（または `just release::prepare <X.Y.Z>` → `just release::publish <X.Y.Z>`）で実行します。`prepare` は `Cargo.toml` / `Cargo.lock` のバージョン更新、`just ci`、`@electron/packager` + `@electron/osx-sign` による `Koma.app` 作成と署名、`notarytool` 公証・`staple`・`ditto` による `.zip` 化、`flake.nix` の `version` / `hash` 更新を行います。

署名なしのローカル確認は `CODESIGN_IDENTITY=- just release::macos` で実行できます。

## 依存ライブラリの出典

- Electron: デスクトップシェル・`WebContentsView`（Chromium）ランタイム。
- Preact: ローカル UI レンダラー。
- `libghostty-vt`: Ghostty 由来の端末 VT 実装（ルート `Cargo.toml` の `[workspace.dependencies]` で固定）。
