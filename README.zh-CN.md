[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

> 本文是韩文 README 的翻译。

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 专用的独立 BMS · 封面图提取查看器。
本项目是将基于 C#/.NET 10 + Avalonia 开发的 `pastel-parade-bms-viewer` 移植到 **Tauri v2 + Rust + React** 的版本。

## 主要功能
- 曲目列表：像游戏里一样在最左侧显示封面，并显示关卡名和曲名；可按标题或文件搜索。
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

## BMS 输出规则
- **偏移：** MornBeatScore 谱面没有音频时刻基准（第一拍的位置），因此不写入 `#BMSEDITER_OFFSET`。第 0 小节视为音频 0 秒，如有需要请在编辑器中手动对齐。
- **重叠处理：** 同一通道同一位置的事件不会被覆盖。仅对发生重叠、或 192 细分会使位置被取整的小节行，把细分提高到 384、768；若在 768 仍重叠（同时音符），把另一事件移到相邻 1/768 小节的空位（单音符最多移 4 格）。只有找不到空位时才合并，并以警告显示数量。
- **元数据行：** 像 `bpm 150`、`BPM: 145`、`title=...` 这样含 `:`/`=` 或只写 BPM 的行不会被当作小节读取（BPM 值仍写入 `#BPM`）。
- **警告与错误：** 转换警告显示在 BMS 标签页的黄色框和导出结果中；保存失败等错误会连同原因显示在状态栏和导出结果中。
- **文件名：** 禁用字符（`<>:"/\|?*`）和控制字符替换为 `_`，截断到 120 个字符后去掉末尾空格和句点。`CON`、`PRN`、`AUX`、`NUL`、`COM1`–`COM9`、`LPT1`–`LPT9`（不区分大小写，带不带扩展名均算）会加 `_`，同一次导出内重名的文件会加编号。
- **编码与安全处理：** 会移除开头的 UTF-8 BOM，清理 `#TITLE` 和动作字符中的控制字符与换行符，非有限或小于等于 0 的 BPM 回退为 `120`。导出时若已匹配的封面解码失败，会显示警告。

## 已知限制
- 没有音频时刻基准，因此不计算偏移，也尚未用实际游戏音频验证同步。
- 不支持谱面内的 BPM 变化，只使用最先找到的一个 BPM。
- 同一通道上重叠的同时音符（如 `[12]`）会变成相隔 1/768 小节（120 BPM 时约 2.6 ms）的两个音符。
- 动作字符种类超过 255 个时，超出部分不会输出，只显示警告。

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
npx tsc --noEmit
npm run build
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets
```
如果找不到游戏文件夹，将跳过针对实际游戏文件夹的测试。
