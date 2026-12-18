[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> This is a translation of the Korean README.

# pastel-parade-bms-viewer-rs

A standalone viewer for **Pastel☆Parade** that extracts BMS and cover art.
It is a port of `pastel-parade-bms-viewer` (built with C#/.NET 10 + Avalonia) to **Tauri v2 + Rust + React**.

## Features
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
- Notes are placed at 192 ticks per measure, then reduced by the greatest common divisor.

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
cd src-tauri
cargo test --release -- --nocapture
```
If the game folder is not found, the tests against the real game folder are skipped.
