# レシピ一覧を表示する
default:
    @just --list release

# Apple Silicon 向けの検証用 Electron バンドルを作る（配布・公証なし）
[macos]
[no-cd]
macos-candidate output:
    cd apps/desktop && KOMA_NATIVE_PROFILE=release vp run build
    cargo build --release --locked -p koma-cli
    out={{ quote(output) }}; case "$out" in /*) ;; *) out="$PWD/$out";; esac; \
      target_dir="$(cd "${CARGO_TARGET_DIR:-target}" && pwd)"; \
      cli="$target_dir/release/koma"; \
      icns="$target_dir/release/AppIcon.icns"; \
      cargo run --locked -p xtask -- icns crates/koma-app/resources/icon_1024.png "$icns"; \
      cd apps/desktop && vp exec electron-packager . 'Koma Candidate' \
        --platform=darwin --arch=arm64 --app-bundle-id=dev.nekonata.koma.candidate --app-version=0.0.0 \
        --icon="$icns" \
        --protocol=http --protocol-name=HTTP --protocol=https --protocol-name=HTTPS \
        --no-prune --ignore='^/(?!package\.json$|dist(?:/|$))' \
        --ignore='^/dist/(?!src(?:/|$)|renderer(?:/|$)|assets(?:/|$)|koma\.node$)' \
        --extra-resource="$cli" --out="$out"
