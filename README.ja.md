# LZ Editor

**[English](README.md) | [日本語](README.ja.md)**

**Linux（Ubuntu / Raspberry Pi OS）向けに Rust で作成した、往年の VZ Editor 風・超軽量ネイティブ GUI テキストエディタ＆2画面ファイラー。**

---

## スクリーンショット

### エディタ画面

![LZ Editor - エディタ画面](docs/screenshots/editor.png)

<!-- 2画面ファイラーのスクリーンショット: docs/screenshots/filer.png を追加してコメントアウトを解除
### 2画面ファイラー

![LZ Editor - 2画面ファイラー](docs/screenshots/filer.png)
-->

---

## 開発の動機

Linux 向けの VZ Editor クローンとしては、これまでにも `ne` や `n8` といった優れたコマンドベース（TUI）の実装が存在します。しかし、現代の Linux デスクトップ環境（GNOME / Wayland / X11）のターミナル上でこれらを動かそうとすると、以下のような課題に直面します。

- 端末エミュレータ側が `F1`（ヘルプ）や `F10`（メニュー）、`Ctrl+S`（フロー制御）などのキーを奪ってしまう
- 日本語入力（Fcitx5 などの IME）のインライン変換や候補ウィンドウ表示が端末の仕様に左右される

そこで **LZ Editor** は、ターミナルの制約から解放された**「単一バイナリで瞬間起動するネイティブ GUI アプリ（Rust + egui）」**として設計しました。往年の VZ Editor が持っていたダイヤモンドカーソルや 2 画面ファイラー、複数バッファ切替の軽快な操作感を、現代のデスクトップ環境でそのまま再現することを目指しています。

---

## 主な特徴

- **単一バイナリ・瞬間起動**  
  Rust + `eframe`（`egui` / OpenGL / Wayland & X11）で構築。約 5 MB のコンパクトな単一バイナリ（`lz`）として動作します。
- **往年の PC-98・VZ 風デザイン**  
  深い紺色（`#081838`）の背景に視認性の高い白・シアンの等幅フォント、行番号、改行（`↵`）・`[EOF]` マーカー、上部ステータスバー、キーボード・マウス両対応の 2 ブロック `F1`〜`F10` ファンクションキーガイドバーを備えています。
- **日本語フォント自動読込＆Fcitx5 インライン変換**  
  `fc-match` によりシステム内の日本語等幅フォント（`Noto Sans Mono CJK JP`、`IPAGothic`、`VL Gothic` 等）を自動検出し、文字化け・豆腐表示を防ぎます。Fcitx5 でのインライン変換表示およびカーソル位置追従の変換候補表示に対応しています。
- **VZ 互換キーバインド**  
  ダイヤモンドカーソル（`Ctrl+E/S/D/X`）、単語移動（`Ctrl+A/F`）、2ストロークコマンド（`Ctrl+Q+S/D`、`Ctrl+K+D/Q`）、行削除（`Ctrl+Y`）、1文字削除（`Ctrl+G`）などを標準 GUI ショートカットに優先して実装しています。
- **`ESC` 一発切替の2画面ファイラー**  
  `ESC` キーひとつでエディタと左右独立ディレクトリの 2 画面ファイラー（`[L]` / `[R]`）を瞬時に切り替え。複数ファイルマーク（`Space`）、ソート、コピー・移動・削除・リネーム・新規作成に対応しています。
- **複数バッファ（裏画面）切替**  
  ファイラーから複数ファイルを開き、`Ctrl+W` でシームレスに切り替え可能。バッファごとにカーソル位置・スクロール位置を記憶し、ステータス領域にバッファ一覧を表示します。
- **リアルタイム・フォントサイズ変更 (v0.2.0)**  
  `Ctrl++` / `Ctrl+-` / `Ctrl+0` またはステータスバーの `[-] 16pt [+]` クリックで、エディタ・ファイラー双方の文字サイズをリアルタイムに拡大・縮小・リセット可能。行間・カーソルサイズ・Fcitx5 IME 候補位置も自動で追従します。
- **Markdown 編集・ビュー切替 (v0.2.0)**  
  `Ctrl+P`、`Ctrl+K+V`、`Alt+P`、またはステータスバーの `[EDIT]`/`[VIEW]` クリックで、プレーンテキスト編集と VZ 紺色テーマの Markdown プレビュー（見出し・強調・コードブロック・リスト・チェックボックス・引用・罫線・リンク・テーブル）を瞬時に切り替え可能。ビュー中もキーボードスクロール、`ESC` ファイラー切替、`Ctrl+W` バッファ切替がそのまま使えます。
- **スリム GUI メニューバー・Undo/Redo・クリップボード・動的タイトル表示 (v0.2.0)**  
  VZ キーバインドのフォーカスを奪わないスリムなメニューバー（`ファイル` / `編集` / `ツール` / `About`）を搭載。名前を付けて保存、バッファを閉じる、Undo/Redo、切り取り・コピー・貼り付け、About ダイアログを提供し、ウィンドウタイトルバーにはファイル名・未保存マーク（`*`）・ファイラーの現在ディレクトリをリアルタイム表示します。
- **VZ 風 検索・置換＆ハイライト表示 (v0.3.0)**  
  `Ctrl+Q`→`F`（または `Ctrl+F`）で画面下部に検索バーを表示。インクリメンタルサーチ、大文字・小文字区別（`Aa`）、一致箇所のリアルタイムハイライトとスクロールバー上のヒット位置表示に対応します。検索バーを閉じた後も `Ctrl+L`（`Ctrl+Shift+L`）で連続検索が可能。`Ctrl+Q`→`A`（または `Ctrl+H`）で置換欄を展開し、1件ずつ置換（`Enter`）および Undo 1回で戻せる全置換（`Ctrl+Enter`）を実行できます。GNOME Wayland 環境では Adwaita CSD タイトルバー描画にも対応しています。
- **PC-98 風環境設定・`config.toml` 永続化＆80×24 グリッド自動サイズ計算 (v0.4.0)**  
  PC-98 風の環境設定ダイアログ（`ツール` → `環境設定...`）から基準フォントサイズ、初期グリッド桁数・行数（デフォルト `80×24`）、右端折り返し、改行・空白記号表示を設定でき、`~/.config/lz-editor/config.toml` へ自動保存されます。任意のフォントサイズで `80×24` がちょうど収まる初期ウィンドウサイズを自動計算します。
- **改行記号・全角スペース可視化＆右端折り返し表示 (v0.4.0)**  
  右端折り返し表示、改行記号（`↵`）、空白記号（全角スペース `□` / タブ `›`）の表示をメニューや設定から切り替え可能。折り返しを考慮したカーソル移動、`Home`/`End`、検索ハイライト、Fcitx5 IME 追従に対応しています。
- **`Shift + カーソル` による黄色ハイライト範囲選択 (v0.4.0)**  
  `Shift` + 矢印キー（`←`/`→`/`↑`/`↓`）、`Home`/`End`、`PageUp`/`PageDown`、`Ctrl+Shift+←/→`（単語選択）、`Shift+Click` で、視認性の高い PC-98 風の鮮やかな黄色背景（`#E6D228`）＋濃紺文字で範囲選択できます。選択中のコピー（`Ctrl+C`）・切り取り（`Ctrl+X`）・削除（`BackSpace`/`Delete`）・上書き入力はすべて Undo 1回で復元可能で、未選択時は従来通り `Ctrl+X` が下カーソル移動として動作します。
- **未保存終了確認モーダル＆Wayland ダークテーマ枠の強制同期 (v0.4.0)**  
  未保存バッファがある状態で終了しようとすると、変更済みバッファ一覧を表示する PC-98 風確認モーダル（`[Y]` すべて保存して終了 / `[N]` 保存せず終了 / `[ESC]` キャンセル）を表示します。Wayland / GNOME 環境ではウィンドウ枠・タイトルバーをダークテーマへ強制同期し、濃紺キャンバスと自然に調和させます。
- **Iビームカーソル・マウスドラッグ選択・矩形選択 (v0.4.1)**  
  エディタ本文領域（行番号ガター除外・モーダル表示中は抑止）では I ビームカーソルへ切り替わります。左ドラッグや `Shift+Click` で通常選択、`Alt+ドラッグ`（Linux WM では `Ctrl+Alt+ドラッグ`）や `Alt+Shift+矢印` で表示カラム基準（全角2桁・半角1桁）の矩形（ボックス）選択ができ、選択範囲の `Ctrl+C` / `Ctrl+X` / `Delete` / `BackSpace` も Undo 1回で一括操作できます。
- **`^Q` プレフィックス2ストローク終了・バッファ閉じコマンド (v0.4.2)**  
  `Ctrl+Q` で `^Q-` 待機状態（ステータスバーに表示、`ESC` または未割当キーでキャンセル）に入り、`^Q` → `Q` で終了（常駐モード時はウィンドウ非表示）、`^Q` → `X` で完全終了（未保存確認あり）、`^Q` → `C` で現在のバッファタブを閉じます（最後の1枚を閉じると新規の空バッファになります）。
- **軽量 HTML 印刷機能（`^Q` → `P`） (v0.5.0)**  
  `Ctrl+Q` → `P`（または `ファイル` → `印刷...`）で「ソースコード印刷」（白背景・等幅 `<pre>`・行番号切替可）と「Markdown 整形印刷」（`@media print` 対応）を選択可能。`/tmp/lz-print-<timestamp>.html` を生成して `xdg-open` で開き、`window.print()` によりバイナリ肥大化なしで OS の印刷ダイアログを呼び出します。
- **2重起動防止 IPC＆TSR 常駐モード（`-z` / `--toggle`） (v0.5.0〜v0.5.2)**  
  ユーザー専用の Unix ドメインソケット（`$XDG_RUNTIME_DIR/lz-editor.sock` または `/tmp/lz-editor-$USER.sock`）で単一インスタンスを制御し、2回目以降の起動時は既存プロセスへ `OPEN` / `SHOW` / `TOGGLE` を転送して即座に終了します。`lz -z`（`--daemon`）で Pure Rust 製 `ksni` システムトレイアイコン付きバックグラウンド常駐待機ができ、`lz --toggle` でいつでも表示・非表示を切り替えられます。
- **VZ 互換マクロエンジン（`MacroVm` / `EditorBridge`）＆本家 `GAME.DEF` 無改造動作 (v0.6.0)**  
  クリーンルーム実装の VZ マクロ字句解析・AST・再帰下降パーサ・ノンブロッキングコルーチン VM（`MacroVm`）を搭載。Shift-JIS（CP932＋PC-98 罫線）および UTF-8 の `.DEF` ファイルを自動判別し、16ビット符号付き演算、システム変数＆退避スタック（`mr[`/`du]`）、制御構文（`?`/`??`/`?.`、ループ、`>?{}`/`>!{}`、`&nn`/`&q` サブルーチン、`>>`/`>+n`/`>^` ジャンプ）、ポップアップメニュー（`!nn`）、ノンブロッキング待機・キー入力（`&w`/`&k`）、`&m` メッセージ表示、DOS 時刻互換（`&i($21)`）をサポート。CJK 表示幅（`width_cjk`）合わせにより、往年の名作 **`GAME.DEF`（テトリス）** を無改造のまま動作させられます。
- **本家 `VZ.DEF`（`* C` / `* F` / `* O`）フル連携・自動読込＆Shift-JIS 保存対応 (v0.6.1)**  
  `* C`（コマンドキー・ラベル定義と `!01`〜`!03` ポップアップメニューの頭文字選択）、`* F`（`Shift` 切替・クリック対応の 10 分割 VZ ファンクションキーガイドバー）、`* O`（`Ta`→`ht`、`Dl`、`Dc`、`Dt`、`De`、`Ei`、`RO`→`ro` の初期オプション同期）をパース。`-d` 未指定時に `~/.config/lz-editor/VZ.DEF` や `config.toml` の `[macro] def_files` を自動読み込みし、Shift-JIS（CP932）の `.DEF` やテキストファイルを編集・上書き保存する際も元の文字コードと改行コードを維持します。

---

## キーバインド・マウス操作

### エディタ画面

| キー・マウス | 機能 |
| :--- | :--- |
| `Ctrl+E` / `S` / `D` / `X` | ダイヤモンドカーソル移動（ビュー時は上下スクロール、選択中は `Ctrl+X` で切取） |
| `Shift` + `↑`/`↓`/`←`/`→` / `Home` / `End` / `PgUp` / `PgDn` | 通常範囲選択の拡張・縮小（黄色ハイライト表示） |
| 左ドラッグ / `Shift` + クリック | マウスドラッグ通常範囲選択 / 範囲拡張 |
| `Alt` + 左ドラッグ（`Ctrl+Alt` + 左ドラッグ）/ `Alt+Shift` + `↑`/`↓`/`←`/`→` | 表示カラム基準の矩形選択（ボックス選択） |
| `Ctrl+Shift+←` / `→` | 単語単位の範囲選択 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | 選択範囲のコピー / 切り取り / 貼り付け（通常・矩形選択対応） |
| `Ctrl+A` / `Ctrl+←` / `Ctrl+→` / `F7` / `F8` | 単語単位の左・右移動（日本語・英数対応） |
| `Ctrl+Q` → `S` / `D`（`F4` / `F5` / `Home` / `End`） | 行頭・行末移動 |
| `Ctrl+Q` → `R` / `Ctrl+Home` | ファイル先頭移動 |
| `Ctrl+Q` → `Ctrl+C` / `Ctrl+End` | ファイル末尾移動 |
| `Ctrl+R` / `PageUp` / `PageDown` | ページ上下移動・スクロール |
| `Ctrl+Q` → `F` / `Ctrl+F` | 画面下部に検索バー表示（`Enter`: 次 / `Shift+Enter`: 前） |
| `Ctrl+L`（`Ctrl+Shift+L`） | 連続検索（次を検索 / 前を検索） |
| `Ctrl+Q` → `A` / `Ctrl+H` | 検索・置換バー表示（`Enter`: 1件置換 / `Ctrl+Enter`: 全置換） |
| `Ctrl+Y` / `F6` | 現在行の削除 |
| `Ctrl+G` / `Delete` | カーソル位置の1文字削除（選択中は通常・矩形一括削除） |
| `BackSpace` | 前1文字削除（選択中は通常・矩形一括削除） |
| `Ctrl+W`（`Ctrl+Shift+W`） | 複数バッファ（裏画面）切替 |
| `Ctrl+P` / `Ctrl+K` → `V` / `Alt+P` | Markdown 編集 / ビュー（プレビュー）切替 |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | フォントサイズ拡大・縮小・リセット |
| `Ctrl+K` → `D` / `F10` | 上書き保存 / 名前を付けて保存 |
| `Ctrl+Q` → `P` | 印刷モード選択（ソースコード印刷 / Markdown 整形印刷） |
| `Ctrl+Q` → `C` / `Ctrl+K` → `Q` | 現在のバッファ（タブ）を1枚閉じる（未保存時は確認、最後の1枚は空の新規バッファ） |
| `Ctrl+Q` → `Q` | アプリケーション終了（常駐モード ON 時はウィンドウ非表示待機） |
| `Ctrl+Q` → `X` | アプリケーション完全終了（常駐モード時も未保存確認のうえ終了） |
| `ESC` / `F9` | 2画面ファイラーへ切替（検索バー表示中・`^Q-` 待機中はキャンセル優先） |
| `F1` | キーバインドヘルプ表示 |
| `F2` / `F3` | 新規バッファ / ファイルを開く |

### 2画面ファイラー画面

| キー・マウス | 機能 |
| :--- | :--- |
| `Ctrl+E` / `Ctrl+X`（`↑` / `↓`） | ファイルカーソル移動 |
| `PageUp`（`Ctrl+R`）/ `PageDown` / `Home` / `End` | ページ上下・先頭・末尾移動 |
| `Tab` | 左右ペイン（アクティブ窓）トグル切替 |
| `Ctrl+S` / `Ctrl+D`（`←` / `→`） | 左窓 / 右窓へアクティブ切替 |
| `Enter` / `Ctrl+M` / ダブルクリック | フォルダ移動 / ファイルを新規バッファで開く |
| `BackSpace` / `Ctrl+H` | 親ディレクトリへ移動（`..`） |
| `Space` | ファイルマーク（複数選択・反転表示） |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | フォントサイズ拡大・縮小・リセット |
| `F2` / `F3` / `F7` | リネーム / 新規ファイル作成 / フォルダ作成 |
| `F4` / `F5` / `F6` | 反対側窓へコピー / 移動 / 削除 |
| `F8` | ソート順切替（名前・更新・サイズ・拡張子） |
| `ESC` / `F9` | エディタ画面へ戻る |
| `Ctrl+Q` → `P` | 印刷モード選択ダイアログを開く |
| `Ctrl+Q` → `C` | 現在のバッファを1枚閉じる |
| `Ctrl+Q` → `Q` | アプリケーション終了（常駐モード ON 時はウィンドウ非表示待機） |
| `Ctrl+Q` → `X` / `F10` | アプリ完全終了（未保存時は確認） |

---

## 使い方・コマンドラインオプション

| オプション | 機能 |
| :--- | :--- |
| `lz [FILE...]` | ファイルを指定して起動（すでに起動中なら既存プロセスへ渡して表示） |
| `lz -d <FILE.def>` / `--def <FILE.def>` / `lz <FILE.def>` | VZ `.DEF` マクロ・ポップアップメニュー定義ファイルを読み込み（Shift-JIS / UTF-8 自動判別） |
| `lz +<Macro>` / `lz +<num>` | 起動時に指定したマクロ名またはマクロ番号を自動実行（例：`+Game` / `+1`） |
| `lz -r` / `lz --read-only` | 読み取り専用モードで起動（`GAME.DEF` 等のマクロ実行時に便利） |
| `lz -z` / `lz --daemon` | ウィンドウ非表示のままバックグラウンド常駐（TSR）待機で起動 |
| `lz --toggle` | 起動中ならウィンドウの表示／非表示を切替、未起動なら通常表示で起動 |
| `lz -h` / `lz --help` | コマンドラインオプションのヘルプを表示 |
| `lz -V` / `lz --version` | バージョン情報を表示 |

```bash
# 例：本家 VZ の GAME.DEF（テトリス）を無改造のまま CLI から起動
lz -r -d /path/to/GAME.DEF +Game

# またはマクロ番号で指定
lz -r /path/to/GAME.DEF +1
```

### 本家 `VZ.DEF` の導入と自動読み込み

公式リポジトリ [`vcraftjp/VZEditor`](https://github.com/vcraftjp/VZEditor) から本家 `VZ.DEF` を取得し、`~/.config/lz-editor/VZ.DEF` へ配置するだけで、次回起動時から自動的に `* C`・`* F`・`* O`・`* M`・`* P` が読み込まれます。

```bash
mkdir -p ~/.config/lz-editor && curl -fL https://raw.githubusercontent.com/vcraftjp/VZEditor/main/VZ157/VZ.DEF -o ~/.config/lz-editor/VZ.DEF
```

- **`-d` 未指定時の検索順序**:
  1. `config.toml` の `[macro] def_files = [...]`（または `def_file = "..."`）で指定されたパス（先頭 `~/` 展開対応）
  2. カレントディレクトリの `./VZ.DEF`
  3. `~/.config/lz-editor/VZ.DEF`（`$XDG_CONFIG_HOME/lz-editor/VZ.DEF`）
  - `-d <FILE.def>` を明示指定した場合は CLI 指定が最優先されます。いずれの `.def` も存在しない場合は、組み込み設定のまま起動します。
- **使い方**:
  - 配置後にそのまま `lz` を起動すると、画面下部に `* F` 定義の 10 分割ファンクションキーガイドバー（`F1`〜`F10`、`Shift` 押下中は 2 行目ラベルへ切替）が表示され、クリックまたはキー操作でポップアップメニュー（`!01` ファイルメニュー等）やマクロを呼び出せます。
  - `VZ.DEF`（Shift-JIS / CP932）自体を `lz ~/.config/lz-editor/VZ.DEF` のように通常ファイルとして開いて編集・上書き保存しても、元の文字コード（`Shift_JIS`）と改行コード（`CRLF`）を維持したまま書き戻されます。

### 常駐モード（`lz -z`）とログイン時自動起動

`lz -z` でシステムトレイに常駐させておくと、常駐プロセスが Unix ドメインソケットで待機するため、2回目以降の `lz` 起動や外部からのファイルオープン（`lz <file>`）が単一インスタンス IPC 経由で高速に動作します。ウィンドウを閉じても（`^Q` → `Q` や `×` ボタン）バッファを保持したままバックグラウンド待機でき、`^Q` → `X` またはトレイメニューの終了で完全終了します。

デスクトップへのログイン時に常駐モードで自動起動するには、以下のワンライナーで `~/.config/autostart/lz-editor.desktop` を作成します（`cargo install` や手動配置などで `/usr/bin/lz` 以外にインストールした場合は、`Exec=` のパスを適宜変更してください）。

```bash
mkdir -p ~/.config/autostart && cat << 'EOF' > ~/.config/autostart/lz-editor.desktop
[Desktop Entry]
Type=Application
Name=LZ Editor (Resident)
Comment=Start LZ Editor in TSR resident mode
Exec=/usr/bin/lz -z
Icon=lz-editor
Terminal=false
X-GNOME-Autostart-enabled=true
EOF
```

> **補足（GNOME 環境）**: トップバーにシステムトレイアイコンが表示されない場合は、`gnome-shell-extension-appindicator`（AppIndicator 拡張機能）を導入・有効化してください。

---

## インストール方法

`x86_64` / `aarch64` 向けのパッケージ（`.deb` / `.rpm`）および単一バイナリを [GitHub Releases](https://github.com/TouryuTamane/lz-editor/releases) からダウンロードできます。

### Debian / Ubuntu / Raspberry Pi OS（`.deb`）

`.deb` パッケージをインストールすると `/usr/bin/lz` に配置され、アプリメニュー（デスクトップランチャー・アイコン）にも自動登録されます。

```bash
# x86_64 (amd64)
sudo apt install ./lz-editor_*_amd64.deb

# Raspberry Pi OS / ARM64 (arm64)
sudo apt install ./lz-editor_*_arm64.deb
```

### Fedora / RHEL / Rocky Linux / AlmaLinux（`.rpm`）

```bash
# x86_64
sudo dnf install ./lz-editor-*.x86_64.rpm

# ARM64 (aarch64)
sudo dnf install ./lz-editor-*.aarch64.rpm
```

### 単一バイナリ

```bash
# x86_64 の例（ARM64 / Raspberry Pi では lz-linux-aarch64 を使用）
chmod +x lz-linux-x86_64
sudo mv lz-linux-x86_64 /usr/local/bin/lz
lz
```

### Cargo（`cargo install`）

Rust ツールチェーンが導入済みであれば、GitHub リポジトリから直接インストールすることもできます。

```bash
cargo install --git https://github.com/TouryuTamane/lz-editor.git
```

---

## 動作環境とビルド

### 前提環境

- Linux デスクトップ環境（**Raspberry Pi OS / Debian Trixie**・**Ubuntu GNOME**、Wayland / X11 で動作確認済み）
- Rust ツールチェーン（`rustc` / `cargo`、[rustup.rs](https://rustup.rs/) から導入）※ソースからビルド・`cargo install` する場合のみ必要
- 日本語等幅フォント（`fonts-noto-cjk`、`fonts-ipafont-gothic`、`fonts-vlgothic` など）
- 任意：`zenity` または `kdialog`（OS ネイティブの保存・開くダイアログに使用。未導入時は内蔵のインラインパス入力へフォールバック）

### ソースからビルド

```bash
git clone https://github.com/TouryuTamane/lz-editor.git
cd lz-editor

# テスト実行
cargo test

# リリースビルド
cargo build --release
cp target/release/lz ./lz

# 起動
./lz
./lz examples/welcome_ja.txt
```

### デスクトップ環境別の注意点（システムトレイ＆日本語入力）

常駐モード（`lz -z` / `--daemon`）のシステムトレイアイコン（StatusNotifierItem）および日本語入力（Fcitx5）の動作は、お使いのデスクトップ環境によって以下の違いがあります。

- **KDE Plasma（Wayland / X11）**  
  StatusNotifierItem（システムトレイ）および Fcitx5 の Kimpanel（KDE 通知連携）の双方を標準でネイティブサポートしているため、追加の拡張機能なしでそのまま動作します。
- **Ubuntu（標準 GNOME）**  
  AppIndicator 拡張機能が初期状態で有効化されているため、`lz -z` のシステムトレイアイコンがそのまま表示されます。
- **素の GNOME（Debian / Fedora / Arch 等）**  
  初期状態ではトレイアイコン表示用の拡張機能が入っていないため、トレイアイコンを表示するには **`gnome-shell-extension-appindicator`**（**AppIndicator and KStatusNotifierItem Support**）拡張機能の導入・有効化が必要です（拡張機能がない環境でも `lz --toggle` コマンドによる呼び出し・切替は利用可能です）。また、IBus ではなく Fcitx5 を使う場合は **`Input Method Panel`**（kimpanel）拡張機能を入れると変換候補がカーソル位置に追従します。

---

## ロードマップ / 今後の予定

### 実装済み（〜 v0.6.1）

- [x] **v0.1.0**: VZ 風エディタ GUI コア、日本語フォント自動読込、Fcitx5 インライン IME、VZ ダイヤモンドカーソル＆基本編集キーバインド、保存／開く
- [x] **v0.1.1**: `ESC` 一発切替の 2 画面ファイラー（コピー・移動・削除・リネーム・フォルダ作成・マーク・ソート）、`Ctrl+W` 複数バッファ切替、`.deb` / `.rpm` パッケージング
- [x] **v0.2.0**: リアルタイムフォントサイズ変更（`Ctrl++`/`-`/`0`）、Markdown 編集／ビュー切替（`Ctrl+P` / `Ctrl+K+V` / `Alt+P`）、VZ 操作を阻害しないスリム GUI メニューバー、Undo/Redo、クリップボード連携、動的ウィンドウタイトルバー
- [x] **v0.3.0**: VZ 風検索・置換バー（`Ctrl+Q+F` / `Ctrl+F`、`Ctrl+L`、`Ctrl+Q+A` / `Ctrl+H`）、リアルタイム一致ハイライト、1件置換・一括置換、GNOME Wayland Adwaita CSD タイトルバー描画
- [x] **v0.4.0**: PC-98 風環境設定ダイアログ＆`~/.config/lz-editor/config.toml` 永続化、`80×24` グリッド自動ウィンドウサイズ計算、改行（`↵`）・全角スペース（`□`）・タブ（`›`）可視化＆右端折り返し表示、`Shift + カーソル` の黄色ハイライト範囲選択、未保存終了・閉じ確認モーダル、Wayland ダークテーマ枠の強制同期
- [x] **v0.4.1**: エディタ本文の I ビームカーソル（モーダル時は抑止）、マウスドラッグ＆`Shift+Click` 範囲選択、表示カラム基準の矩形選択（`Alt+ドラッグ` / `Ctrl+Alt+ドラッグ` / `Alt+Shift+矢印`）と単一 Undo 一括コピー・切取・削除
- [x] **v0.4.2**: `^Q` プレフィックス 2 ストロークコマンド（`^Q-` ステータス表示、`^Q Q` 終了、`^Q X` 完全終了、`^Q C` バッファ閉じと未保存確認・空バッファ初期化）
- [x] **v0.5.0**: 軽量 HTML 印刷（`^Q P`：ソースコード印刷／Markdown 整形印刷、`xdg-open`＋`window.print()`）、Unix ドメインソケット単一インスタンス IPC、TSR 常駐モード（`config.toml`＆設定チェックボックス、`[常駐]` タイトル、`^Q Q`/`×` 非表示待機、`^Q X` 完全終了）、CLI スイッチ（`-z`/`--daemon`、`--toggle`）
- [x] **v0.5.1**: Wayland / GNOME における TSR 常駐モード起動時の非表示処理・終了ガード改善
- [x] **v0.5.2**: Pure Rust 製 `ksni` Linux システムトレイアイコン＆メニュー（表示切替／新規バッファ／終了）、ヘッドレス親デーモン＋`--gui-child` 子プロセス分離とアトミックセッション引き継ぎによる Wayland / GNOME 前面復帰の安定化、完全終了時の D-Bus トレイ即時クリーンアップ
- [x] **v0.6.0**: クリーンルーム VZ 互換マクロエンジン（Shift-JIS / UTF-8 `.DEF` デコーダ、字句解析・AST・再帰下降パーサ、ノンブロッキングコルーチン `MacroVm`、`EditorBridge` / `BufferMacroState` 分離）、マクロ起動 CLI オプション（`-d`/`--def`、`-r`/`--read-only`、`+Macro`/`+num`）、CJK セル幅（`width_cjk`）合わせ、本家 **`GAME.DEF`** の無改造動作
- [x] **v0.6.1**: 本家 `VZ.DEF` の `* C` / `* F` / `* O` フル統合（コマンドラベル、`Shift` 切替対応 10 分割ファンクションキーガイドバー、初期オプション同期）、アプリ層マクロコマンド＆`&g`/`&a` 対話プロンプト、`~/.config/lz-editor/VZ.DEF`＆`config.toml` `def_files` 自動読み込み、Shift-JIS（CP932）読込・編集・保存ラウンドトリップ

### 今後の予定

- [ ] **タブ切り替えによる複数バッファの視覚表示** — クリック切替・未保存インジケータ付きバッファタブバー
- [ ] **正規表現検索・一括置換の強化** — 正規表現検索およびキャプチャグループ対応の一括置換
- [ ] **外部フォント `.ttf` / `.otf` の任意指定** — 環境設定および `config.toml` からのカスタムフォントパス指定
- [ ] **簡易キーボードマクロ記録・再生** — キー操作のアドホック記録と再生
- [ ] **Shift_JIS / EUC-JP 文字コード自動判別・変換** — 各種レガシー日本語文字コードの自動判別と変換

---

## ライセンス

[MIT License](LICENSE) © 2026 Touryu Tamane
