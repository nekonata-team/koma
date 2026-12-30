# Web Koma 操作例

`koma web` で Web Koma を操作するときの実用レシピ集。URL・セレクタ・参照は観測結果に合わせて置き換える。

## 目的別の観測コマンド

| 目的 | コマンド | JSON から読むフィールド |
| --- | --- | --- |
| 見出し・リンク・表を含む本文を読む | `koma web read` | `.markdown`（`.title`, `.url` 含む） |
| プレーンテキストや API 応答を読む | `koma web text` | `.text` |
| 操作要素と `@eN` 参照を取得する | `koma web snapshot` | `.snapshot` |
| 描画結果・レイアウト・Canvas を確認する | `koma web screenshot [path]` | `.path` |
| 現在の URL とタイトルを確認する | `koma web url` | `.url`, `.title` |

## Web Koma の作成と再利用

既存の Web Koma を再利用する場合は `koma list --json` から `.komas[].id` を取得する。新しく作業枠を作る場合は `new --wait` を使う。

```sh
koma_id="$(koma web new https://example.com --wait --json | jq -er '.koma_id')"
```

同じ Koma で別 URL へ遷移するときは `navigate` を使う。

```sh
koma web navigate https://example.com/docs --wait --koma "$koma_id" --json
```

`--wait` はドキュメント読み込み完了まで（上限 8 秒）を待つ。非同期描画の完了待ちや条件待機には `koma web script` を使う。

## 範囲を絞った本文・スナップショット取得

ナビゲーションやフッターを除きたい場合は `--within <selector|ref>` を指定する。`snapshot` に `--full` を付けると非インタラクティブな可視要素も含めて取得できる。

```sh
koma web read --within main --koma "$koma_id" --json
koma web snapshot --within '#results' --koma "$koma_id" --json
```

## 要素の操作（単発コマンド）

`snapshot` で得た `@eN` 参照または CSS セレクタを指定して操作する。ページ遷移や DOM 再構築後は `snapshot` を取り直す。

```sh
koma web click @e3 --koma "$koma_id" --json
koma web fill 'input[name="q"]' 'release notes' --koma "$koma_id" --json
koma web type '追加テキスト' --koma "$koma_id" --json   # フォーカス中の要素へ追記
koma web press Enter --koma "$koma_id" --json
koma web scroll down --koma "$koma_id" --json          # down / up / top / bottom / ピクセル / セレクタ
```

## 条件待機と複数ステップ操作 (`koma web script`)

フォーム送信後の結果待ちや複雑な操作は `koma web script <file|->` を使う（Node.js 20+ が必要。`playwright-core` 1.60+ は初回実行時にキャッシュへ自動導入される）。

- デフォルトエクスポートの `async ({ page, snapshot }) => ...` を渡す。
- 関数の戻り値が標準出力に JSON 出力され、`console` 出力は標準エラー出力に出る。
- タイムアウトの既定は 30 秒（`--timeout <SECONDS>` で変更可）。
- `snapshot()` は既定で操作要素のみ返す（`full: false`）。本文・見出し・表まで読むなら `snapshot({ within, full: true })` か `page.locator(...).innerText()` を使う。

SPA など読み込み後に描画が変わるページは、`koma web script` で遷移・待機・抽出を 1 回で完結させる。セレクタが不明な初回観測は `waitForFunction` で読み込み状態の解消を待ち、構造が分かったあとの再訪は `waitForSelector` で待つ。

```sh
koma web script - --koma "$koma_id" << 'EOF'
export default async ({ page, snapshot }) => {
  await page.goto('https://example.com/dashboard', { waitUntil: 'domcontentloaded' });
  await page.waitForFunction(() => {
    const text = document.body?.innerText?.trim() ?? '';
    return text.length > 0 && !text.includes('Loading...');
  });
  return {
    url: page.url(),
    snapshot: await snapshot({ within: 'main', full: true }),
    // プレーンテキストだけ要る場合: text: await page.locator('main').innerText(),
  };
};
EOF
```

フォーム送信など操作先が分かっている場合:

```sh
koma web script - --koma "$koma_id" << 'EOF'
export default async ({ page, snapshot }) => {
  await page.fill('input[name="q"]', 'release notes');
  await page.click('button[type="submit"]');
  await page.waitForSelector('#results');
  return {
    url: page.url(),
    snapshot: await snapshot({ within: '#results' }),
  };
};
EOF
```

## 再読み込みとスクリーンショット

```sh
koma web reload --wait --koma "$koma_id" --json
koma web screenshot /tmp/koma-page.png --koma "$koma_id" --json
```

`screenshot` は現在の表示領域を PNG 保存する。パスを省略すると一時ファイルに保存され、`.path` でパスを取得できる。
