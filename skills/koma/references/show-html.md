# 一時 HTML の可視化

図解・比較表・Mermaid チャートなどの視覚的な説明を一時 HTML として生成し、Web Koma で表示する手順。

## 手順

1. 自己完結した単一の HTML ファイルを `/tmp/<unique>.html` に生成する（埋め込むテキストは適切に HTML エスケープする）。
2. Mermaid 図を含める場合は HTML 内で描画する（利用可能な CDN 等からバージョン指定で読み込み、描画失敗時は元の Mermaid ソースを表示するフォールバックを用意する）。
3. `koma web new` で開く（オプション無指定で実行元 Koma の右隣に開く）。HTML 側から `window.koma.komas.focus(id)` や `window.koma.toast.show(msg)` を使う場合のみ `--koma-api` を付ける。

```sh
koma web new "file:///tmp/<unique>.html" --wait --json
```

4. 表示した Koma は開いたままにし、一時 HTML ファイルを残した状態で作成した `koma_id` をユーザーへ報告する。
