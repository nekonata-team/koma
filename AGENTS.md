実装や調査は `ARCHITECTURE.md` を読んでから行う。
`README.md` はエンドユーザ向けに記述する。
できるだけ、Makepad の標準 Widget を使用する。
Koma の `config.toml` のスキーマを変更したら、`nix/settings.nix` も同じ変更に合わせて更新する。
Linux の開発環境のために、 mise.toml を更新したら、 flake.nix も更新する
benchを更新して場合、`docs/benchmarks.md` も更新する
`WorkspaceState` に操作や状態遷移を追加・変更したら、`crates/koma-core/tests/workspace_proptest.rs` の `Op` と不変条件も更新する。
