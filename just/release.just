set shell := ["nu", "--no-config-file", "-c"]

# レシピ一覧を表示する
default:
    @just --list release

# Apple Silicon 向け配布用 Koma.app をビルド・同梱・署名する
[macos]
[no-cd]
macos:
    just desktop::install
    cargo run --locked -p xtask -- macos

# Windows x64 向けポータブル zip をビルドする
[no-cd]
[windows]
windows:
    just desktop::install
    cargo run --locked -p xtask -- windows

# Linux x64 向けポータブル tar.gz をビルドする
[linux]
[no-cd]
linux:
    just desktop::install
    cargo run --locked -p xtask -- linux

# バージョン更新・検査・ビルド・署名・公証・zip 化・flake.nix 更新を行う
[macos]
[no-cd]
prepare $version:
    caffeinate -i cargo run --locked -p xtask -- prepare $env.version

# prepare 済みのリリースをコミット・Draft Release 作成・タグ push する（CI が Win/Linux 添付後に公開）
[confirm("Publish prepared release draft and push tag to trigger CI release?")]
[macos]
[no-cd]
publish $version:
    caffeinate -i cargo run --locked -p xtask -- publish $env.version

# 開始時に確認し、macOS リリースの準備から Draft 作成・タグ push まで実行する
[confirm("Prepare and publish the release draft to GitHub Releases?")]
[macos]
[no-cd]
ship $version: (prepare version)
    just --yes release publish $env.version
