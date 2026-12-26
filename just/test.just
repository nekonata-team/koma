set shell := ["nu", "--no-config-file", "-c"]
set script-interpreter := ["nu", "--no-config-file"]

# ワークスペースの単体テストを実行する
[no-cd]
default:
    cargo nextest run --workspace --lib --bins --locked

# ワークスペースの単体テストを実行する
[no-cd]
unit: default

# koma-core のテストのみを実行する
[no-cd]
core:
    cargo nextest run -p koma-core --locked

[no-cd]
_desktop-build:
    just desktop::build

# Electron デスクトップの単体・境界テストを実行する
[working-directory("../apps/desktop")]
desktop: _desktop-build
    vp run test

# Electron の前面ウィンドウで入力とフォーカスを検証する
[working-directory("../apps/desktop")]
desktop-gui:
    just desktop::install
    vp run build:ts
    vp exec electron dist/test/electron-web-permissions-runner.js --foreground-vimium

# Electron デスクトップのスモークテストを実行する
[working-directory("../apps/desktop")]
smoke: _desktop-build
    vp run smoke

# CI 用のテストスイートを実行する
[unix]
ci: all desktop smoke

# Smoke は POSIX シェルを使うため Windows では実行しない
[windows]
ci: all desktop

# 統合テストを含む全 Rust テストを実行する
[no-cd]
all:
    cargo nextest run --workspace --locked

# 任意の引数で nextest を実行する
[no-cd]
[positional-arguments]
[script]
filter *args:
    def --wrapped main [...args] {
        cargo nextest run --workspace --locked ...$args
    }
