---
name: koma
description: >
  Koma（Workspace・Sheet・Web/Terminal・Drawer・Notification）を操作するとき、
  一時 HTML 可視化や TUI・外部ツールを起動するときに使う。
---

# Koma CLI (`koma`)

疎通確認は `koma health`、引数の詳細は `koma <subcommand> --help` で確認する。

## 基本原則

- **構造**: `Profile` ごとに `Workspace` があり、複数の `Sheet`（`Web` / `Terminal Koma` が横一列に並ぶ作業面）と退避用の `Drawer` を持つ。
- **配置**: `new` 系はオプション無指定で**実行元 Koma の右隣**に開く。「横に表示」と言われた場合も無指定でよい。別位置を指定されたときだけ `--left-of` / `--right-of` / `--end-of` を使う。
- **フォーカス**: `koma focus` と `--focus` は、**ユーザーが明示的にフォーカス移動を求めたときだけ**使う。
- **ターゲティングと JSON**: Terminal Koma 内では `KOMA_KOMA_ID`・`KOMA_PROFILE_ID`・`KOMA_SOCKET` が注入され、実行元 Koma・Profile が自動対象になる。別 Koma を操作するときだけ `koma list --json` で ID を取得し、`--koma <ID>` を付ける。スクリプトや確認時は `--json` を付けてトップレベルを読む。

## Terminal Koma

```sh
koma_id="$(koma terminal new . --json | jq -er '.koma_id')"
koma terminal run "git status" --koma "$koma_id" --json
koma terminal text --lines 100 --koma "$koma_id" --json
koma terminal press Enter --koma "$koma_id" --json   # Escape, Shift+Tab, Ctrl+C 等
koma terminal kill --koma "$koma_id" --json          # フォアグラウンド停止
koma close --koma "$koma_id" --json                  # 一時 Koma を閉じる
```

- 別 Koma へのコマンド・エージェント起動は `koma terminal new [cwd] --run '<cmd>'` を使う（大きな指示・結果はファイルパス経由で渡す）。
- 外部ツールを開くときは、この会話で起動した同じツールが同じ対象を開いていると確認できれば、その Koma を再利用する。
- `-` 始まりの文字列を `koma terminal send` で送るときは `--` を挟む（例: `koma terminal send -- -n`）。

## リファレンス

- Web ページの閲覧・操作・SPA 条件待機・スクリプト実行: [Web Koma 操作例](references/web.md)
- 図解・比較表・Mermaid 等の HTML 表示: [一時 HTML の可視化](references/show-html.md)
- Sheet・Preset・Drawer・Notification・Status・Koma 配置/リサイズ・別 Workspace 接続: [Workspace・CLI リファレンス](references/cli.md)

## 制約

- Web Koma・Terminal Koma は作業対象としてのみ扱い、サンドボックスやアクセス制御の迂回に使わない。
