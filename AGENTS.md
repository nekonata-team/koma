## 作業前

実装や調査は `ARCHITECTURE.md` を読んでから行う。

## 変更内容別の参照先

- 命名やドメインモデルを変更するときは `GLOSSARY.md` を参照する。
- 設計や既存仕様を変更するときは `docs/adr/` で関連する設計判断を確認する。
- 設定項目や既定値を変更するときは `docs/configuration.md` を参照する。
- 開発環境の準備や起動・検証のコマンドは `docs/development.md` を参照する。
- `README.md` はエンドユーザ向けに記述する。
- テストの追加・変更や `WorkspaceState` の操作変更では `docs/testing.md` を参照する。

## 完了条件

- コードを変更したら、`docs/testing.md` に従って変更範囲に応じたテストを通す。
- 変更をユーザに提出する前に `hk check -q` を通す。
