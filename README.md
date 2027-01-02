# Koma

Koma は、ターミナルと Web ページを同じキャンバスに並べて使うアプリです。
ターミナルや Web ページを表示する各パネルを **Koma** と呼び、それらを **Sheet** にまとめて切り替えられます。

## インストール（macOS Apple Silicon）

[GitHub Releases](https://github.com/nekonata-team/koma/releases) から `Koma-<version>-arm64.zip` をダウンロードして展開し、`Koma.app` を `アプリケーション` フォルダへ入れてください。
CLI（`koma`）は `Koma.app/Contents/Resources/koma` に同梱されています。

### Nix Flakes（`aarch64-darwin`）

```nix
# flake.nix
inputs.koma.url = "github:nekonata-team/koma";
```

```nix
# nix-darwin（Home Manager では home.packages）
environment.systemPackages = [
  inputs.koma.packages.aarch64-darwin.default
];
```

Home Manager で `programs.koma.settings` を指定すると、Koma の設定を Nix で管理できます。

```nix
{
  imports = [ inputs.koma.homeModules.koma ];
  programs.koma = {
    enable = true;
    settings.aliases.zmx = ":terminal ~ zmx attach {}";
  };
}
```

## 基本操作

| 操作 | キー |
| --- | --- |
| Palette を開く | `Cmd+T` |
| ターミナルを開く | `Cmd+Shift+T` |
| ターミナルの HTTP(S) リンクを既定ブラウザで開く | `Cmd+クリック` |
| Web Koma の URL を編集 | `Cmd+L` |
| 隣の Koma に移動 | `Cmd+Opt+←` / `Cmd+Opt+→` |
| 前後の Sheet に移動 | `Cmd+Opt+↑` / `Cmd+Opt+↓` |
| Koma を左右に並べ替え | `Cmd+Opt+Shift+←` / `Cmd+Opt+Shift+→` |
| Koma を前後の Sheet へ移動 | `Cmd+Opt+Shift+↑` / `Cmd+Opt+Shift+↓` |
| Overview で全体を見渡す | `Cmd+Shift+O` |
| Sheet 一覧を開閉する | `Cmd+Shift+S` |
| 表示を拡大・縮小 | `Cmd+=` / `Cmd+-` |
| 表示倍率をリセット | `Cmd+0` |
| Koma を閉じる | `Cmd+W` |
| Koma Mode に入る／抜ける | `Ctrl+,` |

macOS 以外では `Cmd` を `Ctrl`、`Opt` を `Alt` に読み替えてください。

Palette から URL を開いたり、既存の Koma を探したりできます。
PDF、画像、テキストなどのローカルファイルは、Palette または Web の URL 編集欄に絶対パスを入力して開けます。
ファイル名に `#` や `%` を含む場合も、パスはそのまま入力してください。
`>` を入力すると、複製や Sheet プリセットの保存などのコマンドに絞り込めます。

Koma Mode では `h` / `l` で隣の Koma にフォーカスを移し、`j` / `k` で Sheet を切り替えます。
`Esc` でターミナルや Web ページへの入力に戻ります。
`a` で Koma を Drawer に退避し、`Tab` で Drawer を開けます。

Koma の上でトラックパッドをピンチすると、Terminal は文字サイズが変わり、Web はページのレイアウトを保ったままポインタ付近を拡大・縮小します。
Koma の枠は変わりません。
キー操作ではフォーカス中の Terminal の文字サイズ、または Web のページ全体の表示倍率が変わります。
Web はキーで倍率を変えると再レイアウトし、`Cmd+0` でページズームとピンチの両方が元に戻ります。

Palette の `> Reopen closed Koma` または Koma Mode の `u` で、閉じた Koma を開き直せます。
端末の起動コマンドが `terminal.session_prefixes` に一致する場合は、同じコマンドを実行して zmx などのセッションに接続します。
それ以外の端末は最後に保存した作業ディレクトリで新しいシェルを開きます。
Web Koma は最後に保存した URL を開きます。
閉じた Koma の履歴はアプリ終了時に消えます。

アプリの再起動時は、選択中の Sheet の Web Koma だけを読み込みます。
ほかの Sheet は初めて開いたときに読み込みます。先に CLI で Web Koma を操作すると、そのページだけを読み込みます。
読み込むまではページからの通知や音声はありません。一度読み込んだページは Sheet を切り替えても動作を続けます。

### サイトの権限

Web Koma のヘッダ右端にある `⋯` から、URL の編集やコピー、ページの再読み込みなどができます。
キャッシュを使わずに再読み込みするには、`⋯` → `Reload Ignoring Cache` を選びます。
`⋯` → `Site Permissions` で、表示中のサイトに許可または拒否した権限を確認できます。
項目の `Reset to Ask` を選ぶと、次回その権限が必要になったときに再び確認します。
進行中の通話や画面共有は停止しません。

### Profile の作成と切り替え

Palette の `> New Profile` で空の Workspace を作り、`> Switch Profile` で別の Workspace を開けます。
切り替え前の Workspace は開いたままです。
既定の Profile は `Default` で、Profile ごとのレイアウトとブラウザデータは `~/.local/state/koma/profiles/` に保存されます（保存ルートは `KOMA_STATE_DIR` で変更できます）。
`> New private workspace` で開いた Workspace は、終了後に復元されません。

### macOS でデフォルトのブラウザにする

Palette の `> Show default browser` で、現在の既定ブラウザを確認できます。
Koma.app で `> Set as default browser` を選び、macOS の確認画面で変更を許可します。
`just run` で起動した開発版では、現在の既定ブラウザの確認だけができます。
別のブラウザに戻すには、macOS の「システム設定」→「デスクトップと Dock」→「デフォルトのウェブブラウザ」で選び直します。

他のアプリから開いた Web リンクは、新しい Web Koma に表示されます。
Koma が起動していなければ Default Profile の復元先 Sheet、起動済みならリンクを受け取ったウィンドウの選択中の Sheet に追加します。

### Web ページからの通知

開いている Web Koma からの通知は、その Profile の通知一覧に入ります。
別の Sheet にある Web Koma の通知も一覧に入り、Koma のウィンドウを操作中はトーストにも表示されます。
通知一覧は Koma Mode の `m` で開き、通知を選んで `Enter` を押すと送信元の Web Koma に戻ります。

サイトごとの許可操作は不要です。
対象は、開いているページ自身が送る通知です。バックグラウンドの Service Worker や Web Push は対象外で、OS の通知センターにも表示されません。

## 設定

設定を変えるには、`~/.config/koma/config.toml` を編集します。
設定ファイルの場所は `KOMA_CONFIG` で変更できます。
保存後、Palette の `> Reload config` で読み直せます。
起動中のすべての Workspace に反映するには、`koma settings reload --all` を実行します。

```toml
[layout]
gap = 8

[aliases]
repo = ":terminal ~/projects"
zmx = ":terminal ~ zmx attach {}"
zmx-new = ":terminal ~ zmx attach {profile_id}-{sheet_id}-{koma_id}"
ns = ":run koma sheet new --focus '{}'"                                      # 名前付きで新しい Sheet を作成して移動
copy-urls = ":run koma list --json | jq -r '.komas[].url // empty' | pbcopy" # シート内の全 URL をコピー（macOS）
resize-all = ":run koma resize --all --width {}"                              # シート内の全 Koma を一括リサイズ

[terminal]
session_prefixes = ["zmx attach "]        # 開き直しで再接続し、複製時は名前に -2、-3 などを付ける
session_list_command = "zmx list --short" # 使用中の外部セッション名を避ける（1行に1件）

[keybindings.global]
"mod+shift+t" = ":zmx-new"
"alt+left" = "focus_prev_koma"
"alt+right" = "focus_next_koma"
"alt+up" = "prev_sheet"
"alt+down" = "next_sheet"
"alt+shift+left" = "move_prev_koma"
"alt+shift+right" = "move_next_koma"
"alt+shift+up" = "move_prev_sheet"
"alt+shift+down" = "move_next_sheet"

[keybindings.koma]
"y" = "duplicate_koma"
```

zmx が入っていれば、Palette に `:zmx work` と入力してセッションを開け、`Cmd+Shift+T` で新しい zmx セッションを直接開けます。
Koma Mode の `y` でその端末を複製すると、使用中の名前を避けて `work-2` などの名前を付けます。

設定項目の既定値、有効な値、Ghostty 設定の読み込み方は [設定リファレンス](./docs/configuration.md) を参照してください。

## CLI と自動化

CLI を PATH に置いている場合は、アプリの起動中に `koma` コマンドを使えます。
`koma profile list` で Profile を一覧表示し、`koma profile open work` で既存の `work` を開けます。
`koma workspace list` は、接続できる Workspace とそのソケットパスを一覧表示します。
Private Workspace も個別に表示されます。選んだパスを `koma --socket "$socket" sheet list` のように渡すと、その Workspace を操作できます。
スクリプトでは `koma workspace list --json` の `workspaces` 配列から `id`、`is_private`、`socket` を取得できます。
コマンドの一覧は `koma --help`、個別の使い方は `koma web script --help` のように確認できます。

### エージェントスキルをインストールする

コーディングエージェントから Koma を操作するためのスキルは、Palette の `> Install Koma skill` から導入・更新できます（新しい Terminal Koma が開き、対話形式でインストールを進めます）。

ターミナルから直接実行する場合は以下を実行してください。

```sh
npx --yes skills@latest add nekonata-team/koma --skill koma --global
```

### MCP で接続する

Koma を起動したマシンで `koma mcp --http` を実行し、MCP クライアントに `http://127.0.0.1:55662/mcp` を登録します。
クライアントは MCP `2026-07-28` または `2025-11-25` の Streamable HTTP に対応している必要があります。
利用できるツールと引数は、接続後に MCP クライアントで確認できます。

接続先の Workspace を選ぶには `koma workspace list` でソケットパスを確認し、`--socket` で指定します。
待ち受けポートは `--port` で変更できます。別マシンのクライアントからは、クライアント側で以下を実行してから同じ URL に接続します。

```sh
ssh -N -L 127.0.0.1:55662:127.0.0.1:55662 user@koma-host
```

MCP サーバーはループバックで待ち受けます。接続できるローカルプロセスはページと端末の内容を読めるため、信頼できる環境で実行してください。

`koma mcp --http --enable-unsafe-tools` を使うと、接続したクライアントが Sheet や Koma を作成し、ホスト上で任意のコードやコマンドを実行できます。接続元を信頼できる場合に限って使ってください。

### Web Koma のスクリプト実行

`koma web script --koma koma-3 task.mjs` は、開いている Web Koma で Node.js のモジュールを実行します。
Node.js 20 以上が必要です。`playwright-core`（1.60 以上）は初回実行時に `npm` でキャッシュ（`~/.cache/koma/web-script`）へ自動導入されます（オフライン環境では `KOMA_PLAYWRIGHT_CORE` に導入済みパスを指定できます）。
Playwright 用ブラウザの追加インストールは不要です。

```js
// task.mjs
export default async ({ snapshot }) => {
  return await snapshot();
};
```

戻り値は標準出力に JSON で出力し、`console` のログは標準エラー出力に送ります。
スクリプトは CLI を実行したユーザーの権限で動きます。

`koma web eval` には JavaScript 式を渡してください。
`Promise` の完了を待つ処理には `koma web script` を使えます。

同梱コードの出典とライセンスは [依存ライブラリの出典](./docs/development.md#依存ライブラリの出典) を参照してください。
