# macOS の署名・公証とローカルリリースフロー

Koma は App Store 外で macOS 向けバイナリ（`Koma.app` と同梱 `koma` CLI）を配布する。
Electron アプリのパッケージング・署名は導入済みの `@electron/packager` とその内部の `@electron/osx-sign`（`apps/desktop/scripts/package-macos.mjs`）を使い、`just/release.just` から `xtask` に委譲して `notarytool`・`stapler`・`ditto`・`flake.nix` 更新・公開をまとめる。
`koma` CLI は APFS（大文字・小文字非区別）での `Contents/MacOS/Koma` 本体との衝突を避けるため、`Contents/Resources/koma`（`extraResource`）に配置して `@electron/osx-sign` で本体とともに署名する。

成果物は `.dmg` ではなく、`Koma.app` を公証・`staple` したあとに `ditto` で固め直す `.zip` 形式に統一する。
`.zip` は Nix のパッケージ化、Homebrew Cask、手動ダウンロードのすべてでそのまま扱え、Developer ID 署名により更新後もカメラ・マイク等の権限（TCC）が維持される。

リリース作業はローカルの 2 段階（`just release::prepare` → `just release::publish`、一括は `just release::ship`）で実行し、公証の認証には `xcrun notarytool` の `--keychain-profile` を使う。
これにより CI 側の証明書や秘密鍵管理を持たずに済み、`.zip` のハッシュ確定とタグ付け・GitHub Releases 公開を順序よく進められる。

Linux・Windows 向けの自動ビルドや CI による自動リリースが必要になった段階で、Electron Forge や GitHub Actions への移行を再検討する。
