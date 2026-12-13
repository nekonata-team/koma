# 固定した横スクロールの描画回数と時間を release で計測する
[no-cd]
[macos]
[linux]
sheet-scroll:
    cargo test -p koma-app --test bench_sheet_scroll --release --features bench --locked --offline -- --ignored --nocapture

# 日本語グリフと多数トークンを含む複数端末の横スクロールを release で計測する
[no-cd]
[macos]
[linux]
terminal-glyphs:
    cargo test -p koma-app --test bench_terminal_glyphs --release --features bench --locked --offline -- --ignored --nocapture

# 複数端末から同時に出力したときの PTY 処理を計測する
[no-cd]
[macos]
[linux]
terminal-output:
    cargo test -p koma-app --test bench_terminal --release --features bench --locked --offline -- --ignored --nocapture

# 可視端末が複数並んだ状態で1端末だけ更新したときの描画回数と時間を release で計測する
[no-cd]
[macos]
[linux]
terminal-draw:
    cargo test -p koma-app --test bench_terminal_draw --release --features bench --locked --offline -- --ignored --nocapture

# Web ページの更新・スクロール・Koma リサイズ追従を計測する（要 CEF）
[no-cd]
[macos]
[linux]
web-update: _browser-host
    cargo test -p koma-app --test bench_web --release --features bench --locked --offline -- --ignored --nocapture

# Overview と KomaMode の切り替え時の同期保存を計測する
[no-cd]
[macos]
[linux]
state-save:
    cargo test -p koma-app --test bench_persistence --release --features bench --locked --offline -- --ignored --nocapture

# 空のプロファイルと復元済み Workspace の起動を比較する（要 CEF）
[no-cd]
[macos]
[linux]
startup: _browser-host
    cargo test -p koma-app --test bench_startup --release --features bench --locked --offline -- --ignored --nocapture

[no-cd]
_browser-host:
    cargo build -p koma-browser-host --release --locked --offline
