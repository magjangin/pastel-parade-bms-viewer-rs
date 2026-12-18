[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 전용 독립 BMS · 커버 추출 뷰어입니다.
C#/.NET 10 + Avalonia로 만든 `pastel-parade-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- `PastelParade_Data\*.assets`와 `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle`을 병렬로 스캔해 `MornBeatScore` 형식 채보를 찾습니다. TypeTree가 없는 Unity 6 에셋도 직접 읽습니다.
- 한 줄을 1마디로 보고, 주석(`//`), 동시 틱(`[ab]`), 빈 틱(`0`, `-`, `.`, `_`)을 처리합니다.
- 채보를 `#BMSEDITER_PROFILE pastel_parade` 규격의 `.bms`로 되돌립니다.
- `sharedassets*.assets`에서 `Thumbnail_<Stage>` 썸네일(1600×900, `DXT5Crunched`)을 찾아 PNG로 꺼냅니다.
- 검색·스테이지 그룹·커버 필터, BMS 보기·복사·저장, 원본 `score.txt` 보기·저장, WAV 매핑 보기를 지원합니다.
- 체크한 채보나 현재 채보를 추출합니다. BMS 파일(`<Name>.bms`), 원본 채보(`score.txt`), 커버 썸네일(`cover.png`) 중 원하는 것을 고를 수 있습니다.

## BMS 변환 규격
- `#BMSEDITER_PROFILE pastel_parade`
- 채널: `1~4`, `v` → `11`, `5~9` → `14`, `i`, `e`, `b`, `f` → `18`, 나머지 → `12`
- 원본 동작 문자는 `#WAVxx action_<ch>.wav`로 남깁니다.
- 마디당 192틱으로 배치한 뒤 최대공약수로 줄입니다.

## 기술 스택
- Tauri 2 (`tauri-plugin-dialog`)
- Rust: `rayon`, `lz4_flex`, `lzma-rs`, `texture2ddecoder`, `png`, `regex`
- React 19 + TypeScript + Vite

UnityFS 번들과 Unity 6 SerializedFile은 외부 도구 없이 Rust 코드로 직접 읽습니다.

## 준비물
- Windows
- Node.js와 npm
- Rust 툴체인(`cargo`)과 Tauri v2 빌드 환경
- 게임 설치 폴더: 앱이 기본 경로를 먼저 찾아보고, 없으면 앱에서 직접 고르면 됩니다.

이 뷰어는 음원을 다루지 않아서 FFmpeg가 필요 없습니다.

## 빌드 및 실행
```powershell
npm install
npx tauri dev                 # 개발 모드로 실행
npx tauri build --no-bundle   # Release 단일 실행 파일 만들기
```
실행 파일은 `src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`에 만들어집니다.

## 테스트
```powershell
cd src-tauri
cargo test --release -- --nocapture
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.
