# 端末 VT コアに `libghostty-vt` を採用し、`koma-terminal` に分離する

Koma の端末体験（Kitty Graphics Protocol・Kitty Keyboard Protocol・VT 互換性）を Ghostty 本家と同等にするため、**`libghostty-vt` を用いる独立クレート `crates/koma-terminal`** で VT 状態・キー／マウス符号化・PTY（`portable-pty`）を管理する。端末のデフォルト挙動も Ghostty 準拠に揃える。

旧 Makepad Widget 実装（`koma_term.rs`）は撤去し、`koma-terminal` は UI 非依存のセッションと描画スナップショット（`RenderSnapshot`）出力に徹する。Electron 移行後の描画は `koma-desktop`（N-API）経由で Renderer の **Canvas 2D** が担当する。

## Considered Options

- **純 Rust の手移植 VT コアに Kitty Graphics 等を自前追加**: Zig ビルド依存を増やさずに済むが、VT 互換性や Kitty Graphics の保守を自前で負い続ける必要がある。
- **`crates/koma-terminal` に `libghostty-vt` を組み込み、UI 非依存に分離（採用）**: ビルドに Zig ツールチェーンが必要になる一方、Ghostty 本家の VT コア（`RenderState` / `ImageIterator` / `key::Encoder` / `mouse::Encoder`）をそのまま利用でき、描画先（Canvas 2D など）を差し替えられる。
