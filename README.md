# LZ Editor

**A VZ Editor-inspired, ultra-lightweight native GUI text editor & 2-pane filer for Linux, written in Rust.**  
**Linux（Ubuntu / Raspberry Pi OS）向けに Rust で作成した、往年の VZ Editor 風・超軽量ネイティブ GUI テキストエディタ＆2画面ファイラー。**

---

## Screenshots / スクリーンショット

### Editor Mode / エディタ画面

![LZ Editor - Editor Mode](docs/screenshots/editor.png)

<!-- 2-Pane Filer screenshot: add docs/screenshots/filer.png and uncomment below
### 2-Pane Filer Mode / 2画面ファイラー

![LZ Editor - 2-Pane Filer](docs/screenshots/filer.png)
-->

---

## Why LZ Editor? / 開発の動機

Linux 向けの VZ Editor クローンとしては、これまでにも `ne` や `n8` といった優れたコマンドベース（TUI）の実装が存在します。しかし、現代の Linux デスクトップ環境（GNOME / Wayland / X11）のターミナル上でこれらを動かそうとすると、以下のような課題に直面します。

- 端末エミュレータ側が `F1`（ヘルプ）や `F10`（メニュー）、`Ctrl+S`（フロー制御）などのキーを奪ってしまう
- 日本語入力（Fcitx5 などの IME）のインライン変換や候補ウィンドウ表示が端末の仕様に左右される

そこで **LZ Editor** は、ターミナルの制約から解放された**「単一バイナリで瞬間起動するネイティブ GUI アプリ（Rust + egui）」**として設計しました。往年の VZ Editor が持っていたダイヤモンドカーソルや 2 画面ファイラーの軽快な操作感を、現代のデスクトップ環境でそのまま再現することを目指しています。

### English

There are already excellent terminal-based (TUI) VZ Editor clones for Linux, such as `ne` and `n8`. However, running them inside modern Linux desktop terminal emulators (GNOME / Wayland / X11) comes with recurring friction:

- Terminal emulators often intercept essential VZ keys such as `F1` (Help), `F10` (Menu), and `Ctrl+S` (XOFF flow control).
- Inline Japanese IME conversion (e.g., Fcitx5) and candidate popup positioning depend heavily on terminal emulator quirks.

**LZ Editor** is designed to break free from terminal constraints as a **single-binary, instant-startup native GUI application (Rust + egui)**. It aims to faithfully bring back the snappy feel of the classic VZ Editor—diamond cursor movement, instant `ESC` 2-pane filer, and multi-buffer switching—directly onto modern Linux desktops.

---

## Features / 主な特徴

- **Single Native Binary & Instant Startup / 単一バイナリ・瞬間起動**  
  Built with Rust + `eframe` (`egui` / OpenGL / Wayland & X11). Compiles into a compact ~5 MB standalone binary (`lz`).
- **Classic PC-98 / VZ Editor Aesthetic / 往年の PC-98・VZ 風デザイン**  
  Deep navy (`#081838`) background, crisp white & cyan monospace text, line numbers, newline (`↵`) & `[EOF]` markers, top status bar, and a 2-block `F1`–`F10` function key guide bar (both keyboard & mouse clickable).
- **Japanese Font Auto-Detection & Inline Fcitx5 IME / 日本語フォント自動読込＆Fcitx5 インライン変換**  
  Automatically loads system Japanese monospace fonts (`Noto Sans Mono CJK JP`, `IPAGothic`, `VL Gothic`, etc.) via `fc-match` to prevent tofu/garbled glyphs. Supports inline preedit rendering and cursor-tracking candidate popups with Fcitx5.
- **Authentic VZ Keybindings / VZ 互換キーバインド**  
  Full diamond cursor (`Ctrl+E/S/D/X`), word jump (`Ctrl+A/F`), two-stroke commands (`Ctrl+Q+S/D`, `Ctrl+K+D/Q`), line deletion (`Ctrl+Y`), and character deletion (`Ctrl+G`), overriding standard GUI shortcuts.
- **Instant `ESC` 2-Pane Filer / `ESC` 一発切替の2画面ファイラー**  
  Press `ESC` to switch instantaneously between the editor and a dual-pane file manager (`[L]` / `[R]`) with independent directories, multi-file marking (`Space`), sorting, and file operations (copy, move, delete, rename, create file/folder).
- **Multi-Buffer Switching / 複数バッファ（裏画面）切替**  
  Open multiple files from the filer and cycle through them smoothly with `Ctrl+W`, with per-buffer cursor & scroll memory and a buffer strip in the status area.
- **Real-Time Font Size Scaling / リアルタイム・フォントサイズ変更 (v0.2.0)**  
  Zoom in/out/reset (`Ctrl++` / `Ctrl+-` / `Ctrl+0`, or click `[-] 16pt [+]` in the status bar) across both the editor and 2-pane filer, with automatic line height, cursor sizing, and Fcitx5 IME position tracking.
- **Markdown Edit / View Mode Toggle / Markdown 編集・ビュー切替 (v0.2.0)**  
  Press `Ctrl+P`, `Ctrl+K+V`, `Alt+P`, or click `[EDIT]`/`[VIEW]` in the status bar to switch instantaneously between plain text editing and a VZ-navy-themed Markdown preview (headings, bold/italic/code, framed code blocks, lists/tasks, quotes, rules, links, and tables) while retaining keyboard scrolling, `ESC` filer switching, and `Ctrl+W` buffer switching.
- **Compact GUI Menu Bar, Undo/Redo, Clipboard & Dynamic Title Bar / スリム GUI メニューバー・Undo/Redo・クリップボード・動的タイトル表示 (v0.2.0)**  
  Slim VZ-navy top menu bar (`ファイル` / `編集` / `ツール` / `About`) designed never to steal focus from VZ keybindings, providing Save As, Close Buffer, Undo/Redo history, Cut/Copy/Paste clipboard integration, and an About dialog. The OS window title bar updates live with the current filename, dirty state (`*`), or active 2-pane filer directory.
- **VZ-Style Search & Replace with Live Highlights / VZ 風 検索・置換＆ハイライト表示 (v0.3.0)**  
  Press `Ctrl+Q`→`F` (or `Ctrl+F`) to open the bottom search bar with incremental search, case-sensitivity toggle (`Aa`), and live editor match highlights (plus scrollbar hit ticks). Press `Enter` to find next, `Ctrl+L` (`Ctrl+Shift+L`) for continuous search even after closing the bar, and `Ctrl+Q`→`A` (or `Ctrl+H`) to expand the replace row for one-by-one replace (`Enter`) or atomic Replace All (`Ctrl+Enter`, revertible via Undo). Includes native GNOME Wayland Adwaita CSD window title rendering with live filename and dirty (`*`) indicators.
- **PC-98 Settings Dialog, `config.toml` Persistence & 80×24 Grid Auto-Sizing / PC-98 風環境設定・`config.toml` 永続化＆80×24 グリッド自動サイズ計算 (v0.4.0)**  
  Configure base font size, initial text grid columns/rows (default `80×24`), word wrap, and whitespace/newline markers from the PC-98-styled Settings dialog (`ツール` → `環境設定...`), automatically saved to `~/.config/lz-editor/config.toml`. The initial window size is calculated accurately from the configured character grid so `80×24` fits cleanly at any font size.
- **Newline / Full-Width Space / Tab Visualization & Word Wrap / 改行記号・全角スペース可視化＆右端折り返し表示 (v0.4.0)**  
  Toggle right-edge word wrap (`右端折り返し表示`), newline symbols (`↵`), and whitespace markers (full-width space `□` / tab `›`) from the menu or settings, with wrap-aware cursor movement, `Home`/`End`, search highlighting, and Fcitx5 IME cursor tracking.
- **Yellow-Highlight Range Selection (`Shift + Cursor`) / `Shift + カーソル` による黄色ハイライト範囲選択 (v0.4.0)**  
  Hold `Shift` with arrow keys (`←`/`→`/`↑`/`↓`), `Home`/`End`, `PageUp`/`PageDown`, `Ctrl+Shift+←/→` (word selection), or `Shift+Click` to select text with a high-contrast PC-98 bright yellow background (`#E6D228`) and dark navy text. Supports copy (`Ctrl+C`), cut (`Ctrl+X`), delete (`BackSpace`/`Delete`), and overwrite typing in a single atomic Undo step—while preserving VZ `Ctrl+X` downward movement when nothing is selected.
- **Unsaved Quit Confirmation & Wayland Dark Theme Sync / 未保存終了確認モーダル＆Wayland ダークテーマ枠の強制同期 (v0.4.0)**  
  Closing the window or quitting with unsaved changes opens a PC-98 confirmation modal listing all modified buffers (`[Y]` Save all & quit / `[N]` Quit without saving / `[ESC]` Cancel), and `Ctrl+K+Q` prompts before closing a dirty buffer. Automatically synchronizes the OS window decoration / titlebar to dark theme on Wayland & GNOME so the frame blends seamlessly with the deep navy canvas.
- **I-Beam Cursor, Mouse Drag Selection & Rectangular (Box) Selection / Iビームカーソル・マウスドラッグ選択・矩形選択 (v0.4.1)**  
  Hovering or dragging in the editor text area (excluding the line-number gutter, suppressed while modals are open) switches to an I-beam (`Text`) cursor. Left-drag or `Shift+Click` selects normal text ranges, while `Alt+Drag` (`Ctrl+Alt+Drag` on Linux WMs) or `Alt+Shift+Arrow` enters display-column-based rectangular (box) selection (full-width = 2 cols, half-width = 1 col) with yellow highlight and single-Undo `Ctrl+C` / `Ctrl+X` / `Delete` / `BackSpace` bulk editing.
- **Two-Stroke `^Q` Quit & Buffer-Close Commands / `^Q` プレフィックス2ストローク終了・バッファ閉じコマンド (v0.4.2)**  
  Pressing `Ctrl+Q` enters the `^Q-` prefix waiting state (displayed in the status bar; cancel with `ESC` or any unassigned key): `^Q` → `Q` quits the app (or hides the window in TSR resident mode), `^Q` → `X` performs a full quit (with unsaved confirmation modal), and `^Q` → `C` closes the active buffer tab (prompting on unsaved changes and resetting to a fresh empty `[無題]` buffer when closing the last tab).
- **Lightweight HTML Print (`^Q` → `P`) / 軽量 HTML 印刷機能 (v0.5.0)**  
  Press `Ctrl+Q` → `P` (or `ファイル` → `印刷...`) to choose between **Source Code Print** (clean white-background monospace `<pre>` with toggleable line numbers) and **Markdown Formatted Print** (headings, lists, tasks, tables, quotes, and code blocks with `@media print` CSS). Generates `/tmp/lz-print-<timestamp>.html` and opens it via `xdg-open`, automatically invoking the OS print dialog via `window.print()` with zero binary bloat.
- **Single-Instance Unix Socket IPC & TSR Resident Mode (`-z` / `--toggle`) / 2重起動防止＆TSR常駐モード (v0.5.0)**  
  Uses a per-user Unix domain socket (`$XDG_RUNTIME_DIR/lz-editor.sock` or `/tmp/lz-editor-$USER.sock`) to prevent duplicate instances—subsequent launches forward `OPEN <path>`, `SHOW`, or `TOGGLE` to the running process and exit immediately. Launch hidden in the background with `lz -z` (`--daemon`), toggle visibility anytime with `lz --toggle`, or enable **常駐モード（TSRモード）** in Settings (`config.toml`). When resident mode is ON, the window title displays `[常駐]`, `^Q` → `Q` and the window `×` button hide the window while keeping buffers in memory, and only `^Q` → `X` fully exits (with unsaved confirmation).
- **VZ-Compatible Macro Engine (`MacroVm` / `EditorBridge`) & Unmodified `GAME.DEF` Support / VZ 互換マクロエンジン＆本家 `GAME.DEF` 無改造動作 (v0.6.0)**  
  Clean-room VZ macro lexer, AST, recursive-descent parser, and non-blocking coroutine virtual machine (`MacroVm`) connected to the editor via `EditorBridge`. Automatically decodes Shift-JIS (CP932 + PC-98 box-drawing) and UTF-8 `.DEF` files, and supports 16-bit signed arithmetic, system variables & save stack (`mr[`/`du]`), control flow (`?`/`??`/`?.`, loops, `>?{}`/`>!{}` switches, `&nn`/`&q` subroutines, `>>`/`>+n`/`>^` jumps), pop-up menus (`!nn`), non-blocking timers/key input (`&w`/`&k`), `&m` printf messages, and DOS time shim (`&i($21)`). Runs authentic unmodified VZ `.DEF` macros—including the classic **`GAME.DEF` (Tetris)**—with CJK display-width (`width_cjk`) alignment for `■`/`□`/box-drawing characters.
- **Full `VZ.DEF` (`* C` / `* F` / `* O`) Integration, Auto-Loading & Shift-JIS Save Roundtrip / 本家 `VZ.DEF` フル連携・自動読込＆Shift-JIS 保存対応 (v0.6.1)**  
  Parses `* C` (command keys & labels for `!01`–`!03` pop-up menus with initial-key selection), `* F` (10-split VZ function key guide bar with `Shift` row switching and click dispatch), and `* O` (initial option sync for `Ta`→`ht`, `Dl`, `Dc`, `Dt`, `De`, `Ei`, `RO`→`ro`). Automatically loads `~/.config/lz-editor/VZ.DEF` (or `config.toml` `[macro] def_files`) when `-d` is omitted, and preserves Shift-JIS (CP932) encoding when editing and saving `.DEF` or other legacy Shift-JIS text files.

---

## Keybindings & Mouse Operations / キーバインド・マウス操作

### Editor Mode / エディタ画面

| Key / Mouse / キー・マウス | Action (EN) | 機能 (JA) |
| :--- | :--- | :--- |
| `Ctrl+E` / `S` / `D` / `X` | Diamond cursor Up / Left / Right / Down (`Ctrl+X` cuts when selected) | ダイヤモンドカーソル移動（ビュー時は上下スクロール、選択中は `Ctrl+X` で切取） |
| `Shift` + `↑`/`↓`/`←`/`→` / `Home` / `End` / `PgUp` / `PgDn` | Extend/shrink range selection (yellow highlight) | 通常範囲選択の拡張・縮小（黄色ハイライト表示） |
| Left-drag / `Shift` + Click | Mouse drag range selection / extend selection | マウスドラッグ通常範囲選択 / 範囲拡張 |
| `Alt` + Left-drag (`Ctrl+Alt` + Left-drag) / `Alt+Shift` + `↑`/`↓`/`←`/`→` | Rectangular (box) selection by display column | 表示カラム基準の矩形選択（ボックス選択） |
| `Ctrl+Shift+←` / `→` | Extend range selection by word | 単語単位の範囲選択 |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (supports normal & rectangular selection) | 選択範囲のコピー / 切り取り / 貼り付け（通常・矩形選択対応） |
| `Ctrl+A` / `Ctrl+←` / `Ctrl+→` / `F7` / `F8` | Move word Left / Right (JP & ASCII aware) | 単語単位の左・右移動（日本語・英数対応） |
| `Ctrl+Q` → `S` / `D` (`F4` / `F5` / `Home` / `End`) | Line start / Line end | 行頭・行末移動 |
| `Ctrl+Q` → `R` / `Ctrl+Home` | Jump to document top | ファイル先頭移動 |
| `Ctrl+Q` → `Ctrl+C` / `Ctrl+End` | Jump to document bottom | ファイル末尾移動 |
| `Ctrl+R` / `PageUp` / `PageDown` | Scroll page Up / Down | ページ上下移動・スクロール |
| `Ctrl+Q` → `F` / `Ctrl+F` | Open bottom search bar (`Enter`: next, `Shift+Enter`: prev) | 画面下部に検索バー表示（`Enter`: 次 / `Shift+Enter`: 前） |
| `Ctrl+L` (`Ctrl+Shift+L`) | Repeat search next (previous) | 連続検索（次を検索 / 前を検索） |
| `Ctrl+Q` → `A` / `Ctrl+H` | Open search & replace bar (`Enter`: 1-by-1, `Ctrl+Enter`: Replace All) | 検索・置換バー表示（`Enter`: 1件置換 / `Ctrl+Enter`: 全置換） |
| `Ctrl+Y` / `F6` | Delete current line | 現在行の削除 |
| `Ctrl+G` / `Delete` | Delete character at cursor (or bulk-delete active/box selection) | カーソル位置の1文字削除（選択中は通常/矩形一括削除） |
| `BackSpace` | Delete previous character (or bulk-delete active/box selection) | 前1文字削除（選択中は通常/矩形一括削除） |
| `Ctrl+W` (`Ctrl+Shift+W`) | Switch next (previous) buffer | 複数バッファ（裏画面）切替 |
| `Ctrl+P` / `Ctrl+K` → `V` / `Alt+P` | Toggle Markdown Edit / View mode | Markdown 編集 / ビュー（プレビュー）切替 |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom font size in / out / reset | フォントサイズ拡大・縮小・リセット |
| `Ctrl+K` → `D` / `F10` | Save / Save As dialog | 上書き保存 / 名前を付けて保存 |
| `Ctrl+Q` → `P` | Open Print dialog (Source Code / Markdown formatted print) | 印刷モード選択（ソースコード印刷 / Markdown 整形印刷） |
| `Ctrl+Q` → `C` / `Ctrl+K` → `Q` | Close current buffer tab (unsaved confirmation; last tab resets to empty) | 現在のバッファ（タブ）を1枚閉じる（未保存時は確認、最後の1枚は空の新規バッファ） |
| `Ctrl+Q` → `Q` | Quit application (or hide window in TSR resident mode) | アプリケーション終了（常駐モード ON 時はウィンドウ非表示待機） |
| `Ctrl+Q` → `X` | Full quit application (with unsaved confirmation even in TSR mode) | アプリケーション完全終了（常駐モード時も未保存確認のうえ終了） |
| `ESC` / `F9` | Switch to 2-Pane Filer (closes search bar / cancels `^Q-` first) | 2画面ファイラーへ切替（検索バー表示中・`^Q-` 待機中はキャンセル優先） |
| `F1` | Toggle keybinding help | キーバインドヘルプ表示 |
| `F2` / `F3` | New buffer / Open file dialog | 新規バッファ / ファイルを開く |

### 2-Pane Filer Mode / 2画面ファイラー画面

| Key / Mouse / キー・マウス | Action (EN) | 機能 (JA) |
| :--- | :--- | :--- |
| `Ctrl+E` / `Ctrl+X` (`↑` / `↓`) | Move file cursor Up / Down | ファイルカーソル移動 |
| `PageUp` (`Ctrl+R`) / `PageDown` / `Home` / `End` | Page Up / Page Down / Top / Bottom | ページ上下・先頭・末尾移動 |
| `Tab` | Toggle Left / Right active pane | 左右ペイン（アクティブ窓）トグル切替 |
| `Ctrl+S` / `Ctrl+D` (`←` / `→`) | Focus Left / Right pane | 左窓 / 右窓へアクティブ切替 |
| `Enter` / `Ctrl+M` / Double-click | Enter directory or open file in buffer | フォルダ移動 / ファイルを新規バッファで開く |
| `BackSpace` / `Ctrl+H` | Go to parent directory (`..`) | 親ディレクトリへ移動 |
| `Space` | Toggle file mark & move down | ファイルマーク（複数選択・反転表示） |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom font size in / out / reset | フォントサイズ拡大・縮小・リセット |
| `F2` / `F3` / `F7` | Rename / Create new file / Create folder | リネーム / 新規ファイル作成 / フォルダ作成 |
| `F4` / `F5` / `F6` | Copy / Move (to opposite pane) / Delete | 反対側窓へコピー / 移動 / 削除 |
| `F8` | Cycle sort order (Name / Date / Size / Ext) | ソート順切替（名前・更新・サイズ・拡張子） |
| `ESC` / `F9` | Return to Editor | エディタ画面へ戻る |
| `Ctrl+Q` → `P` | Open Print dialog | 印刷モード選択ダイアログを開く |
| `Ctrl+Q` → `C` | Close current buffer tab | 現在のバッファを1枚閉じる |
| `Ctrl+Q` → `Q` | Quit application (or hide window in TSR resident mode) | アプリケーション終了（常駐モード ON 時はウィンドウ非表示待機） |
| `Ctrl+Q` → `X` / `F10` | Full quit LZ Editor (with unsaved confirmation) | アプリ完全終了（未保存時は確認） |

### CLI Options / コマンドラインオプション

| Option / オプション | Action (EN) | 機能 (JA) |
| :--- | :--- | :--- |
| `lz [FILE...]` | Launch and open file(s); forwards `OPEN` + `SHOW` to existing instance if already running | ファイルを指定して起動（すでに起動中なら既存プロセスへ渡して表示） |
| `lz -d <FILE.def>` / `--def <FILE.def>` / `lz <FILE.def>` | Load VZ `.DEF` macro & pop-up menu definition file(s) (Shift-JIS / UTF-8 auto-detected) | VZ `.DEF` マクロ・ポップアップメニュー定義ファイルを読み込み（Shift-JIS / UTF-8 自動判別） |
| `lz +<Macro>` / `lz +<num>` | Auto-launch a loaded macro by title or macro number on startup (e.g. `+Game`, `+1`) | 起動時に指定したマクロ名またはマクロ番号を自動実行（例：`+Game` / `+1`） |
| `lz -r` / `lz --read-only` | Launch in read-only mode (ideal for running macros such as `GAME.DEF`) | 読み取り専用モードで起動（`GAME.DEF` 等のマクロ実行時に便利） |
| `lz -z` / `lz --daemon` | Start hidden in background TSR resident mode (classic VZ `-z` switch) | ウィンドウ非表示のままバックグラウンド常駐（TSR）待機で起動 |
| `lz --toggle` | Toggle window visibility if running, or launch visibly if not running | 起動中ならウィンドウの表示／非表示を切替、未起動なら通常表示で起動 |
| `lz -h` / `lz --help` | Print CLI usage and exit | コマンドラインオプションのヘルプを表示 |
| `lz -V` / `lz --version` | Print version information and exit | バージョン情報を表示 |

```bash
# Example: Run unmodified classic VZ GAME.DEF (Tetris) directly from CLI
# 例：本家 VZ の GAME.DEF（テトリス）を無改造のまま CLI から起動
lz -r -d /path/to/GAME.DEF +Game
# Or by macro number / またはマクロ番号で指定
lz -r /path/to/GAME.DEF +1
```

### VZ.DEF Setup & Auto-Loading / 本家 `VZ.DEF` の導入と自動読み込み

You can fetch the original `VZ.DEF` from the official [`vcraftjp/VZEditor`](https://github.com/vcraftjp/VZEditor) repository and place it in `~/.config/lz-editor/VZ.DEF` with a single command:  
公式リポジトリ [`vcraftjp/VZEditor`](https://github.com/vcraftjp/VZEditor) から本家 `VZ.DEF` を取得し、`~/.config/lz-editor/VZ.DEF` へ配置するだけで、次回起動時から自動的に `* C`・`* F`・`* O`・`* M`・`* P` が読み込まれます。

```bash
mkdir -p ~/.config/lz-editor && curl -fL https://raw.githubusercontent.com/vcraftjp/VZEditor/main/VZ157/VZ.DEF -o ~/.config/lz-editor/VZ.DEF
```

- **Search Order when `-d` is omitted / `-d` 未指定時の検索順序**:
  1. `config.toml` の `[macro] def_files = [...]`（または `def_file = "..."`）で指定されたパス（先頭 `~/` 展開対応）
  2. カレントディレクトリの `./VZ.DEF`
  3. `~/.config/lz-editor/VZ.DEF`（`$XDG_CONFIG_HOME/lz-editor/VZ.DEF`）
  - `-d <FILE.def>` を明示指定した場合は CLI 指定が最優先されます。いずれの `.def` も存在しない場合は、従来通り組み込み設定のまま起動します。
- **Using `VZ.DEF` / 使い方**:
  - 配置後にそのまま `lz` を起動すると、画面下部に `* F` 定義の 10 分割ファンクションキーガイドバー（`F1`〜`F10`、`Shift` 押下中は 2 行目ラベルへ切替）が表示され、クリックまたはキー操作でポップアップメニュー（`!01` ファイルメニュー等）やマクロを呼び出せます。
  - `VZ.DEF`（Shift-JIS / CP932）自体を `lz ~/.config/lz-editor/VZ.DEF` のように通常ファイルとして開いて編集・上書き保存しても、元の文字コード（`Shift_JIS`）と改行コード（`CRLF`）を維持したまま書き戻されます。

---

## Installation / インストール方法

Prebuilt packages (`.deb`, `.rpm`) and standalone binaries for both `x86_64` and `aarch64` are available on the [GitHub Releases](https://github.com/TouryuTamane/lz-editor/releases) page.  
`x86_64` / `aarch64` 向けのパッケージ（`.deb` / `.rpm`）および単一バイナリを [GitHub Releases](https://github.com/TouryuTamane/lz-editor/releases) からダウンロードできます。

### Debian / Ubuntu / Raspberry Pi OS (`.deb`)

Installing the `.deb` package places `lz` in `/usr/bin/lz` and registers the desktop launcher & icon automatically.  
`.deb` パッケージをインストールすると `/usr/bin/lz` に配置され、アプリメニュー（デスクトップランチャー・アイコン）にも自動登録されます。

```bash
# x86_64 (amd64)
sudo apt install ./lz-editor_*_amd64.deb

# Raspberry Pi OS / ARM64 (arm64)
sudo apt install ./lz-editor_*_arm64.deb
```

### Fedora / RHEL / Rocky Linux / AlmaLinux (`.rpm`)

```bash
# x86_64
sudo dnf install ./lz-editor-*.x86_64.rpm

# ARM64 (aarch64)
sudo dnf install ./lz-editor-*.aarch64.rpm
```

### Standalone Binary / 単一バイナリ

```bash
# Example for x86_64 (use lz-linux-aarch64 on ARM64 / Raspberry Pi)
chmod +x lz-linux-x86_64
sudo mv lz-linux-x86_64 /usr/local/bin/lz
lz
```

### Resident Mode (`lz -z`) & Autostart on Login / 常駐モード（`lz -z`）とログイン時自動起動

Launching `lz -z` keeps LZ Editor resident in the system tray so subsequent `lz` launches and external file opens (`lz <file>`) respond instantaneously via single-instance Unix socket IPC.  
`lz -z` でシステムトレイに常駐させておくと、2回目以降の起動や外部からのファイルオープンが単一インスタンス IPC 経由で高速に動作します。

To start LZ Editor automatically in resident mode on desktop login, create `~/.config/autostart/lz-editor.desktop` with the following one-liner (adjust `Exec=` if installed outside `/usr/bin/lz`):  
デスクトップへのログイン時に常駐モードで自動起動するには、以下のワンライナーで `~/.config/autostart/lz-editor.desktop` を作成します（`/usr/bin/lz` 以外に配置した場合は `Exec=` を適宜変更してください）。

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

> **Note (GNOME)**: If the tray icon does not appear in the top bar on GNOME, install and enable the `gnome-shell-extension-appindicator` (AppIndicator) extension.  
> **補足（GNOME 環境）**: トップバーにトレイアイコンが表示されない場合は、`gnome-shell-extension-appindicator`（AppIndicator 拡張機能）を導入・有効化してください。

---

## Requirements & Build / 動作環境とビルド

### Requirements / 前提環境
- Linux desktop environment (tested on **Raspberry Pi OS / Debian Trixie** & **Ubuntu GNOME**, Wayland / X11)
- Rust toolchain (`rustc` / `cargo`, install via [rustup.rs](https://rustup.rs/)) *(only needed when building from source)*
- Japanese monospace font installed on the system (e.g., `fonts-noto-cjk`, `fonts-ipafont-gothic`, or `fonts-vlgothic`)
- Optional: `zenity` or `kdialog` for native Save/Open dialogs (falls back to built-in inline path prompt if unavailable)

### Build from Source / ソースからビルド

```bash
git clone https://github.com/TouryuTamane/lz-editor.git
cd lz-editor

# Run tests / テスト実行
cargo test

# Release build / リリースビルド
cargo build --release
cp target/release/lz ./lz

# Launch / 起動
./lz
./lz examples/welcome_ja.txt
```

### Desktop Environment Notes (System Tray & Japanese IME) / デスクトップ環境別の注意点（システムトレイ＆日本語入力）

#### 日本語

常駐モード（`lz -z` / `--daemon`）のシステムトレイアイコン（StatusNotifierItem）および日本語入力（Fcitx5）の動作は、お使いのデスクトップ環境によって以下の違いがあります。

- **KDE Plasma（Wayland / X11）**  
  StatusNotifierItem（システムトレイ）および Fcitx5 の Kimpanel（KDE 通知連携）の双方を標準でネイティブサポートしているため、追加の拡張機能なしでそのまま動作します。
- **Ubuntu（標準 GNOME）**  
  AppIndicator 拡張機能が初期状態で有効化されているため、`lz -z` のシステムトレイアイコンがそのまま表示されます。
- **素の GNOME（Debian / Fedora / Arch 等）**  
  初期状態ではトレイアイコン表示用の拡張機能が入っていないため、トレイアイコンを表示するには **`AppIndicator and KStatusNotifierItem Support`** 拡張機能の導入・有効化が必要です（拡張機能がない環境でも `lz --toggle` コマンドによる呼び出し・切替は利用可能です）。また、IBus ではなく Fcitx5 を使う場合は **`Input Method Panel`**（kimpanel）拡張機能を入れると変換候補がカーソル位置に追従します。

#### English

Behavior of the TSR resident system tray icon (`lz -z` / `--daemon`, StatusNotifierItem) and Japanese IME (Fcitx5) varies slightly by desktop environment:

- **KDE Plasma (Wayland / X11)**  
  Natively supports both StatusNotifierItem (system tray) and Fcitx5 Kimpanel out of the box—works immediately without any additional extensions.
- **Ubuntu (Default GNOME)**  
  Ships with the AppIndicator extension enabled by default, so the `lz -z` system tray icon appears immediately.
- **Vanilla GNOME (Debian / Fedora / Arch, etc.)**  
  Does not include a system tray extension by default. Install and enable the **`AppIndicator and KStatusNotifierItem Support`** GNOME Shell extension to display the tray icon (even without the extension, `lz --toggle` still works from shortcuts or terminals). If you use Fcitx5 instead of IBus, installing the **`Input Method Panel`** (kimpanel) extension enables cursor-tracking candidate popups.

---

## Roadmap / TODO

### Completed / 実装済み（〜 v0.6.1）

- [x] **v0.1.0**: Core VZ Editor GUI, Japanese font auto-loading, Fcitx5 inline IME, VZ diamond cursor & editing keybindings, Save/Open
- [x] **v0.1.1**: Instant `ESC` 2-pane VZ Filer (copy/move/delete/rename/mkdir/mark/sort), `Ctrl+W` multi-buffer switching, `.deb` / `.rpm` packaging
- [x] **v0.2.0**: Real-time font size scaling (`Ctrl++`/`-`/`0`), Markdown Edit/View mode (`Ctrl+P` / `Ctrl+K+V` / `Alt+P`), VZ-safe GUI menu bar, Undo/Redo, clipboard operations, dynamic OS window title bar
- [x] **v0.3.0**: VZ-style search & replace bar (`Ctrl+Q+F` / `Ctrl+F`, `Ctrl+L`, `Ctrl+Q+A` / `Ctrl+H`) with live editor highlights, 1-by-1 replace, atomic Replace All, and native GNOME Wayland Adwaita CSD window title rendering
- [x] **v0.4.0**: PC-98 Settings dialog & `~/.config/lz-editor/config.toml` persistence, `80×24` text-grid window auto-sizing, newline (`↵`) / full-width space (`□`) / tab (`›`) markers & right-edge word wrap, `Shift + Cursor` range selection with PC-98 bright yellow highlight, unsaved-changes quit/close confirmation modal, and forced Wayland dark window-frame theme sync
- [x] **v0.4.1**: I-beam text cursor in editor body (with modal suppression), mouse drag & `Shift+Click` range selection, and display-column rectangular (box) selection (`Alt+Drag` / `Ctrl+Alt+Drag` / `Alt+Shift+Arrow`) with single-Undo bulk copy (`Ctrl+C`), cut (`Ctrl+X`), and delete (`Delete`/`BackSpace`)
- [x] **v0.4.2**: Two-stroke `^Q` prefix commands (`^Q-` status bar indicator, `^Q Q` quit, `^Q X` full quit, `^Q C` close current buffer tab with unsaved confirmation and empty-buffer reset)
- [x] **v0.5.0**: Lightweight HTML print (`^Q P` with Source Code & Markdown formatted modes via `xdg-open` + `window.print()`), Unix domain socket single-instance IPC, TSR resident mode (`config.toml` & Settings checkbox, `[常駐]` title, `^Q Q` / `×` hide-to-background, `^Q X` full quit), and CLI switches (`-z`/`--daemon`, `--toggle`)
- [x] **v0.5.1**: Wayland/GNOME TSR resident-mode startup hide and close-guard improvements
- [x] **v0.5.2**: Pure-Rust `ksni` Linux system tray icon & menu (`Toggle` / `New Buffer` / `Exit`), headless parent daemon + `--gui-child` subprocess separation with atomic session handoff for reliable foreground re-mapping on Wayland/GNOME, and immediate D-Bus tray cleanup on full exit
- [x] **v0.6.0**: Clean-room VZ-compatible macro engine (Shift-JIS/UTF-8 `.DEF` decoder, lexer, AST, recursive-descent parser, non-blocking coroutine `MacroVm`, and decoupled `EditorBridge` / `BufferMacroState`), CLI macro launch switches (`-d`/`--def`, `-r`/`--read-only`, `+Macro`/`+num`), CJK cell-width (`width_cjk`) alignment, and unmodified execution of classic **`GAME.DEF`**
- [x] **v0.6.1**: Full `VZ.DEF` `* C` / `* F` / `* O` integration (command labels, 10-split VZ function key guide bar with `Shift` switching, initial option sync), app-layer macro commands & `&g`/`&a` interactive prompts, automatic loading of `~/.config/lz-editor/VZ.DEF` & `config.toml` `def_files`, and Shift-JIS (CP932) load/edit/save roundtrip

### Planned / 今後の予定

- [ ] **タブ切り替えによる複数バッファの視覚表示** — Visual multi-buffer tab bar with clickable tab switching and dirty indicators
- [ ] **正規表現検索・一括置換の強化** — Regex search & capture-group Replace All support
- [ ] **外部フォント `.ttf` / `.otf` の任意指定** — Custom external `.ttf` / `.otf` font path selection in Settings & `config.toml`
- [ ] **簡易キーボードマクロ記録・再生** — Simple keyboard macro recording & playback
- [ ] **Shift_JIS / EUC-JP 文字コード自動判別・変換** — Legacy Japanese encoding detection and conversion

---

## License

[MIT License](LICENSE) © 2026 Touryu Tamane
