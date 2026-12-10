---
name: koma
description: >
  Koma（Workspace・Sheet・Web/Terminal・Drawer・Notification）を操作するとき、
  一時 HTML 可視化や TUI・外部ツールを起動するときに使う。
---

# Koma CLI (`koma`)

疎通確認は `koma health`、各コマンドの引数は `koma <subcommand> --help` で確認する。

## Domain model

- **Profile**: 認証状態やサイトデータを分離する単位。1 つの Profile が 1 つの Workspace を持つ。
- **Workspace**: すべての Sheet と Drawer を束ねる最上位の作業空間。
- **Sheet**: Koma を横一列に並べる作業面。
- **Koma**: Sheet 上に配置される作業枠（`Web Koma` または `Terminal Koma`）。
- **Drawer**: どの Sheet にも置かれていない Web 資料や Terminal セッションの退避先。
- **Ambient Targeting**: Terminal Koma 内で ID 省略時に実行元の Koma・Profile を自動対象にする仕組み。

## CLI の基本とターゲティング

- **JSON 出力**: `--json` 指定時および非 TTY 時は自動でフラットな JSON（例: `{"koma_id":"..."}`、返却データなしは `{"ok":true}`）を返す。失敗時は stdout 空・stderr にエラー・終了コード 1。スクリプトでは `--json` を明示してトップレベルを読む。
- **Ambient Targeting**: Terminal Koma 内では `KOMA_KOMA_ID`・`KOMA_PROFILE`・`KOMA_SOCKET` が自動設定され、現在位置の対象指定を省略できる。
- **ID 発見と明示指定**: Koma や Sheet の ID は `koma list --json` / `koma sheet list --json` / `koma focused --json` で取得する。別 Koma や `exists` / `focus` / `move` / `resize` / `close` には `--koma <ID>` を指定する。
- **フォーカスと配置**: `new` 系は既定でフォーカスを奪わない（移動時のみ `--focus`）。配置は `--left-of` / `--right-of` / `--end-of`、幅は `--width` で指定する。
- **別 Workspace への接続**: `koma workspace list --json` で稼働中の接続先を確認できる。`koma private` / `koma profile open <name>` / `koma profile new <name>` は起動完了を待って `.socket` を返すため、`--socket <path>` または `KOMA_SOCKET` に渡す。

## Sheet・Preset・Drawer・Notification

- **Sheet / Preset**: 作業面の管理は `koma sheet`、レイアウトの保存・適用は `koma preset` を使う。
- **Drawer**: 退避は `koma drawer keep <url_or_path>`、一覧と現在 Sheet への再配置は `list` / `place <id>` を使う。
- **Notification**: `koma notification send <body>` で発火元 Koma に紐づく通知を送り、`list` / `read` / `unread` で管理する。

## Web Koma

- **待機と操作の使い分け**: ページ読み込み待ちは `--wait`（最大 8 秒）。単発の JS 評価や操作は `eval` / `click` / `fill` / `type` / `press` / `scroll` を使い、条件待機や複数ステップの連続操作には `koma web script <file|->`（Node.js + `playwright-core`）を使う。
- **KomaAPI**: `web new` / `web reload` / `drawer keep` に `--koma-api` を付けると `window.koma.komas.focus(id)` と `window.koma.toast.show(msg)` が使える。

観測コマンドの使い分けと操作例は [Web Koma 操作例](references/web.md)、図解やレポートの HTML 表示は [一時 HTML の可視化](references/show-html.md) を参照する。

## Terminal Koma

```sh
koma_id="$(koma terminal new . --json | jq -er '.koma_id')"
koma terminal run "git status" --koma "$koma_id" --json
koma terminal text --lines 100 --koma "$koma_id" --json
koma terminal press Enter --koma "$koma_id" --json   # Escape, Shift+Tab, Ctrl+C 等
koma terminal kill --koma "$koma_id" --json          # フォアグラウンドプロセスを停止
koma close --koma "$koma_id" --json                  # 一時 Koma を閉じる
```

- **起動と委譲**: `koma terminal new [cwd] --run '<cmd>'` で別 Koma にコマンドやエージェントを起動する。大きな指示や結果の受け渡しはファイルパス経由にする（起動成功は Koma 作成の完了であり、タスク完了の通知ではない）。
- **ハイフン対策**: `koma terminal send` で `-` 始まりの文字列を送るときは `--` を挟む（例: `koma terminal send -- -n`）。

Hunk・Neovim・Yazi などの TUI や外部ツールを開くときは [外部ツールの起動](references/open-tool.md) を参照する。

## 制約

- Web Koma や Terminal Koma は作業対象としてのみ扱い、サンドボックスやアクセス制御の迂回に使わない。
