set shell := ["nu", "--no-config-file", "-c"]
set script-interpreter := ["nu", "--no-config-file"]

mod desktop 'just/desktop.just'
mod release 'just/release.just'
mod test 'just/test.just'

_koma_packages := "-p koma-app -p koma-cli -p koma-core -p koma-desktop -p koma-ipc -p koma-terminal -p xtask"

# レシピ一覧を表示する
default:
    @just --list --list-submodules

# ワークスペースをビルドする
build:
    cargo build --workspace

# Electron 版 Koma を起動する（--private で Private Workspace）
[positional-arguments]
[script]
[working-directory("apps/desktop")]
run *args: desktop::build
    def --wrapped main [...args] {
        vp exec electron . --log-level=3 ...$args
    }

# koma CLI を実行する
[positional-arguments]
[script]
koma *args:
    def --wrapped main [...args] {
        cargo run --quiet -p koma-cli -- ...$args
    }

# Koma のコードを整形する
[positional-arguments]
[script]
fmt *args:
    def --wrapped main [...args] {
        cargo fmt {{ _koma_packages }} ...$args
    }

# Koma のコード整形を検査する
fmt-check:
    cargo fmt {{ _koma_packages }} -- --check

# Koma の clippy を実行する
clippy *args:
    cargo clippy {{ _koma_packages }} --locked --all-targets --no-deps {{ args }} -- -D warnings

# 依存境界・脆弱性・ソースを検査する
deny:
    # proptest 用の dev-dependencies のみ除外し、koma-core の本番非依存は維持する
    cargo deny --locked --all-features --exclude-dev --manifest-path crates/koma-core/Cargo.toml --config checks/deny-core.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-cli/Cargo.toml --config checks/deny-headless.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-ipc/Cargo.toml --config checks/deny-headless.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-app/Cargo.toml --config checks/deny-app.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-terminal/Cargo.toml --config checks/deny-app.toml check bans
    cargo deny --locked --all-features --manifest-path crates/koma-desktop/Cargo.toml --config checks/deny-desktop.toml check bans
    cargo deny --locked --all-features check advisories sources

# アーキテクチャ境界とテスト規約を検査する
architecture:
    ast-grep test -c checks/sgconfig.yml --skip-snapshot-tests
    ast-grep scan --rule checks/rules/lower-layer-boundary.yml crates/koma-app/src/data crates/koma-app/src/runtime
    ast-grep scan --rule checks/rules/data-no-gui.yml crates/koma-app/src/data
    ast-grep scan --rule checks/rules/data-no-runtime.yml crates/koma-app/src/data
    ast-grep scan --rule checks/rules/runtime-no-data.yml crates/koma-app/src/runtime
    ast-grep scan --rule checks/rules/input-layer-boundary.yml crates/koma-app/src/input crates/koma-app/src/input.rs
    ast-grep scan --rule checks/rules/app-no-napi.yml crates/koma-app crates/koma-terminal crates/koma-core
    ast-grep scan --rule checks/rules/renderer-no-node.yml apps/desktop/src
    ast-grep scan --rule checks/rules/renderer-no-main.yml apps/desktop/src
    ast-grep scan --rule checks/rules/electron-security.yml apps/desktop/src

# Koma の静的チェックを並列実行する
check *args:
    hk check --all --no-fail-fast -q {{ args }}

# 自動修正可能な整形・衛生チェックを適用し、残りを検査する
fix *args:
    hk fix --all --no-fail-fast -q {{ args }}

# 検査とテストを一括実行する
ci: check test::ci
