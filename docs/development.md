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

## macOS の Electron 検証バンドル

Apple Silicon では、`just desktop::install` のあと `just release::macos-candidate <出力ディレクトリ>` を実行すると、Electron Packager が `<出力ディレクトリ>/Koma Candidate-darwin-arm64/Koma Candidate.app` を作ります。CLI はバンドル内の `Contents/Resources/koma` にあります。

検証には専用の `KOMA_STATE_DIR` と `KOMA_SOCKET` を指定してください。配布用署名・公証・公開は行いません。

## 依存ライブラリの出典

- Electron: デスクトップシェル・`WebContentsView`（Chromium）ランタイム。
- Preact: ローカル UI レンダラー。
- `libghostty-vt`: Ghostty 由来の端末 VT 実装（ルート `Cargo.toml` の `[workspace.dependencies]` で固定）。
