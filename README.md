# LZ Editor

**[English](README.md) | [日本語](README.ja.md)**

**A VZ Editor-inspired, ultra-lightweight native GUI text editor & 2-pane filer for Linux, written in Rust.**

---

## Screenshots

### Editor Mode

![LZ Editor - Editor Mode](docs/screenshots/editor.png)

<!-- 2-Pane Filer screenshot: add docs/screenshots/filer.png and uncomment below
### 2-Pane Filer Mode

![LZ Editor - 2-Pane Filer](docs/screenshots/filer.png)
-->

---

## Why LZ Editor?

There are already excellent terminal-based (TUI) VZ Editor clones for Linux, such as `ne` and `n8`. However, running them inside modern Linux desktop terminal emulators (GNOME / Wayland / X11) comes with recurring friction:

- Terminal emulators often intercept essential VZ keys such as `F1` (Help), `F10` (Menu), and `Ctrl+S` (XOFF flow control).
- Inline Japanese IME conversion (e.g., Fcitx5) and candidate popup positioning depend heavily on terminal emulator quirks.

**LZ Editor** is designed to break free from terminal constraints as a **single-binary, instant-startup native GUI application (Rust + egui)**. It aims to faithfully bring back the snappy feel of the classic VZ Editor—diamond cursor movement, instant `ESC` 2-pane filer, and multi-buffer switching—directly onto modern Linux desktops.

---

## Features

- **Single Native Binary & Instant Startup**  
  Built with Rust + `eframe` (`egui` / OpenGL / Wayland & X11). Compiles into a compact ~5 MB standalone binary (`lz`).
- **Classic PC-98 / VZ Editor Aesthetic**  
  Deep navy (`#081838`) background, crisp white & cyan monospace text, line numbers, newline (`↵`) & `[EOF]` markers, top status bar, and a 2-block `F1`–`F10` function key guide bar (both keyboard & mouse clickable).
- **Japanese Font Auto-Detection & Inline Fcitx5 IME**  
  Automatically loads system Japanese monospace fonts (`Noto Sans Mono CJK JP`, `IPAGothic`, `VL Gothic`, etc.) via `fc-match` to prevent missing/garbled glyphs. Supports inline preedit rendering and cursor-tracking candidate popups with Fcitx5.
- **Authentic VZ Keybindings**  
  Full diamond cursor (`Ctrl+E/S/D/X`), word jump (`Ctrl+A/F`), two-stroke commands (`Ctrl+Q+S/D`, `Ctrl+K+D/Q`), line deletion (`Ctrl+Y`), and character deletion (`Ctrl+G`), overriding standard GUI shortcuts.
- **Instant `ESC` 2-Pane Filer**  
  Press `ESC` to switch instantaneously between the editor and a dual-pane file manager (`[L]` / `[R]`) with independent directories, multi-file marking (`Space`), sorting, and file operations (copy, move, delete, rename, create file/folder).
- **Multi-Buffer Switching**  
  Open multiple files from the filer and cycle through them smoothly with `Ctrl+W`, with per-buffer cursor & scroll memory and a buffer strip in the status area.
- **Real-Time Font Size Scaling (v0.2.0)**  
  Zoom in/out/reset (`Ctrl++` / `Ctrl+-` / `Ctrl+0`, or click `[-] 16pt [+]` in the status bar) across both the editor and 2-pane filer, with automatic line height, cursor sizing, and Fcitx5 IME position tracking.
- **Markdown Edit / View Mode Toggle (v0.2.0)**  
  Press `Ctrl+P`, `Ctrl+K+V`, `Alt+P`, or click `[EDIT]`/`[VIEW]` in the status bar to switch instantaneously between plain text editing and a VZ-navy-themed Markdown preview (headings, bold/italic/code, framed code blocks, lists/tasks, quotes, rules, links, and tables) while retaining keyboard scrolling, `ESC` filer switching, and `Ctrl+W` buffer switching.
- **Compact GUI Menu Bar, Undo/Redo, Clipboard & Dynamic Title Bar (v0.2.0)**  
  Slim VZ-navy top menu bar (`File` / `Edit` / `Tools` / `About`) designed never to steal focus from VZ keybindings, providing Save As, Close Buffer, Undo/Redo history, Cut/Copy/Paste clipboard integration, and an About dialog. The OS window title bar updates live with the current filename, dirty state (`*`), or active 2-pane filer directory.
- **VZ-Style Search & Replace with Live Highlights (v0.3.0)**  
  Press `Ctrl+Q`→`F` (or `Ctrl+F`) to open the bottom search bar with incremental search, case-sensitivity toggle (`Aa`), and live editor match highlights (plus scrollbar hit ticks). Press `Enter` to find next, `Ctrl+L` (`Ctrl+Shift+L`) for continuous search even after closing the bar, and `Ctrl+Q`→`A` (or `Ctrl+H`) to expand the replace row for one-by-one replace (`Enter`) or atomic Replace All (`Ctrl+Enter`, revertible via Undo). Includes native GNOME Wayland Adwaita CSD window title rendering with live filename and dirty (`*`) indicators.
- **PC-98 Settings Dialog, `config.toml` Persistence & 80×24 Grid Auto-Sizing (v0.4.0)**  
  Configure base font size, initial text grid columns/rows (default `80×24`), word wrap, and whitespace/newline markers from the PC-98-styled Settings dialog, automatically saved to `~/.config/lz-editor/config.toml`. The initial window size is calculated accurately from the configured character grid so `80×24` fits cleanly at any font size.
- **Newline / Full-Width Space / Tab Visualization & Word Wrap (v0.4.0)**  
  Toggle right-edge word wrap, newline symbols (`↵`), and whitespace markers (full-width space `□` / tab `›`) from the menu or settings, with wrap-aware cursor movement, `Home`/`End`, search highlighting, and Fcitx5 IME cursor tracking.
- **Yellow-Highlight Range Selection (`Shift + Cursor`) (v0.4.0)**  
  Hold `Shift` with arrow keys (`←`/`→`/`↑`/`↓`), `Home`/`End`, `PageUp`/`PageDown`, `Ctrl+Shift+←/→` (word selection), or `Shift+Click` to select text with a high-contrast PC-98 bright yellow background (`#E6D228`) and dark navy text. Supports copy (`Ctrl+C`), cut (`Ctrl+X`), delete (`BackSpace`/`Delete`), and overwrite typing in a single atomic Undo step—while preserving VZ `Ctrl+X` downward movement when nothing is selected.
- **Unsaved Quit Confirmation & Wayland Dark Theme Sync (v0.4.0)**  
  Closing the window or quitting with unsaved changes opens a PC-98 confirmation modal listing all modified buffers (`[Y]` Save all & quit / `[N]` Quit without saving / `[ESC]` Cancel), and `Ctrl+K+Q` prompts before closing a dirty buffer. Automatically synchronizes the OS window decoration / titlebar to dark theme on Wayland & GNOME so the frame blends seamlessly with the deep navy canvas.
- **I-Beam Cursor, Mouse Drag Selection & Rectangular (Box) Selection (v0.4.1)**  
  Hovering or dragging in the editor text area (excluding the line-number gutter, suppressed while modals are open) switches to an I-beam (`Text`) cursor. Left-drag or `Shift+Click` selects normal text ranges, while `Alt+Drag` (`Ctrl+Alt+Drag` on Linux WMs) or `Alt+Shift+Arrow` enters display-column-based rectangular (box) selection (full-width = 2 cols, half-width = 1 col) with yellow highlight and single-Undo `Ctrl+C` / `Ctrl+X` / `Delete` / `BackSpace` bulk editing.
- **Two-Stroke `^Q` Quit & Buffer-Close Commands (v0.4.2)**  
  Pressing `Ctrl+Q` enters the `^Q-` prefix waiting state (displayed in the status bar; cancel with `ESC` or any unassigned key): `^Q` → `Q` quits the app (or hides the window in TSR resident mode), `^Q` → `X` performs a full quit (with unsaved confirmation modal), and `^Q` → `C` closes the active buffer tab (prompting on unsaved changes and resetting to a fresh empty buffer when closing the last tab).
- **Lightweight HTML Print (`^Q` → `P`) (v0.5.0)**  
  Press `Ctrl+Q` → `P` to choose between **Source Code Print** (clean white-background monospace `<pre>` with toggleable line numbers) and **Markdown Formatted Print** (headings, lists, tasks, tables, quotes, and code blocks with `@media print` CSS). Generates `/tmp/lz-print-<timestamp>.html` and opens it via `xdg-open`, automatically invoking the OS print dialog via `window.print()` with zero binary bloat.
- **Single-Instance Unix Socket IPC & TSR Resident Mode (`-z` / `--toggle`) (v0.5.0–v0.5.2)**  
  Uses a per-user Unix domain socket (`$XDG_RUNTIME_DIR/lz-editor.sock` or `/tmp/lz-editor-$USER.sock`) to prevent duplicate instances—subsequent launches forward `OPEN <path>`, `SHOW`, or `TOGGLE` to the running process and exit immediately. Launch hidden in the background with `lz -z` (`--daemon`) and a pure-Rust `ksni` system tray icon, toggle visibility anytime with `lz --toggle`, or enable resident mode in Settings (`config.toml`).
- **VZ-Compatible Macro Engine (`MacroVm` / `EditorBridge`) & Unmodified `GAME.DEF` Support (v0.6.0)**  
  Clean-room VZ macro lexer, AST, recursive-descent parser, and non-blocking coroutine virtual machine (`MacroVm`) connected to the editor via `EditorBridge`. Automatically decodes Shift-JIS (CP932 + PC-98 box-drawing) and UTF-8 `.DEF` files, and supports 16-bit signed arithmetic, system variables & save stack (`mr[`/`du]`), control flow (`?`/`??`/`?.`, loops, `>?{}`/`>!{}` switches, `&nn`/`&q` subroutines, `>>`/`>+n`/`>^` jumps), pop-up menus (`!nn`), non-blocking timers/key input (`&w`/`&k`), `&m` printf messages, and DOS time shim (`&i($21)`). Runs authentic unmodified VZ `.DEF` macros—including the classic **`GAME.DEF` (Tetris)**—with CJK display-width (`width_cjk`) alignment for `■`/`□`/box-drawing characters.
- **Full `VZ.DEF` (`* C` / `* F` / `* O`) Integration, Auto-Loading & Shift-JIS Save Roundtrip (v0.6.1)**  
  Parses `* C` (command keys & labels for `!01`–`!03` pop-up menus with initial-key selection), `* F` (10-split VZ function key guide bar with `Shift` row switching and click dispatch), and `* O` (initial option sync for `Ta`→`ht`, `Dl`, `Dc`, `Dt`, `De`, `Ei`, `RO`→`ro`). Automatically loads `~/.config/lz-editor/VZ.DEF` (or `config.toml` `[macro] def_files`) when `-d` is omitted, and preserves Shift-JIS (CP932) encoding when editing and saving `.DEF` or other legacy Shift-JIS text files.
- **Multi-Buffer Tab Bar, Quick Buffer Switcher & Search/Replace Visibility (v0.7.0)**  
  Inspired by WZ EDITOR 10's keyboard-first design (`tabf`/`mdicls`, `swwin`/`window`, `NFIND`/`replace-area`):
  - **Compact Multi-Buffer Tab Bar**: Displayed under the status bar when 2+ buffers are open (auto-hidden for a single buffer to preserve vertical space). Dirty buffers appear in **bold** with a `*` indicator; the active tab includes a right-edge `×` close button with unsaved-changes protection, and clicking any tab switches directly.
  - **Mouseless Quick Buffer Switching**: Press `Ctrl+Tab` to toggle back and forth between the current buffer and the most recently edited buffer in one stroke, or press `Ctrl+B` (or `Tools` → `Buffer List...` / click `一覧 ^B`) to open the **Buffer List Modal** showing buffer numbers, dirty flags, filenames, encodings, and line counts with `↑`/`↓` + `Enter` (or `1`–`9`) instant jump.
  - **Real-Time Search Match Counter & Auto Replace-in-Selection**: Shows a live `current / total` counter (e.g., `5 / 12`) both beside the search input and in the status bar during search and continuous search (`Ctrl+L`). Opening Replace (`Ctrl+Q`→`A` / `Ctrl+H`) while text is selected automatically enables **`[✓]選択範囲内` (Replace in Selection)** so 1-by-1 and Replace All operate strictly within the selected range (toggleable anytime).
- **Keyboard Macro Recording, Playback, History & `VZ.DEF` Export (v0.8.0)**  
  Inspired by WZ EDITOR 10's keyboard macro workflow, with clean-room safety guards and `MacroVm` interoperability:
  - **Toggle Recording with `REC` Indicator (`Ctrl+Shift+R`)**: Displays a clickable red **`● REC`** badge (with live operation count) in the status bar while recording basic editing operations (typed text, IME commits, paste, newlines, tabs, backspace/delete, line delete, cursor movement, range/rectangular selection, copy/cut). Modal/dialog interactions, buffer switching, and macro control commands are excluded from recording, and stopping with 0 operations preserves the previously recorded valid macro.
  - **One-Shot Replay & 10-Entry Macro History (`Ctrl+Shift+P` / `Ctrl+Shift+M`)**: Press `Ctrl+Shift+P` to replay the latest macro immediately, or open the **Macro History Modal** (`Ctrl+Shift+M` / `Tools` → `Keyboard Macro History...`) to browse up to 10 recent macros with operation previews and replay via `↑`/`↓` + `Enter` or `1`–`9`.
  - **`VZ.DEF` Export to Clipboard (`Ctrl+Shift+E` / `E` in History Modal)**: Serializes any recorded macro into a ready-to-paste `VZ.DEF` `* M` definition (using VZ commands `#<`/`#>`/`#m`/`#h`/`#g`/`#88`–`#91` and `$`-escaped string literals) that `MacroVm` can directly parse and execute, and copies it to the clipboard.
  - **Select All Shortcut (`Ctrl+Shift+A`)**: Selects the entire active buffer without hijacking VZ's `Ctrl+A` word-left binding; shown in the `Edit` menu and fully recordable/replayable inside keyboard macros (`#^ #b #_` in `VZ.DEF`).
- **One-Stroke Close File (`Ctrl+F4`) & Save (`Ctrl+Shift+S`) Shortcuts + `File` Menu Updates (v0.8.1)**  
  Close the active file/buffer in a single stroke with `Ctrl+F4` (in both Editor and 2-Pane Filer modes, preserving `Ctrl+W`/`Ctrl+Shift+W` buffer switching and `F4` line-start/copy) or directly from `File` → `Close File` (`ファイルを閉じる`), and save in a single stroke with `Ctrl+Shift+S` (preserving VZ `Ctrl+S` cursor-left). Both actions reuse the unsaved-changes/Save As flows, reset the last remaining buffer to a fresh empty `[無題]` buffer without quitting the app, and are excluded from keyboard macro recording.

---

## Keybindings & Mouse Operations

### Editor Mode

| Key / Mouse | Action |
| :--- | :--- |
| `Ctrl+E` / `S` / `D` / `X` | Diamond cursor Up / Left / Right / Down (`Ctrl+X` cuts when selected) |
| `Shift` + `↑`/`↓`/`←`/`→` / `Home` / `End` / `PgUp` / `PgDn` | Extend/shrink range selection (yellow highlight) |
| Left-drag / `Shift` + Click | Mouse drag range selection / extend selection |
| `Alt` + Left-drag (`Ctrl+Alt` + Left-drag) / `Alt+Shift` + `↑`/`↓`/`←`/`→` | Rectangular (box) selection by display column |
| `Ctrl+Shift+←` / `→` | Extend range selection by word |
| `Ctrl+Shift+A` | Select all text in the active buffer (preserves VZ `Ctrl+A` word-left) |
| `Ctrl+C` / `Ctrl+X` / `Ctrl+V` | Copy / Cut / Paste (supports normal & rectangular selection) |
| `Ctrl+A` / `Ctrl+←` / `Ctrl+→` / `F7` / `F8` | Move word Left / Right (Japanese & ASCII aware) |
| `Ctrl+Q` → `S` / `D` (`F4` / `F5` / `Home` / `End`) | Line start / Line end |
| `Ctrl+Q` → `R` / `Ctrl+Home` | Jump to document top |
| `Ctrl+Q` → `Ctrl+C` / `Ctrl+End` | Jump to document bottom |
| `Ctrl+R` / `PageUp` / `PageDown` | Scroll page Up / Down |
| `Ctrl+Q` → `F` / `Ctrl+F` | Open bottom search bar with live `current / total` counter (`Enter`: next, `Shift+Enter`: prev) |
| `Ctrl+L` (`Ctrl+Shift+L`) | Repeat search next (previous) with live match counter |
| `Ctrl+Q` → `A` / `Ctrl+H` | Open search & replace bar (`Enter`: 1-by-1, `Ctrl+Enter`: Replace All; auto-enables Replace in Selection when text is selected) |
| `Ctrl+Y` / `F6` | Delete current line |
| `Ctrl+G` / `Delete` | Delete character at cursor (or bulk-delete active/box selection) |
| `BackSpace` | Delete previous character (or bulk-delete active/box selection) |
| `Ctrl+W` (`Ctrl+Shift+W`) | Switch next (previous) buffer sequentially |
| `Ctrl+Tab` | Toggle between current and most recently edited buffer |
| `Ctrl+B` | Open Buffer List modal (`↑`/`↓` + `Enter` or `1`–`9` to jump) |
| `Ctrl+Shift+R` | Start / stop keyboard macro recording (`● REC` badge in status bar) |
| `Ctrl+Shift+P` | Play back most recently recorded keyboard macro |
| `Ctrl+Shift+M` | Open Keyboard Macro History modal (`↑`/`↓` + `Enter` or `1`–`9` to play, `E` to export `VZ.DEF`) |
| `Ctrl+Shift+E` | Export most recently recorded keyboard macro in `VZ.DEF` format to clipboard |
| `Ctrl+P` / `Ctrl+K` → `V` / `Alt+P` | Toggle Markdown Edit / View mode |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom font size in / out / reset |
| `Ctrl+Shift+S` / `Ctrl+K` → `D` / `F10` | Save / Save As dialog (preserves VZ `Ctrl+S` cursor-left) |
| `Ctrl+Q` → `P` | Open Print dialog (Source Code / Markdown formatted print) |
| `Ctrl+F4` / `Ctrl+Q` → `C` / `Ctrl+K` → `Q` | Close file / current buffer (also via `File` → `Close File`; unsaved confirmation, last buffer resets to empty `[無題]`) |
| `Ctrl+Q` → `Q` | Quit application (or hide window in TSR resident mode) |
| `Ctrl+Q` → `X` | Full quit application (with unsaved confirmation even in TSR mode) |
| `ESC` / `F9` | Switch to 2-Pane Filer (closes search bar / cancels `^Q-` first) |
| `F1` | Toggle keybinding help |
| `F2` / `F3` | New buffer / Open file dialog |

### 2-Pane Filer Mode

| Key / Mouse | Action |
| :--- | :--- |
| `Ctrl+E` / `Ctrl+X` (`↑` / `↓`) | Move file cursor Up / Down |
| `PageUp` (`Ctrl+R`) / `PageDown` / `Home` / `End` | Page Up / Page Down / Top / Bottom |
| `Tab` | Toggle Left / Right active pane |
| `Ctrl+S` / `Ctrl+D` (`←` / `→`) | Focus Left / Right pane |
| `Enter` / `Ctrl+M` / Double-click | Enter directory or open file in buffer |
| `BackSpace` / `Ctrl+H` | Go to parent directory (`..`) |
| `Space` | Toggle file mark & move down |
| `Ctrl++` / `Ctrl+-` / `Ctrl+0` | Zoom font size in / out / reset |
| `F2` / `F3` / `F7` | Rename / Create new file / Create folder |
| `F4` / `F5` / `F6` | Copy / Move (to opposite pane) / Delete |
| `F8` | Cycle sort order (Name / Date / Size / Ext) |
| `ESC` / `F9` | Return to Editor |
| `Ctrl+Q` → `P` | Open Print dialog |
| `Ctrl+F4` / `Ctrl+Q` → `C` | Close file / current buffer (unsaved confirmation) |
| `Ctrl+Q` → `Q` | Quit application (or hide window in TSR resident mode) |
| `Ctrl+Q` → `X` / `F10` | Full quit LZ Editor (with unsaved confirmation) |

---

## Usage & CLI Options

| Option | Action |
| :--- | :--- |
| `lz [FILE...]` | Launch and open file(s); forwards `OPEN` + `SHOW` to existing instance if already running |
| `lz -d <FILE.def>` / `--def <FILE.def>` / `lz <FILE.def>` | Load VZ `.DEF` macro & pop-up menu definition file(s) (Shift-JIS / UTF-8 auto-detected) |
| `lz +<Macro>` / `lz +<num>` | Auto-launch a loaded macro by title or macro number on startup (e.g. `+Game`, `+1`) |
| `lz -r` / `lz --read-only` | Launch in read-only mode (ideal for running macros such as `GAME.DEF`) |
| `lz -z` / `lz --daemon` | Start hidden in background TSR resident mode (classic VZ `-z` switch) |
| `lz --toggle` | Toggle window visibility if running, or launch visibly if not running |
| `lz -h` / `lz --help` | Print CLI usage and exit |
| `lz -V` / `lz --version` | Print version information and exit |

```bash
# Example: Run unmodified classic VZ GAME.DEF (Tetris) directly from CLI
lz -r -d /path/to/GAME.DEF +Game

# Or by macro number
lz -r /path/to/GAME.DEF +1
```

### VZ.DEF Setup & Auto-Loading

You can fetch the original `VZ.DEF` from the official [`vcraftjp/VZEditor`](https://github.com/vcraftjp/VZEditor) repository and place it in `~/.config/lz-editor/VZ.DEF` with a single command. On subsequent launches, `* C`, `* F`, `* O`, `* M`, and `* P` sections are loaded automatically:

```bash
mkdir -p ~/.config/lz-editor && curl -fL https://raw.githubusercontent.com/vcraftjp/VZEditor/main/VZ157/VZ.DEF -o ~/.config/lz-editor/VZ.DEF
```

- **Search Order when `-d` is omitted**:
  1. Paths configured in `config.toml` under `[macro] def_files = [...]` (or `def_file = "..."`, with leading `~/` expansion)
  2. `./VZ.DEF` in the current working directory
  3. `~/.config/lz-editor/VZ.DEF` (`$XDG_CONFIG_HOME/lz-editor/VZ.DEF`)
  - Explicit `-d <FILE.def>` CLI arguments always take highest priority. If no `.def` file is found, LZ Editor falls back to its built-in defaults.
- **Using `VZ.DEF`**:
  - Once placed, launching `lz` displays the 10-split `* F` function key guide bar (`F1`–`F10`, switching to the second row while holding `Shift`) at the bottom, allowing you to invoke pop-up menus (such as `!01` File Menu) and macros via keyboard or mouse.
  - Opening and saving `VZ.DEF` (Shift-JIS / CP932) directly in LZ Editor (`lz ~/.config/lz-editor/VZ.DEF`) preserves both its original `Shift_JIS` encoding and `CRLF` line endings.

### Resident Mode (`lz -z`) & Autostart on Login

Launching `lz -z` keeps LZ Editor resident in the system tray so subsequent `lz` launches and external file opens (`lz <file>`) respond instantaneously via single-instance Unix socket IPC.

To start LZ Editor automatically in resident mode on desktop login, create `~/.config/autostart/lz-editor.desktop` with the following one-liner (adjust `Exec=` if `lz` is installed outside `/usr/bin/lz`, e.g., `~/.cargo/bin/lz` or `/usr/local/bin/lz`):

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

> **Note (GNOME)**: If the system tray icon does not appear in the top bar on GNOME, install and enable the `gnome-shell-extension-appindicator` (AppIndicator) extension.

---

## Installation

Prebuilt packages (`.deb`, `.rpm`) and standalone binaries for both `x86_64` and `aarch64` are available on the [GitHub Releases](https://github.com/TouryuTamane/lz-editor/releases) page.

### Debian / Ubuntu / Raspberry Pi OS (`.deb`)

Installing the `.deb` package places `lz` in `/usr/bin/lz` and registers the desktop launcher & icon automatically.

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

### Standalone Binary

```bash
# Example for x86_64 (use lz-linux-aarch64 on ARM64 / Raspberry Pi)
chmod +x lz-linux-x86_64
sudo mv lz-linux-x86_64 /usr/local/bin/lz
lz
```

### Cargo (`cargo install`)

If you have the Rust toolchain installed, you can install directly from GitHub:

```bash
cargo install --git https://github.com/TouryuTamane/lz-editor.git
```

---

## Requirements & Build

### Requirements

- Linux desktop environment (tested on **Raspberry Pi OS / Debian Trixie** & **Ubuntu GNOME**, Wayland / X11)
- Rust toolchain (`rustc` / `cargo`, install via [rustup.rs](https://rustup.rs/)) *(only needed when building from source or using `cargo install`)*
- Japanese monospace font installed on the system (e.g., `fonts-noto-cjk`, `fonts-ipafont-gothic`, or `fonts-vlgothic`)
- Optional: `zenity` or `kdialog` for native Save/Open dialogs (falls back to built-in inline path prompt if unavailable)

### Build from Source

```bash
git clone https://github.com/TouryuTamane/lz-editor.git
cd lz-editor

# Run tests
cargo test

# Release build
cargo build --release
cp target/release/lz ./lz

# Launch
./lz
./lz examples/welcome_ja.txt
```

### Desktop Environment Notes (System Tray & Japanese IME)

Behavior of the TSR resident system tray icon (`lz -z` / `--daemon`, StatusNotifierItem) and Japanese IME (Fcitx5) varies slightly by desktop environment:

- **KDE Plasma (Wayland / X11)**  
  Natively supports both StatusNotifierItem (system tray) and Fcitx5 Kimpanel out of the box—works immediately without any additional extensions.
- **Ubuntu (Default GNOME)**  
  Ships with the AppIndicator extension enabled by default, so the `lz -z` system tray icon appears immediately.
- **Vanilla GNOME (Debian / Fedora / Arch, etc.)**  
  Does not include a system tray extension by default. Install and enable the **`gnome-shell-extension-appindicator`** (**AppIndicator and KStatusNotifierItem Support**) GNOME Shell extension to display the tray icon (even without the extension, `lz --toggle` still works from shortcuts or terminals). If you use Fcitx5 instead of IBus, installing the **`Input Method Panel`** (kimpanel) extension enables cursor-tracking candidate popups.

---

## Roadmap / TODO

### Completed (up to v0.8.1)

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
- [x] **v0.7.0**: Compact multi-buffer tab bar (bold `*` dirty indicators, active tab `×` close button with unsaved guard, direct click switching, auto-hidden for 1 buffer), `Ctrl+Tab` MRU previous-buffer toggle, `Ctrl+B` Buffer List modal (`↑`/`↓` + `Enter` / `1`–`9` jump with dirty & encoding columns), real-time `current / total` search match counter in both search bar & status bar, and automatic Replace-in-Selection when opening Replace with an active selection
- [x] **v0.8.0**: Keyboard macro recording (`Ctrl+Shift+R` with status bar **`● REC`** indicator, IME & selection support, modal/buffer-switch/macro-command safety guards, and 0-op empty-recording protection), one-shot playback (`Ctrl+Shift+P`), 10-entry Macro History modal (`Ctrl+Shift+M` with `↑`/`↓`+`Enter`/`1`–`9` replay and live preview), `VZ.DEF` `* M` clipboard export (`Ctrl+Shift+E` / `E` in modal, directly parseable & executable by `MacroVm`), and VZ-safe Select All shortcut (`Ctrl+Shift+A`, preserving `Ctrl+A` word-left and recordable in macros)
- [x] **v0.8.1**: Direct **Close File** (`ファイルを閉じる`) entry in the `File` menu and 1-stroke `Ctrl+F4` shortcut (in Editor & Filer modes, preserving `Ctrl+W`/`Ctrl+Shift+W` and `F4`), plus 1-stroke **Save** (`Ctrl+Shift+S`, preserving VZ `Ctrl+S` cursor-left), reusing the unsaved confirmation / Save As flows, resetting the last buffer to an empty `[無題]` buffer without quitting, and excluding file close/save operations from keyboard macro recording

### Planned

- [ ] **Enhanced regex search & bulk replace** — Regex search and capture-group Replace All support
- [ ] **Custom external font selection** — Arbitrary `.ttf` / `.otf` font path selection in Settings & `config.toml`
- [ ] **Automatic Shift_JIS / EUC-JP encoding detection & conversion** — Legacy Japanese encoding detection and conversion

---

## License

[MIT License](LICENSE) © 2026 Touryu Tamane
