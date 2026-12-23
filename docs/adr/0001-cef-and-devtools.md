# Web エンジンに Electron（`WebContentsView`）を採用し、Inspection を DevTools へ委譲する

macOS / Linux / Windows で一貫したブラウザ統合環境を提供するため、OS 固有の `WKWebView` や共有テクスチャベースの CEF（`koma-browser-host`）ではなく、**Electron の `WebContentsView`（Chromium）**を採用した。また、Web 要素調査用の独自 `Inspection Koma` は構築せず、Chromium 標準の DevTools を利用する方針を維持する。

## Considered Options

- **`WKWebView` + 独自 `Inspection Koma`**: macOS での省メモリ・ネイティブ統合に優れるが、Linux / Windows への展開とインスペクタの独自実装・保守コストが大きい。
- **CEF + 別プロセス `koma-browser-host`（旧採用）**: クロスプラットフォーム性は満たすが、OS ごとのオフスクリーン描画・入力・ポップアップ・IME の統合保守コストが大きい。
- **Electron `WebContentsView` + DevTools 委譲（採用）**: Chromium を直接ホスティングでき、描画・入力・DevTools・複数 OS 展開の保守負荷を抑えられる。
