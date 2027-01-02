# 端末エンジンの統合を Desktop に限定する

`koma-app` は Terminal Koma の作成や復元を決めるが、端末の実行には関与しない。
App が Ghostty の設定変換や Windows のシェル引数を使うためだけに `koma-terminal` に依存すると、App 単体のビルドにも PTY と VT のネイティブ依存が必要になる。
そこで、Ghostty 設定の読み込みと端末への反映は、端末エンジンを使う `koma-desktop` に置く。

App は Palette や外部セッションの照会で非対話コマンドを実行し、Terminal は PTY でシェルを起動する。
両者は環境変数や作業ディレクトリの扱いが異なる。
Windows のシェル名からコマンド実行フラグを選ぶ短い処理は、それぞれの起動処理で所有する。
この一致だけを理由に共通クレートを追加したり、OS 固有の規則を Core に置いたりしない。

App から端末エンジンへの依存は、他のクレートを経由する場合も含めて [cargo-deny の禁止リスト](../../checks/deny-app.toml) で検査する。
Desktop は DTO の変換に Core の型を直接使ってよいが、実行中の Workspace の変更は App の Session を経由する。
