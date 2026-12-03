# 外部ツールの起動

TUI や CLI ツールを Terminal Koma で開く共通手順。同じ対象に対してこの会話内で開いた Koma があれば再利用する。

## 手順

1. 対象に応じた `<dir>` と `<command>` を解決する。
2. 会話内に同じ対象・コマンドの `koma_id` がある場合は `koma exists --koma <id> --json` を実行し、`.Ok.KomaExists.exists == true` ならそのまま再利用する。
3. 再利用対象がない場合は `koma terminal new <dir> --run <command> --json` で作成し、返された `koma_id` を会話内に記録する。
4. 対象の `koma_id` と新規作成・再利用のどちらを行ったかを報告する（再利用時にフォーカス移動が必要な場合は `koma focus --koma <id> --json`）。

## 代表例

| ツール | `<dir>` | `<command>` | 補足 |
| --- | --- | --- | --- |
| **Hunk** (`hunk`) | `git rev-parse --show-toplevel` の結果 | `hunk diff HEAD`（指定があれば `show` や `--staged` 等に調整） | 作業ツリーの更新を自動追従するため再起動不要 |
| **Neovim** (`nvim`) | ファイルの親ディレクトリ | `nvim [+<line>] -- <file>`（行番号は指定時のみ） | — |
| **Yazi** (`yazi`) | 対象ディレクトリ | `yazi` | — |
