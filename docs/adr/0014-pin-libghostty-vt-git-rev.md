# `libghostty-vt` は `Uzaaft/libghostty-rs` の Git `rev` 固定を維持する

[Cargo.toml](../../Cargo.toml) における `libghostty-vt` の参照は、crates.io 版や Git の `branch` 指定ではなく、`Uzaaft/libghostty-rs` の特定コミット（`rev`）固定を維持する。

## 背景と理由

- **crates.io の最新クレート番号は Ghostty `vt-1.0.x` より古い**: `libghostty-vt` の crates.io 最新版 `0.2.2`（2026-09-28 公開）は Ghostty `libghostty-vt` 1.0 安定版（2026-11 公開）より前の版である。一方、Koma が参照している Git コミット（`4466c0f4`、`Cargo.lock` 上のクレート表記は `0.2.1`）は Ghostty `vt-1.0.2` に対応している。クレートのバージョン表記だけを見て crates.io の `0.2.2` へ切り替えると、内包する Ghostty 本体バージョンがダウングレードになる。
- **`branch` 指定による意図しない追従を避ける**: `branch = "main"` にすると `cargo update` や Renovate 経由で未リリースコミットを自動で取り込むことになり、API の破壊的変更や Zig ビルドの破損を不意に踏むリスクが高い。`rev` 固定で検証済みのコミットに留める。

## 見直し条件

`Uzaaft/libghostty-rs` から Ghostty `vt-1.0.x`（現行と同等以上）に対応した版が crates.io に公開されたら、crates.io 参照へ移行し、`deny.toml` の `allow-git` から `Uzaaft/libghostty-rs` を削除する。
