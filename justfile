set windows-shell := ["powershell.exe", "-NoLogo", "-Command"]

mod bench 'just/bench.just'
mod makepad 'just/makepad.just'
mod release 'just/release.just'
mod test 'just/test.just'

_koma_packages := "-p koma-app -p koma-cli -p koma-core -p koma-ipc -p koma-terminal -p koma-browser-host -p koma-cef-fetch -p xtask"

# レシピ一覧を表示する
default:
    @just --list --list-submodules

# CEF ランタイムを取得・展開する
cef-fetch:
    cargo run --locked -p koma-cef-fetch -- --fetch

# browser_host をビルドする
cef-host:
    cargo build --locked -p koma-browser-host

# CEF の取得と browser_host のビルドをまとめて行う
setup: cef-fetch cef-host

# ワークスペースをビルドする
build:
    cargo build --workspace

# 起動する
[macos]
run: bundle-macos
    "${CARGO_TARGET_DIR:-target}/debug/Koma.app/Contents/MacOS/koma-app"

# Koma.app を open で起動する（既定ブラウザの確認用）
[macos]
open: bundle-macos
    open "${CARGO_TARGET_DIR:-target}/debug/Koma.app"

# 起動する
[linux]
[windows]
run:
    cargo build --locked -p koma-browser-host
    cargo run -p koma-app

# Private Workspace で起動する
[macos]
private: bundle-macos
    env -u KOMA_SOCKET "${CARGO_TARGET_DIR:-target}/debug/Koma.app/Contents/MacOS/koma-app" --private

# Private Workspace で起動する
[linux]
private:
    cargo build --locked -p koma-browser-host
    env -u KOMA_SOCKET cargo run -p koma-app -- --private

# Private Workspace で起動する
[windows]
private:
    cargo build --locked -p koma-browser-host
    Remove-Item Env:KOMA_SOCKET -ErrorAction SilentlyContinue; cargo run -p koma-app -- --private

# macOS の開発用 Koma.app を作成する（CEF は just setup で取得）
[macos]
bundle-macos:
    cargo build --locked -p koma-app -p koma-browser-host
    @just _package-macos

[macos]
_package-macos locked="--locked":
    bin="${CARGO_TARGET_DIR:-target}/debug"; contents="$bin/Koma.app/Contents"; \
        mkdir -p "$contents/MacOS" "$contents/Resources" && \
        install -CS -m 644 crates/koma-app/macos/Info.plist "$contents/" && \
        install -CS -m 755 "$bin/koma-app" "$bin/makepad-app-browser-host" "$contents/MacOS/" && \
        { [ "$contents/Resources/AppIcon.icns" -nt crates/koma-app/resources/icon_1024.png ] || \
          cargo run {{locked}} -p xtask -- icns crates/koma-app/resources/icon_1024.png "$contents/Resources/AppIcon.icns"; }

# koma CLI を実行する
[positional-arguments]
koma *args:
    @cargo run --quiet -p koma-cli -- "$@"

# Koma のコードを整形する
[positional-arguments]
fmt *args:
    cargo fmt {{_koma_packages}} "$@"

# Koma のコード整形を検査する
fmt-check:
    cargo fmt {{_koma_packages}} -- --check

# Koma の clippy を実行する
clippy *args:
    cargo clippy {{_koma_packages}} --locked --all-targets --no-deps {{args}} -- -D warnings

# 依存境界・脆弱性・ソースを検査する
deny:
    # proptest 用の dev-dependencies のみ除外し、koma-core の本番非依存は維持する
    cargo deny --locked --all-features --exclude-dev --manifest-path crates/koma-core/Cargo.toml --config checks/deny-core.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-cli/Cargo.toml --config checks/deny-headless.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-ipc/Cargo.toml --config checks/deny-headless.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-app/Cargo.toml --config checks/deny-app.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-terminal/Cargo.toml --config checks/deny-app.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-browser-host/Cargo.toml --config checks/deny-browser-host.toml check bans
    cargo deny --locked --all-features check advisories sources

# アーキテクチャ境界とテスト規約を検査する
architecture:
    ast-grep scan --rule checks/apple-ffi.yml crates xtask
    ast-grep scan --rule checks/platform-hal-boundary.yml crates xtask
    ast-grep scan --rule checks/browser-view-boundary.yml crates xtask
    ast-grep scan --rule checks/ui-web-runtime-boundary.yml crates/koma-app/src/app/ui
    ast-grep scan --rule checks/ui-feature-boundary.yml crates/koma-app/src/app/ui
    ast-grep scan --rule checks/ui-no-runtime.yml crates/koma-app/src/app/ui
    ast-grep scan --rule checks/lower-layer-boundary.yml crates/koma-app/src/data crates/koma-app/src/runtime
    ast-grep scan --rule checks/data-no-gui.yml crates/koma-app/src/data
    ast-grep scan --rule checks/data-no-runtime.yml crates/koma-app/src/data
    ast-grep scan --rule checks/runtime-no-data.yml crates/koma-app/src/runtime
    ast-grep scan --rule checks/input-layer-boundary.yml crates/koma-app/src/input crates/koma-app/src/input.rs
    ast-grep scan --rule checks/e2e-web-ignore.yml crates/koma-app/tests/e2e/web.rs
    ast-grep scan --rule checks/e2e-use-harness.yml crates/koma-app/tests/e2e
    ast-grep scan --rule checks/e2e-single-binary.yml crates/koma-app/tests

# Koma の静的チェックを並列実行する
check *args:
    hk check --all --no-fail-fast -q {{args}}

# 自動修正可能な整形・衛生チェックを適用し、残りを検査する
fix *args:
    hk fix --all --no-fail-fast -q {{args}}

# 検査とテストを一括実行する
ci: check test::ci
