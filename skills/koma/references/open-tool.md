# 外部ツールの起動

TUI や CLI ツールを Terminal Koma で開く手順。同じ対象に対してこの会話内で開いた Koma があれば再利用する。

## 手順

1. 対象に応じた `<dir>` と `<command>` を解決する。
2. 会話内に同じ対象・コマンドの `koma_id` がある場合は `koma exists --koma <id> --json` を実行し、`.exists == true` ならそのまま再利用する。
3. 再利用対象がない場合は `koma terminal new <dir> --run <command> --json` で作成し、返された `koma_id` を記録する（オプション無指定で実行元 Koma の右隣に開く）。
4. 対象の `koma_id` と新規作成・再利用のどちらを行ったかを報告する。

## 代表例

| ツール | `<dir>` | `<command>` | 補足 |
| --- | --- | --- | --- |
| **Hunk** (`hunk`) | `git rev-parse --show-toplevel` の結果 | `hunk diff HEAD`（指定があれば調整） | — |
| **Neovim** (`nvim`) | ファイルの親ディレクトリ | `nvim [+<line>] -- <file>`（行番号は指定時のみ） | — |
| **Yazi** (`yazi`) | 対象ディレクトリ | `yazi` | — |
