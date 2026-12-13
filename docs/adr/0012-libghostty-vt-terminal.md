# 端末 VT コアに `libghostty-vt` を採用し、`koma-terminal` に分離する

Koma の端末体験（Kitty Graphics Protocol・Kitty Keyboard Protocol・VT 互換性）を Ghostty 本家と同等にするため、`makepad-app-terminal` の Pure Rust 手移植 VT コア（`MpTerm`）を置き換え、**`libghostty-vt` を用いる独立クレート `crates/koma-terminal`** を導入した。端末のデフォルト挙動（未指定時のフォントサイズ 13pt・スクロール方向など）も Ghostty 準拠に揃える。

## Considered Options

- **現行 `MpTerm` に Kitty Graphics 等を自前追加**: Zig ビルド依存を増やさずに済むが、Kitty Graphics（Unicode Placeholder・クロップ・アニメーション等）や VT 互換性の保守を自前で負い続ける必要がある。
- **`makepad` フォークの `MpTerm` を直接 `libghostty-vt` へ書き換え**: `makepad` フォーク側に Zig 依存を持ち込むことになり、Makepad 上流追従時のコンフリクトが増える。
- **`crates/koma-terminal` に `libghostty-vt` を組み込む（採用）**: ビルドに Zig ツールチェーンが必要になる一方、`makepad` フォークを汚さず Ghostty 本家の VT コア（`RenderState` / `ImageIterator` / `key::Encoder` / `mouse::Encoder`）をそのまま利用できる。PTY 層は `portable-pty` を使い、シェルの起動と前景ジョブへのシグナル送信を `koma-terminal` で管理する。
