makepad_dir := env("MAKEPAD_DIR", "../makepad")

_repo := '"https://github.com/tyPhoon-collab/makepad"'
_patch := "--config 'patch." + _repo + ".makepad-app-browser-host.path=\"" + makepad_dir + "/apps/browser_host\"' " + \
          "--config 'patch." + _repo + ".makepad-app-host.path=\"" + makepad_dir + "/libs/app_host\"' " + \
          "--config 'patch." + _repo + ".makepad-apple-sys.path=\"" + makepad_dir + "/libs/apple_sys\"' " + \
          "--config 'patch." + _repo + ".makepad-browser-view.path=\"" + makepad_dir + "/libs/browser_view\"' " + \
          "--config 'patch." + _repo + ".makepad-cef-fetch.path=\"" + makepad_dir + "/tools/cef_fetch\"' " + \
          "--config 'patch." + _repo + ".makepad-micro-serde.path=\"" + makepad_dir + "/libs/micro_serde\"' " + \
          "--config 'patch." + _repo + ".makepad-platform.path=\"" + makepad_dir + "/platform\"' " + \
          "--config 'patch." + _repo + ".makepad-studio-protocol.path=\"" + makepad_dir + "/platform/studio\"' " + \
          "--config 'patch." + _repo + ".makepad-widgets.path=\"" + makepad_dir + "/widgets\"' " + \
          "--config 'patch." + _repo + ".makepad-zune-png.path=\"" + makepad_dir + "/libs/zune/zune-png\"'"

# レシピ一覧を表示する
default:
    @just --list makepad

[no-cd]
_require_dir:
    @test -n "{{makepad_dir}}" || { echo "MAKEPAD_DIR is required (e.g. MAKEPAD_DIR=/path/to/makepad)" >&2; exit 1; }
    @test -d "{{makepad_dir}}" || { echo "MAKEPAD_DIR does not exist: {{makepad_dir}}" >&2; exit 1; }

# ローカルの makepad を参照して任意の cargo コマンドを実行する（Cargo.lock は一時変更される）
[no-cd]
[positional-arguments]
cargo *args: _require_dir
    cargo "$@" {{_patch}}

# ローカルの makepad を参照してワークスペースをビルドする
[no-cd]
build: (cargo "build" "--workspace")

# ローカルの makepad を参照して clippy を実行する
[no-cd]
[positional-arguments]
check *args: _require_dir
    cargo clippy -p koma-app -p koma-cli -p koma-core -p koma-ipc -p koma-terminal -p koma-browser-host -p koma-cef-fetch -p xtask --all-targets --no-deps {{_patch}} "$@" -- -D warnings

# ローカルの makepad を参照してテストを実行する
[no-cd]
[positional-arguments]
test *args: _require_dir
    cargo nextest run --workspace --offline {{_patch}} "$@"

# ローカルの makepad を参照して macOS の開発用 Koma.app を作成する
[macos]
[no-cd]
bundle-macos: _require_dir
    cargo build -p koma-app -p koma-browser-host {{_patch}}
    @just _package-macos ""

# ローカルの makepad を参照して起動する
[macos]
[no-cd]
run: bundle-macos
    "${CARGO_TARGET_DIR:-target}/debug/Koma.app/Contents/MacOS/koma-app"

# ローカルの makepad を参照して Koma.app を open で起動する
[macos]
[no-cd]
open: bundle-macos
    open "${CARGO_TARGET_DIR:-target}/debug/Koma.app"

# ローカルの makepad を参照して Private Workspace で起動する
[macos]
[no-cd]
private: bundle-macos
    env -u KOMA_SOCKET "${CARGO_TARGET_DIR:-target}/debug/Koma.app/Contents/MacOS/koma-app" --private

# ローカルの makepad を参照して起動する
[linux]
[windows]
[no-cd]
run: _require_dir
    cargo build -p koma-browser-host {{_patch}}
    cargo run -p koma-app {{_patch}}

# ローカルの makepad を参照して Private Workspace で起動する
[linux]
[no-cd]
private: _require_dir
    cargo build -p koma-browser-host {{_patch}}
    env -u KOMA_SOCKET cargo run -p koma-app {{_patch}} -- --private

# ローカルの makepad を参照して Private Workspace で起動する
[windows]
[no-cd]
private: _require_dir
    cargo build -p koma-browser-host {{_patch}}
    Remove-Item Env:KOMA_SOCKET -ErrorAction SilentlyContinue; cargo run -p koma-app {{_patch}} -- --private
