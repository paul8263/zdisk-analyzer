# ZDisk Analyzer

English | [简体中文](README_CN.md)

A Windows disk space analyzer built with Rust + GPUI, inspired by WizTree and DaisyDisk.

## Features

### Drives and Scanning

- Lists local fixed and removable drives with capacity usage; the sidebar can be expanded or collapsed (collapsed by default as a narrow rail) and refreshed manually
- Scans drives or any folder (standard multi-threaded traversal; NTFS volume roots support direct MFT fast scanning)
- Fast scan (MFT) requires administrator privileges, an NTFS file system, and a drive root path; when available it is used automatically, otherwise the scan falls back to the standard scan and explains why in the UI
- When not running as administrator, a one-click "Restart as Administrator" action is available in the sidebar
- Folder picker dialog, drag-and-drop a folder onto the window, and pass an initial directory on the command line
- Cancel scans, live progress, error statistics, and a scan result overview

### Views and Analysis

- **Treemap**
  - Folders expand by the area they actually occupy: large folders keep showing children while small folders stay as a single tile
  - Folder headers show a folder icon; terminal folders show their size; labels hide or truncate when space is tight
  - Hover highlighting with a cursor-anchored tooltip; drill-down and go-up transitions animate with zoom and cross-fades
- **Sunburst**
  - Adjust visible levels (1–5 rings, default 2) with the slider in the top-left corner
  - The center shows the current folder name and size; click the center to go up; drill-down and go-up are animated
- **Large Files**
  - Scope: current folder / whole scan
  - Minimum size filter: All, 1 MB, 10 MB, 100 MB, 1 GB
  - Sort: by size / by time / by name; search by file name or path
  - Lists up to the 1000 largest files; mark for deletion, show in chart, or reveal in Explorer
- **Duplicate Files**
  - Scope: current folder / whole scan; minimum size: 1 KB, 1 MB, 10 MB, 100 MB
  - Multi-phase detection: collect candidate files → quick fingerprint prefilter → full content hashing (BLAKE3) → build duplicate groups
  - Groups are sorted by file size descending; search and expand each group to see all copies
  - Per group: "Keep the Oldest Modified Copy" or "Keep the Shortest Path Copy"; also mark individual files, reveal in Explorer, or show in chart
  - Supports cancelling and rescanning, with progress and bytes-hashed statistics

### Details and Deletion Basket

- **Details panel**: for a selected file or folder, shows size, share of current view / total scan, parent folder and sibling rank, file/folder counts, average file size, largest child, created/modified/accessed times, and attribute badges
- Folder details include a "Top children" list (sort by size / name / time; first 10 shown by default, expandable) plus asynchronously computed File Types Top 5, Largest Files Top 5, and Recently Modified Top 5
- Folder details can "Mark All" children, and the context menu offers "Mark All Children" or "Rescan from This Folder"
- **Deletion basket**: a bottom panel that can be collapsed/expanded and resized by dragging
  - Search by name, filter by state (All / Failed / Missing / Ready), sort (Added / Size ↓ / Size ↑ / Name)
  - Clear list, remove an item, retry failed items, or delete all to the Recycle Bin (with confirmation)
  - Statistics and basket item states update automatically after moving items to the Recycle Bin

### Interaction

- In treemap/sunburst views: single click selects; click the header of a selected folder (treemap), a selected sunburst sector, or double-click a folder to drill down
- Double-click a file to reveal it in Explorer; use breadcrumbs or `Backspace` to go up
- Arrow keys move the selection, `Enter` drills down / locates, `Space` marks or unmarks for deletion
- Context menu: mark/unmark for deletion, show in Explorer, copy path, show in chart, rescan from this folder, mark all children
- In list views: single click selects, double-click reveals in Explorer, `Space` marks for deletion

### Interface Language

- Supports Simplified Chinese and English
- On startup the language follows the system locale: Simplified/Traditional Chinese use Simplified Chinese, all other languages use English
- Switch manually from the More menu at the far right of the toolbar: 简体中文 / English / Follow System
- The preference is stored in `%APPDATA%\zdisk-analyzer\settings.ini`

## Build and Run

Requires Windows 10+, a stable Rust toolchain (MSVC), and VS Build Tools.

```bash
cargo build --release
cargo run --release
# Or pass the folder to analyze directly
cargo run --release -- D:\projects\zdisk-analyzer
```

### Portable Build

`.cargo/config.toml` enables `+crt-static` for `x86_64-pc-windows-msvc`, so release
builds statically link the MSVC runtime and the resulting single exe runs without
installing the VC++ redistributable.

```powershell
powershell -ExecutionPolicy Bypass -File scripts\build-portable.ps1
```

The script builds the release binary and creates
`zdisk-analyzer-<version>-windows-x64-portable.zip` under `dist/` (containing
`zdisk-analyzer.exe`, `README.md`, and `README_CN.md`).

Run tests:

```bash
cargo test
```

## Application Icon

- `assets/icon.svg`: vector source (dark rounded background + colored segmented ring + letter Z)
- `assets/icon.ico` and `assets/icon-{16,24,32,48,64,128,256}.png`: multi-size bitmaps
- `scripts/generate-icon.ps1`: regenerates all PNGs and the ICO
- `build.rs` embeds `assets/icon.ico` into the exe via `embed-resource`, so Explorer, the taskbar, and the window title bar show the icon

## About `vendor/`

`gpui 0.3.0` and `gpui-macros 0.3.0` use standard library APIs that are not yet stable
(`std::mem::DropGuard`, `str::trim_prefix`), which prevents building on a stable toolchain.
`vendor/gpui` and `vendor/gpui-macros` are local copies of the crates.io versions with minimal
replacements (`DropGuard` implemented locally, `trim_prefix` replaced with
`strip_prefix(...).unwrap_or(...)`), enabled through `[patch.crates-io]` in `Cargo.toml`.

## Fast Scan (MFT)

- Requires administrator privileges, an NTFS file system, and a drive root path.
- When these conditions are not met, the scan automatically falls back to the standard scan and explains why in the UI.
- MFT mode reports logical file sizes; sparse/compressed files and hard links may produce slightly different results than the standard traversal.

## Project Layout

```
src/
  main.rs        Entry point and window creation
  app.rs         Root view state and interaction logic
  i18n.rs        Language detection, translations, and preference persistence
  scan/          Tree model, standard traversal, MFT scanning, drive enumeration
  analysis/      Large file and duplicate file analysis
  viz/           Treemap / sunburst layout and color palette
  ui/            Toolbar, sidebar, chart, details panel, status bar, dialogs, icons
  platform/      Admin detection, elevation restart, Explorer reveal, Recycle Bin deletion
  util/          Byte/time formatting and long path handling
assets/          Application icon (SVG / PNG / ICO)
resources/       Windows resource script (embeds the exe icon)
scripts/         Icon generation and portable packaging scripts
```
