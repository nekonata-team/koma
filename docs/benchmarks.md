# ベンチマーク

## Sheet の横スクロール

可視端末を2個に揃え、Sheet 全体の端末数が2個と12個の場合で描画数と描画時間を比較する。

`just bench::sheet-scroll`

## 多数グリフ端末の横スクロール

日本語漢字とユニークな ASCII トークンを大量に表示した端末4個を横スクロールで往復し、描画時間・フォントアトラスの eviction 回数（`atlas_epoch` 増分）・空白グリフ提示フレーム数（`blank_glyph_frames` 増分）を測る。

`just bench::terminal-glyphs`

## 端末の同時出力

1個と8個の端末がそれぞれ同じ行数を出力する。出力のあった UI シグナルごとに PTY の取り込み時間とバイト数を採り、全端末の出力が揃うまでの時間も測る。

`just bench::terminal-output`

## 単一端末更新時の描画分離

可視端末を1個と4個並べ、先頭の1端末だけ64回連続出力する。`Event::Draw` ごとに描画時間と `draw_terminal` の呼び出し回数を測り、未更新の他端末が巻き込まれずにスキップされるかを確認する。

`just bench::terminal-draw`

## Web Koma の更新

ローカルページを1個と8個開き、静止時と1ページだけ背景色を更新する場合の Web イベント処理時間とアプリの描画回数を測る。CEF は `just setup` で用意する。
同じ Sheet でアニメーションを表示中・画面外・再表示後の各3秒間に、ページとアプリのフレーム数を測る。
あわせて、連続スクロール時のフレーム到着間隔（p50・p95・p99・max）と、Koma の幅を段階的にリサイズしてから新幅のフレームが到着するまでの追従時間を測る。

`just bench::web-update`

## モード切り替え時の状態保存

端末8個を含む Workspace で Overview と KomaMode をそれぞれ64回切り替え、同期保存の回数と経過時間を測る。

`just bench::state-save`

## 起動と復元

空のプロファイルと、端末4個と Web Koma 2個を保存したプロファイルを比べる。 保存済みの Workspace は [永続化モジュール](../crates/koma-app/src/data/persistence.rs) で用意する。プロセス起動から最初の CPU 描画を処理した `TickDone` までと、復元した Web ページの読み込みを確認するまでを測る。CEF は `just setup` で用意する。

`just bench::startup`

## 設計方針

- シナリオごとに専用ファイルを置き、先頭で準備、操作、計測対象が分かるようにする。起動、IPC、後片付けは既存の E2E と共有する。
- ランナーは release ビルドの Koma を一時プロファイルで起動し、固定した入力を再生する。フレームや起動の観測には Makepad の標準機能を優先する。
- アプリ内のサンプルはメモリに蓄え、採取後にまとめてランナーへ渡す。ランナーは所定のウォームアップを除いたサンプルを集計し、回数や経過時間の p50・p95 などを出力する。
- 変更前後は入力、データ、計測区間を揃えて比較する。

### 計測対象と API

- **入力後のフレーム処理**は Makepad の `AppToStudio::TickDone` で CPU 側のフレーム処理の終了を待つ。ホストに共有描画面がある場合は `AppToStudio::DrawCompleteAndFlip` を使って、入力送信からフレームの受け渡しまでの時間を測れる。
- **フレーム数と間隔**は `makepad_platform::frame_trace` の `drawn_frames()` と `presented_frames()` の区間差分で描画数と提示数を測る。`MAKEPAD_TRACE=frames` でフレーム間隔、`MAKEPAD_TRACE=startup` で初回提示までの起動内訳を調べる。
- **Koma 内部の処理**は `bench` feature で計測点を追加する。Sheet の描画や PTY 出力処理の経過時間には `std::time::Instant` を使い、描画した Koma 数、処理したバイト数、保存回数は該当箇所で数える。
