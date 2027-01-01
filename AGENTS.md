## 作業前

実装や調査は `ARCHITECTURE.md` を読んでから行う。

## 開発コマンド

作業ツリーのルートで実行する。タスク実行は基本的に `just` レシピを優先する（一覧は `just --list --list-submodules`）。

- `hk fix -q`：変更ファイルに応じた整形・自動修正と静的検査
- `hk check -q`：変更ファイルに応じた静的検査
- `just run`：Electron 版 Koma の開発起動
- `just ci`：全件の静的検査に成功してからテストを実行

## 変更内容別の参照先

- 命名やドメインモデルを変更するときは `GLOSSARY.md` を参照する。
- 設計や既存仕様を変更するときは `docs/adr/` で関連する設計判断を確認する。
- 設定項目や既定値を変更するときは `docs/configuration.md` を参照する。
- 開発環境の準備や起動オプションは `docs/development.md` を参照する。
- `README.md` はエンドユーザ向けに記述する。
- テストの追加・変更や `WorkspaceState` の操作変更では `docs/testing.md` を参照する。
- 配布用スキル（`skills/`）は `npx skills` で導入される。編集時は `writing-for-agents` を参照する。

## 完了条件

コードを変更したら、`docs/testing.md` に従って変更範囲に応じたテストを通す。
