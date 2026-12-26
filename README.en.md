[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# pastel-parade-bms-viewer-rs

A standalone viewer for **Pastel☆Parade** that extracts BMS and cover art.
It is a port of `pastel-parade-bms-viewer` (built with C#/.NET 10 + Avalonia) to **Tauri v2 + Rust + React**.

## Features
- Song list: jackets on the left like the in-game list, with stage and song titles; search by title or file
- Scans `PastelParade_Data\*.assets` and `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle` in parallel to find charts in the `MornBeatScore` format. It also reads Unity 6 assets that have no TypeTree directly.
- Treats each line as one measure and handles comments (`//`), simultaneous ticks (`[ab]`) and empty ticks (`0`, `-`, `.`, `_`).
- Converts charts back to `.bms` in the `#BMSEDITER_PROFILE pastel_parade` format.
- Finds the `Thumbnail_<Stage>` thumbnails (1600×900, `DXT5Crunched`) in `sharedassets*.assets` and extracts them as PNG.
- Supports search, stage group and cover filters, viewing, copying and saving BMS, viewing and saving the original `score.txt`, and viewing the WAV mapping.
- Extracts the checked charts or the current chart. You can choose any of: the BMS file (`<Name>.bms`), the original chart (`score.txt`) and the cover thumbnail (`cover.png`).

## BMS Conversion Format
- `#BMSEDITER_PROFILE pastel_parade`
- Channels: `1~4`, `v` → `11`, `5~9` → `14`, `i`, `e`, `b`, `f` → `18`, everything else → `12`
- The original action characters are kept as `#WAVxx action_<ch>.wav`.
- Notes are placed at 768 ticks per measure, then reduced by the greatest common divisor.

## BMS Output Rules
- **Offset:** MornBeatScore files have no audio time anchor (where the first beat falls), so `#BMSEDITER_OFFSET` is not written. Measure 0 is treated as audio 0 s; adjust it in the editor if needed.
- **Collisions:** events that land on the same channel and slot are never overwritten. If they collide (simultaneous notes), the other event moves to a free slot 1/768 measure away (up to 4 slots for tap notes). Only when no slot is free are events merged, and the count is shown as a warning.
- **Metadata lines:** lines such as `bpm 150`, `BPM: 145` or `title=...` (containing `:`/`=`, or only a BPM) are not read as measures (the BPM value still goes to `#BPM`).
- **Warnings and errors:** conversion warnings appear in the yellow box on the BMS tab and in the export results; errors such as failed saves appear in the status bar and the export results with the reason.
- **File names:** forbidden characters (`<>:"/\|?*`) and control characters become `_`, names are cut to 120 characters and trailing spaces/dots are removed. `CON`, `PRN`, `AUX`, `NUL`, `COM1`–`COM9` and `LPT1`–`LPT9` (any case, with or without extension) get a `_`, and duplicate names within one export get a number.
- **Encoding & safety:** leading UTF-8 BOMs are stripped, control characters/newlines in `#TITLE` and action characters are sanitized, and non-finite or non-positive BPM values fall back to `120`. File saves and exports write to a temporary file in the same directory and replace atomically, preventing partial corruption and leftover temp files on failure. If a matched cover fails to decode during export, a warning is shown.

## Known Limitations
- There is no audio time anchor, so no offset is computed. Sync has not yet been verified against the actual game audio either.
- BPM changes inside a score are not supported; only the first BPM found is used.
- Simultaneous notes on the same channel (e.g. `[12]`) become two notes 1/768 measure apart (about 2.6 ms at 120 BPM).
- If there are more than 255 distinct action characters, the extra ones are not written; only a warning is shown.

## Tech Stack
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `regex`
- React 19 + TypeScript + Vite

UnityFS bundles and Unity 6 SerializedFile are read directly in Rust code, with no external tools.

## Requirements
- Windows
- Node.js and npm
- Rust toolchain (`cargo`) and a Tauri v2 build environment
- Game installation folder: the app checks the default paths first; if it finds none, pick the folder in the app.

This viewer does not handle audio, so FFmpeg is not needed.

## Build & Run
```powershell
npm install
npx tauri dev                 # Run in development mode
npx tauri build --no-bundle   # Build a single Release executable
```
The executable is created at `src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`.

## Tests
```powershell
npx tsc --noEmit
npm run build
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets
```
If the game folder is not found, the tests against the real game folder are skipped.
