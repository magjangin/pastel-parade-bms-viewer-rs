[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 专用的独立 BMS · 封面图提取查看器。
本项目是将基于 C#/.NET 10 + Avalonia 开发的 `pastel-parade-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 并行扫描 `PastelParade_Data\*.assets` 和 `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle`，查找 `MornBeatScore` 格式的谱面。没有 TypeTree 的 Unity 6 资源也能直接读取。
- 将一行视为 1 小节，并处理注释（`//`）、同时 tick（`[ab]`）和空 tick（`0`、`-`、`.`、`_`）。
- 将谱面还原为 `#BMSEDITER_PROFILE pastel_parade` 规格的 `.bms`。
- 从 `sharedassets*.assets` 中查找 `Thumbnail_<Stage>` 缩略图（1600×900，`DXT5Crunched`）并提取为 PNG。
- 支持搜索·关卡分组·封面筛选、BMS 查看·复制·保存、原始 `score.txt` 查看·保存，以及查看 WAV 映射。
- 可导出勾选的谱面或当前谱面。可从 BMS 文件（`<Name>.bms`）、原始谱面（`score.txt`）、封面缩略图（`cover.png`）中任选所需内容。

## BMS 转换规格
- `#BMSEDITER_PROFILE pastel_parade`
- 通道：`1~4`、`v` → `11`，`5~9` → `14`，`i`、`e`、`b`、`f` → `18`，其余 → `12`
- 原始动作字符保留为 `#WAVxx action_<ch>.wav`。
- 按每小节 192 tick 排布后，再用最大公约数化简。

## 技术栈
- Tauri 2（`tauri-plugin-dialog`）
- Rust：`rayon`、`lz4_flex`、`lzma-rs`、`texture2ddecoder`、`png`、`regex`
- React 19 + TypeScript + Vite

UnityFS 资源包和 Unity 6 SerializedFile 均由 Rust 代码直接读取，无需外部工具。

## 环境要求
- Windows
- Node.js 和 npm
- Rust 工具链（`cargo`）和 Tauri v2 构建环境
- 游戏安装目录：应用会先查找默认路径，找不到时在应用中手动选择即可。

本查看器不处理音频，因此不需要 FFmpeg。

## 构建与运行
```powershell
npm install
npx tauri dev                 # 以开发模式运行
npx tauri build --no-bundle   # 生成 Release 单文件可执行程序
```
可执行文件会生成在 `src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`。

## 测试
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。
