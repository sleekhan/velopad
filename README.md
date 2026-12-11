# VeloPad

**English** | [한국어 (Korean)](README.ko.md)

[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Platform: macOS](https://img.shields.io/badge/Platform-macOS%20(Apple%20Silicon%20%7C%20Intel)-black.svg)](#installation)
[![Built with Rust](https://img.shields.io/badge/Built%20with-Rust-orange.svg)](https://www.rust-lang.org/)

**VeloPad** is a fast, lightweight, native macOS text, code, and Markdown editor written from scratch in **Rust** (`eframe` + `egui`).

Supporting both Apple Silicon (`arm64`) and Intel (`x86_64`) Macs, VeloPad includes **macOS Finder integration** (Open With / double-click / Services / drag-and-drop), **Confluence-style Markdown WYSIWYG editing**, **recursive multi-pane split views (Left/Right, Top/Bottom, Grid)**, **XML theme compatibility** (Notepad++ `stylers.xml` / `themes/*.xml`), **crash-safe session recovery**, **real-time Markdown & Mermaid preview**, **built-in GitHub Releases auto-updater**, and native **Korean/CJK IME** support.

---

## Key Features

- **Confluence-Style Markdown WYSIWYG Editor (`⇧⌘E`)**
  - True visual block editing without visible raw Markdown tags: styled headings (`H1`–`H6`), rich inline formatting (**Bold** `⌘B`, *Italic* `⌘I`, ~~Strikethrough~~ `⇧⌘X`, `Inline Code`, Links `⌘K`), bullet/numbered lists, interactive clickable task checklists, and horizontal dividers.
  - **Confluence Callout Panels**: Info (`ℹ`), Tip (`✔`), Warning (`⚠`), and Note (`✎`) cards serialized cleanly as standard `> [!INFO]` / `> [!TIP]` / `> [!WARNING]` / `> [!NOTE]` Markdown.
  - **Interactive Tables, Code Cards, Mermaid & Inline Images**: edit table cells directly (`+ Row` / `+ Column`), pick code block languages with syntax highlighting, preview Mermaid diagrams live in place, and insert local (`PNG`/`JPEG`/`TIFF`) or URL images (`+ Image` / `/image`) rendered inline.
  - **Cross-Block Multi-Line Selection & Fluid Navigation**: drag-select or `Shift+↑/↓` across multiple blocks, `⌘A` select all, `⌘C`/`⌘X`/`⌘V`/`Backspace` across blocks, multi-block toolbar formatting, `↑`/`↓`/`←`/`→` cross-block navigation, `/` slash commands, and Markdown auto-conversion rules (`# `, `- `, `1. `, `[] `, `> `, ```` ``` ````, `---`).
- **Multi-Tab & Recursive Multi-Pane Split View (`⌘\` / `⇧⌘\`)**
  - Unlimited tabs, tab pinning, read-only lock, tab drag-reordering, and live-synchronized cloning across panes (`Move to Other View` / `Clone to Other View`) with optional synchronized vertical scrolling.
  - **Flexible Split Layouts**: split any pane **Left/Right (`⌘\`)** or **Top/Bottom (`⇧⌘\`)** arbitrarily deep, with **draggable resizable splitters** (double-click to reset `50/50`) and per-pane tab bar quick split/close buttons.
  - **Layout Presets**: Single (`1`), Left/Right (`1×2`), Top/Bottom (`2×1`), 3 Columns (`1×3`), Left 1 + Right 2 (`3`), Top 1 + Bottom 2 (`3`), and `2×2` Grid (`4`), plus Flip Split Direction (`H ↔ V`) and Reset Split Sizes.
- **Crash-Safe Session Recovery & Auto-Backup**
  - Unsaved scratch tabs (`new 1`, `new 2`...) and modified files are atomically snapshotted (`.tmp` → `fsync` → `rename`) under `~/Library/Application Support/VeloPad/backup/`.
  - Automatically restores multi-pane split layouts, open tabs, unsaved edits, cursor positions, and bookmarks after crashes or restarts.
- **Syntax Highlighting & XML Theme Engine (`Style Configurator`)**
  - `syntect`-powered highlighting for 50+ languages with extension/shebang auto-detection, syntax-highlighted HTML export, and native **Print (`⌘P`)**.
  - 12 built-in themes (`DarkModeDefault`, `Default`, `Obsidian`, `Monokai`, `Dracula`, `VS2015-Dark`, `Nord`, `Solarized`, `Solarized-light`, `Zenburn`, `Bespin`, `Deep Black`) plus Notepad++-compatible XML theme Import/Export.
  - Smart Highlighting, current-line highlight, indent guides, customizable line spacing (`Preferences → Line Spacing`), and vertical edge guide.
- **Real-Time Markdown & Mermaid Split Preview (`⇧⌘M`)**
  - CommonMark + GFM (tables, task lists, nested list indentation, syntax-highlighted code blocks) and native vector Mermaid diagrams (Flowchart, Sequence, Class/ER, State, Pie), with standalone HTML export.
- **Search, Replace, Find in Files & Mark**
  - Normal / Extended (`\n`, `\r`, `\t`, `\0`, `\xNN`) / Regex modes, Replace All across all opened documents, streaming **Find/Replace in Files** with wildcard filters, persistent **Mark** highlights, 1st–5th Style Tokens, and Incremental Search.
- **Editing, Line Operations, Column Editor, Bookmarks & Folding**
  - 6 case transforms, duplicate line (`⌘D`), move lines (`⇧⌘↑`/`↓`), join lines (`⌘J`), remove empty/duplicate lines, 10 line sort modes, line/block comment toggle (`⌘/`), word auto-completion (`^Space`), **Column Editor (`⌥C`)**, bookmarks (`⌘F2`, `F2`, `⇧F2`), bracket matching (`⌘B`), and code folding.
- **Encodings, Line Endings (EOL) & Multilingual UI**
  - Auto-detection and conversion for UTF-8, UTF-8-BOM, UTF-16 LE/BE, **EUC-KR (CP949)**, Shift-JIS, EUC-JP, GBK, GB18030, and Big5; one-click `CRLF`/`LF`/`CR` switching.
  - Localized UI in **English**, **한국어**, **日本語**, and **中文(简体)**.
- **Sidebars, Macros, Built-in Tools & Auto-Updater**
  - Folder as Workspace, Document Map (Minimap), Function List, Document List (multi-pane aware), Clipboard History, Character Panel (ASCII), and live log tailing (`tail -f`).
  - Macro recording/playback (`⇧⌘P`)/persistence, external `Run (F5)` commands, Compare/Diff viewer, Hex Viewer, JSON/XML formatter, Base64/URL/HEX converters, MD5/SHA-256 hashes, and built-in GitHub Releases auto-update check & install.

---

## Installation

### 1. Download DMG from GitHub Releases (Recommended)

1. Download the DMG matching your Mac architecture from the [Releases](../../releases) page:
   - Apple Silicon (M1 / M2 / M3 / M4): `VeloPad-<version>-arm64.dmg`
   - Intel Mac: `VeloPad-<version>-x86_64.dmg`
2. Open the DMG and drag `VeloPad.app` into your `Applications` folder.
3. Because this open-source build is ad-hoc signed without Apple Notarization, if macOS Gatekeeper warns on first launch, run the following command once in Terminal:

```bash
xattr -cr /Applications/VeloPad.app
```

### 2. macOS Finder Integration

Once installed in `/Applications/VeloPad.app`, you can integrate VeloPad directly with Finder:

1. **Open With**: Right-click any file in Finder → **Open With** → **VeloPad**
2. **Set as Default Editor**: Select a file in Finder → `⌘I` (Get Info) → **Open with: VeloPad** → **Change All**
3. **Services Menu**: Right-click a file or folder in Finder → **Services** → **Open in VeloPad** (folders open in *Folder as Workspace*)
4. **Drag & Drop**: Drag files or folders onto the VeloPad Dock icon or editor window
5. **Terminal**: `open -a VeloPad <path>`

---

## Build from Source

### Native macOS Build

Requirements: Rust (stable), Python 3 + `pillow`

```bash
# Run unit tests
cargo test

# Build release binary
cargo build --release
```

### Docker Cross-Compilation & DMG Packaging

You can build `.app` bundles and run tests inside Docker (`osxcross` + MacOSX 14.5 SDK) without installing a local Rust cross-toolchain:

```bash
# Build Apple Silicon (arm64) dist/VeloPad.app
make build

# Build Intel Mac (x86_64) dist/VeloPad.app
make build-intel

# Package distributable DMG (dist/VeloPad-1.0.0-arm64.dmg + .sha256)
make dmg

# Install to /Applications/VeloPad.app and register with Finder
make install

# Run unit tests inside Docker
make test
```

---

## Release Automation (GitHub Actions)

This repository includes two GitHub Actions workflows:

- **CI** ([`.github/workflows/ci.yml`](.github/workflows/ci.yml)): Runs `cargo test` on macOS runners for every push to `main` and Pull Request.
- **Release macOS DMG** ([`.github/workflows/release.yml`](.github/workflows/release.yml)): Builds, packages, and verifies `.dmg` and `.sha256` artifacts for both Apple Silicon (`arm64`) and Intel (`x86_64`).

### Publishing a New Release

```bash
git tag v1.0.0
git push origin v1.0.0
```

Pushing a `v*` tag automatically:
1. Tests and builds `aarch64-apple-darwin` → `VeloPad-<version>-arm64.dmg` (+ `.sha256`)
2. Builds `x86_64-apple-darwin` → `VeloPad-<version>-x86_64.dmg` (+ `.sha256`)
3. Publishes a **GitHub Release** with both DMGs and SHA-256 checksums attached.

> You can also build test DMGs manually without creating a tag via **Actions → Release macOS DMG → Run workflow**.

---

## Project Structure

```text
.
├── .github/workflows/         # GitHub Actions CI & macOS DMG release workflows
├── docker/                    # osxcross-based macOS cross-compilation Dockerfile
├── macos/                     # Info.plist & app icon resources
├── scripts/                   # Docker build, macOS install, and DMG packaging scripts
├── README.md                  # English documentation (default)
├── README.ko.md               # Korean documentation
└── src/
    ├── main.rs                # Entry point (macOS Finder handler & embedded icon)
    ├── lib.rs                 # Library crate root
    ├── core/                  # GUI-independent engine (document, encoding, search, split_layout, wysiwyg, mermaid, macro, tools, updater)
    ├── storage/               # Settings, shortcut map, crash-safe multi-pane session backup
    ├── theme/                 # XML theme engine (Notepad++ compatible), syntect highlighting, HTML/print export
    ├── platform/              # macOS native Objective-C / Rust FFI bridge
    ├── i18n/                  # Localization (English / 한국어 / 日本語 / 中文)
    └── ui/                    # GUI layer (eframe + egui: app, wysiwyg, preview, panels, icons, fonts)
```

---

## Contributing

Bug reports, feature proposals, and Pull Requests are welcome.

1. Fork this repository and create a feature branch (`git checkout -b feat/my-feature`).
2. Implement your changes and ensure all unit tests pass (`cargo test` or `make test`).
3. Commit and open a Pull Request.

---

## License & Trademarks

This project is an independent open-source project released under the **MIT License**. See [LICENSE](LICENSE) for details.

- VeloPad is written independently from scratch in Rust and contains no source code or assets from other editors.
- Third-party product names and trademarks mentioned in documentation (such as **Notepad++** or **Confluence**) are the property of their respective owners and are referenced solely to describe XML theme format compatibility or editing workflow inspiration. VeloPad is not affiliated with, sponsored by, or endorsed by those projects.
