# Workspace・CLI リファレンス

Sheet・Preset・Drawer・Notification・Koma 配置・別 Workspace 接続の詳細。

## 用語と環境変数

- **Profile / Workspace**: 認証・サイトデータの分離単位。1 Profile = 1 Workspace。
- **Sheet**: Koma を横一列に並べる作業面。
- **Drawer**: Sheet に置かれていない Web 資料・Terminal セッションの退避先。
- **Ambient Targeting**: Terminal Koma 内では `KOMA_KOMA_ID`・`KOMA_PROFILE_ID`・`KOMA_SOCKET` が自動設定され、対象指定を省略できる。

## Koma の発見・配置・サイズ調整

- **ID 取得**: `koma list --json`（Sheet 内 Koma 一覧）、`koma sheet list --json`（Sheet 一覧）。
- **配置と移動**: `new` 系および `koma move --koma <id>` で `--left-of <koma>` / `--right-of <koma>` / `--end-of <sheet>` を指定する。
- **幅指定**: `new` 系では `--width <pt>`、既存 Koma は `koma resize --koma <id> --width <pt>`。
- **フォーカス**: ユーザーが明示的に求めたときだけ `koma focus --koma <id> --json` または `new --focus` を使う。

## Sheet・Preset・Drawer・Notification・Status

- **Sheet / Preset**: 作業面の管理は `koma sheet`、レイアウトの保存・適用は `koma preset` を使う。
- **Drawer**: 退避は `koma drawer keep <url_or_path>`、一覧と現在 Sheet への再配置は `koma drawer list` / `koma drawer place <id>` を使う。
- **Notification**: `koma notification send <body>` で発火元 Koma に紐づく通知を送り、`list` / `read` / `unread` で管理する。
- **Status**: OSC 7501 でプログラムが報告する進行状態（`idle` / `working` / `blocked` / `done` / `error`）を `koma status list` で確認し、`koma status wait --koma <id>` で状態遷移（既定: `done,blocked,error`）を待機する。

## 別 Workspace への接続

- 稼働中 Workspace の確認: `koma workspace list --json`
- 別 Profile / Private Workspace の起動: `koma private` / `koma profile open <name>` / `koma profile new <name>` は起動完了を待って `.socket` を返す。対象操作時は `--socket <path>` または `KOMA_SOCKET` に渡す。
