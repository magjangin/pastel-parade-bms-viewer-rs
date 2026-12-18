[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 専用のスタンドアロン BMS・カバーアート抽出ビューアです。
C#/.NET 10 + Avalonia で作られた `pastel-parade-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
- `PastelParade_Data\*.assets` と `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle` を並列でスキャンし、`MornBeatScore` 形式の譜面を探します。TypeTree のない Unity 6 アセットも直接読み込みます。
- 1 行を 1 小節とみなし、コメント（`//`）、同時ティック（`[ab]`）、空ティック（`0`、`-`、`.`、`_`）を処理します。
- 譜面を `#BMSEDITER_PROFILE pastel_parade` 仕様の `.bms` に戻します。
- `sharedassets*.assets` から `Thumbnail_<Stage>` サムネイル（1600×900、`DXT5Crunched`）を探し、PNG として取り出します。
- 検索・ステージグループ・カバーアートのフィルター、BMS の表示・コピー・保存、元の `score.txt` の表示・保存、WAV マッピングの表示に対応しています。
- チェックした譜面または現在の譜面を抽出します。BMS ファイル（`<Name>.bms`）、元の譜面（`score.txt`）、カバーサムネイル（`cover.png`）のうち、必要なものを選べます。

## BMS 変換仕様
- `#BMSEDITER_PROFILE pastel_parade`
- チャンネル: `1~4`、`v` → `11`、`5~9` → `14`、`i`、`e`、`b`、`f` → `18`、その他 → `12`
- 元の動作文字は `#WAVxx action_<ch>.wav` として残します。
- 1 小節あたり 192 ティックで配置したあと、最大公約数で約分します。

## 技術スタック
- Tauri 2（`tauri-plugin-dialog`）
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `regex`
- React 19 + TypeScript + Vite

UnityFS バンドルと Unity 6 SerializedFile は外部ツールを使わず、Rust のコードで直接読み込みます。

## 必要環境
- Windows
- Node.js と npm
- Rust ツールチェーン（`cargo`）と Tauri v2 のビルド環境
- ゲームのインストールフォルダ: アプリが既定のパスを先に探します。見つからない場合は、アプリ上で直接選択してください。

このビューアは音源を扱わないため、FFmpeg は不要です。

## ビルドと実行
```powershell
npm install
npx tauri dev                 # 開発モードで実行
npx tauri build --no-bundle   # Release の単一実行ファイルを作成
```
実行ファイルは `src-tauri\target\release\pastel-parade-bms-viewer-rs.exe` に作成されます。

## テスト
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。
