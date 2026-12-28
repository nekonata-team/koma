# Alt 横スクロールをネイティブのイベントモニタで捕捉する

macOS における `Alt` + ホイール／トラックパッドによる Sheet 横スクロールは、Electron の DOM `wheel` ではなく、`koma-desktop` 側の `NSEvent` ローカルモニタでウィンドウ単位に捕捉・消費する。Windows / Linux では既存の DOM `wheel` 経路をフォールバックとして維持する。

## 背景と理由

- **複数 `WebContentsView` の境界でジェスチャーが途切れる**: Sheet の土台（`strip`）と各 WebKoma は独立した `WebContentsView` として重なっている。トラックパッドの 2 本指スクロール中に横移動でポインタ下が別の `WebContentsView` へ移ると、開始（`phaseBegan`）を受けていない View に途中イベントや慣性が渡って無視され、境界で止まる。
- **Electron の JS API ではビュー手前の横取りができない**: `before-input-event` はキーボード専用であり、`input-event` は各 `WebContents` 単位の通知のみでキャンセルできない。`Alt` 押下中だけ全面の透明 `overlay` を前面に出す案は、WebKoma への `Alt+クリック`（Drawer で開く等）を奪ってしまう。
- **`Alt + スクロール` の操作体系を維持する**: 修飾なし・`Shift`・`Cmd/Ctrl` は Web ページ内の縦横スクロールやズームと衝突するため、`Alt` を横スクロールに割り当てる設計が最も衝突が少ない。操作性を妥協せず OS 側で境界を透過させる。
- **既存の N-API アドオンに載せる**: 新たなネイティブビルド基盤を増やさず、既存の `koma-desktop`（`crates/koma-desktop/src/platform/alt_scroll.rs`）に macOS 固有のフックを閉じ込める。

## 見直し条件

- Electron がウィンドウ単位でホイールイベントを横取り・キャンセルできる公式 API を提供した場合は、ネイティブモニタを廃止して Electron 側へ統合する。
- Windows / Linux のタッチパッドでも同様の境界途切れが問題化した場合は、同じ `platform/alt_scroll` モジュールに OS 別フックを追加する。
