# マルチ OS 配布とハイブリッドリリースフロー

全 OS のパッケージングは `@electron/packager`（`apps/desktop/scripts/package.mjs`）に統一する。
`koma` / `koma.exe` は APFS や NTFS でのメイン実行ファイルとの衝突を避けるため、全 OS 共通で `extraResource` 経由で `process.resourcesPath` に配置する。

配布物は自動更新なしのポータブルアーカイブ（macOS `.zip`、Windows 署名なし `.zip`、Linux `.tar.gz`）に揃える。
データ保存先は OS 標準を維持し、Nix・Winget・Scoop による上書き更新や手動展開でも設定と Profile が消えないようにする。
Linux の Nix 配布はソースビルドではなく GitHub Releases の `.tar.gz` を `fetchurl` と `autoPatchelfHook` で展開する方式とし、依存固定の負荷を抑える。

macOS の署名・公証は CI の枠消費と証明書管理を避けるためローカル実行（`just release::ship` + `notarytool --keychain-profile`）を維持する。
ローカルが macOS `.zip` 付きの Draft Release を作成してタグを push し、CI（`release.yml`）が対象 SHA の CI 成功を確認してから Windows / Linux を添付・公開し、`flake.nix` の `linuxHash` を `main` へ追従させる。
CI 失敗時は Draft のまま隔離し、一時失敗は Re-run、コード起因の失敗は公開済みタグを打ち直さず次のパッチバージョンで対応する。
