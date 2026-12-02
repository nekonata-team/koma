# 固定した横スクロールの描画回数と時間を release で計測する
[no-cd]
[macos]
[linux]
sheet-scroll:
    cargo test -p koma-app --test bench_sheet_scroll --release --features bench --locked --offline -- --ignored --nocapture
