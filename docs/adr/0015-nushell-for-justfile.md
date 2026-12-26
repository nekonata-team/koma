# `justfile` の実行シェルを Nushell に統一する

[justfile](../../justfile) および `just/*.just` サブモジュールの実行シェルは、[mise.toml](../../mise.toml) でバージョン固定した Nushell（`nu --no-config-file`）に統一する。

## 背景と理由

- **OS 間のシェル差分をなくす**: 従来は Unix で `sh`、Windows で `powershell.exe` を使い分けていたが、`"$@"` を使う可変長引数レシピ（`run`・`koma`・`fmt`・`test::filter`）は PowerShell で動作しなかった。全 OS で同じシェルを使うことで、レシピの記述と挙動を一致させる。
- **既存の `mise` 基盤で配布できる**: CI とローカル開発環境はいずれも `mise.toml` を前提としており、`nushell` を追加するだけで全 OS に同じバージョンを配布できる。`--no-config-file` を指定し、個人環境の設定ファイルによる差異も排除する。
- **可変長引数の安全な転送**: `nu -c` は POSIX `sh` のような位置引数渡しに対応しないため、スペースやフラグを含む任意引数をそのまま転送するレシピは `[positional-arguments]` と `[script]` を組み合わせ、`def --wrapped main [...args]` で受ける。`just` の仕様上 `set shell` は `mod` サブモジュールへ継承されないため、各 `just/*.just` に個別に宣言する。
- **責務の境界を維持する**: `justfile` はタスクランナーと薄いラッパーに留め、複雑な処理は引き続き `xtask` や Node スクリプトに置く。

## 見直し条件

Nushell の維持コスト（CI・開発環境の導入負荷、サブモジュールごとの `set shell` 宣言、可変長引数レシピの記述量）がクロスプラットフォーム統一の利点を上回る実害が出た場合は、OS 別シェルまたは `xtask` への集約へ戻す。
