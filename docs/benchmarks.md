# ベンチマーク

旧 Makepad / CEF 版のベンチマーク（`just/bench.just`、`crates/koma-app/tests/bench_*.rs`）は削除済み。
現行の Electron 版では以下の観点で計測する。

## Canvas 2D 端末

実ウィンドウで、Chromium の `input` イベントから PTY エコーを受けた Canvas 描画の終了までと、CDP での入力送信から変更済みのコンポジタ画像を取得するまでを別々に測る。
一時 Profile の Terminal Koma で raw PTY エコーを実行し、1 セルの色と文字を交互に変える。空に近い端末と、日本語・絵文字が複数行ある端末で同じ入力を使う。

コンポジタ画像の時間は CDP とスクリーンショットの取得待ちを含む。キーの物理打鍵からディスプレイの発光までの時間ではない。

## 設計方針

- 変更前後は入力・データ・計測区間を揃えて比較する。
- 一時 Profile と専用 `KOMA_STATE_DIR`・`KOMA_SOCKET` を使い、実ユーザーのデータを汚さない。
- `crates/koma-terminal` の `bench` feature による内部計測フックは維持している。
