set shell := ["nu", "--no-config-file", "-c"]

# レシピ一覧を表示する
default:
    @just --list desktop

# Electron デスクトップの依存関係をインストールする
[working-directory("../apps/desktop")]
install:
    vp install --frozen-lockfile

# Electron デスクトップ（TS + N-API）をビルドする
[working-directory("../apps/desktop")]
build: install
    vp run build

# Electron デスクトップの静的検査を実行する
[working-directory("../apps/desktop")]
check: install
    vp run check
