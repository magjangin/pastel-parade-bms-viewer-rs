[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> この文書は韓国語 README の翻訳です。

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 専用のスタンドアロン BMS・カバーアート抽出ビューアです。
C#/.NET 10 + Avalonia で作られた `pastel-parade-bms-viewer` を **Tauri v2 + Rust + React** に移植したバージョンです。

## 主な機能
- 曲リスト：ゲーム画面のように左端にジャケットを表示し、ステージ名と曲名で表示します。タイトル・ファイルで検索できます。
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
- 1 小節あたり 768 ティックで配置したあと、最大公約数で約分します。

## BMS 出力ルール
- **オフセット:** MornBeatScore の譜面には音源時刻の基準点（最初の拍の位置）がないため、`#BMSEDITER_OFFSET` は書きません。小節 0 を音源 0 秒とみなすので、必要ならエディタで合わせてください。
- **重なりの処理:** 同じチャンネル・同じ位置のイベントは上書きしません。重なる場合（同時ノート）はもう一方を 1/768 小節間隔の隣の空き位置（単ノートは最大 4 つ先）へ移します。空きがない場合のみ統合し、件数を警告で表示します。
- **メタデータ行:** `bpm 150`、`BPM: 145`、`title=...` のように `:`・`=` を含む行や BPM だけの行は小節として読みません（BPM 値はそのまま `#BPM` に書きます）。
- **警告・エラー表示:** 変換警告は BMS タブの黄色いボックスと抽出結果に、保存失敗などのエラーはステータスバーと抽出結果に理由付きで表示されます。
- **ファイル名:** 禁止文字（`<>:"/\|?*`）と制御文字は `_` に置き換え、120 文字で切ってから末尾の空白・ピリオドを削除します。`CON`・`PRN`・`AUX`・`NUL`・`COM1`–`COM9`・`LPT1`–`LPT9`（大文字小文字・拡張子を問わない）には `_` を付け、1 回の抽出内で重複する名前には番号を付けます。
- **エンコード・安全処理:** 先頭の UTF-8 BOM を除去し、`#TITLE` やアクション文字の制御文字・改行を整理します。非有限または 0 以下の BPM は `120` にフォールバックします。ファイル保存・抽出は同じフォルダ内の一時ファイルに書いてから原子的に置換し、失敗時の破損や一時ファイルの残留を防ぎます。抽出時にマッチしたカバーのデコードに失敗した場合は警告を表示します。

## 既知の制限
- 音源時刻の基準点がないためオフセットは計算しません。実際のゲーム音源での同期検証もまだ行っていません。
- 譜面内の BPM 変化には対応しておらず、最初に見つかった BPM だけを使います。
- 同じチャンネルで重なる同時ノート（例: `[12]`）は 1/768 小節（120 BPM で約 2.6 ms）間隔の 2 つのノートになります。
- アクション文字の種類が 255 を超えると、超過分は出力されず警告のみ表示されます。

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
npx tsc --noEmit
npm run build
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets
```
ゲームフォルダが見つからない場合、実際のゲームフォルダを使うテストはスキップされます。
