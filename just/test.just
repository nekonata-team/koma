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

# Headless E2E テスト（e2e_stdin_loop）を実行する
[no-cd]
e2e:
    cargo nextest run -p koma-app --test e2e_stdin_loop --locked -j 1

# Web / CEF を含む E2E テストを実行する（要 just setup）
[no-cd]
e2e-web:
    cargo nextest run -p koma-app --test e2e_stdin_loop --run-ignored ignored-only --locked -j 1

# CI 用のテストスイートを実行する（macOS は Headless E2E も含む）
[macos]
[no-cd]
ci: unit e2e

# CI 用のテストスイートを実行する
[linux]
[windows]
[no-cd]
ci: unit

# 統合テスト・Headless E2E を含む全テストを実行する
[no-cd]
all:
    cargo nextest run --workspace --locked

# 任意の引数で nextest を実行する
[no-cd]
[positional-arguments]
filter *args:
    cargo nextest run --workspace --locked "$@"
