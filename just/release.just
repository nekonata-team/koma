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

# バージョン更新・検査・ビルド・署名・公証・zip 化・flake.nix 更新を行う
[macos]
[no-cd]
prepare $version:
    caffeinate -i cargo run --locked -p xtask -- prepare $env.version

# prepare 済みのリリースをコミット・タグ付け・GitHub Releases へ公開する
[confirm("Publish prepared release to GitHub Releases?")]
[macos]
[no-cd]
publish $version:
    caffeinate -i cargo run --locked -p xtask -- publish $env.version

# 開始時に確認し、macOS リリースの準備から GitHub Releases への公開まで実行する
[confirm("Prepare and publish the macOS release to GitHub Releases?")]
[macos]
[no-cd]
ship $version: (prepare version)
    just --yes release publish $env.version
