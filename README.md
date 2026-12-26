[한국어](README.md) · [English](README.en.md) · [日本語](README.ja.md) · [简体中文](README.zh-CN.md)

# pastel-parade-bms-viewer-rs

**Pastel☆Parade** 전용 독립 BMS · 커버 추출 뷰어입니다.
C#/.NET 10 + Avalonia로 만든 `pastel-parade-bms-viewer`를 **Tauri v2 + Rust + React**로 옮긴 버전입니다.

## 주요 기능
- 곡 목록: 게임 화면처럼 맨 왼쪽에 자켓이 보이고 스테이지·노래 제목(한국어)으로 보여 주며, 제목·파일로 검색됩니다.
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
- 마디당 768틱으로 배치한 뒤 최대공약수로 줄입니다.

## BMS 출력 규칙
- **오프셋:** MornBeatScore 악보에는 음원 시각 기준점(첫 박의 위치)이 없어 `#BMSEDITER_OFFSET`을 쓰지 않습니다. 마디 0을 음원 0초로 보며, 필요하면 에디터에서 직접 맞춰야 합니다.
- **겹침 처리:** 같은 채널·같은 칸에 이벤트가 겹쳐도 덮어쓰지 않습니다. 겹치면(동시 노트) 다른 이벤트를 1/768 마디 간격의 옆 빈 칸(단노트는 최대 4칸)으로 옮깁니다. 그래도 자리가 없을 때만 합치고 개수를 경고로 알립니다.
- **메타데이터 줄:** `bpm 150`, `BPM: 145`, `title=...`처럼 `:`·`=`가 있거나 BPM만 적힌 줄은 마디로 읽지 않습니다(BPM 값은 그대로 `#BPM`에 씁니다).
- **경고·오류 표시:** 변환 경고는 BMS 탭의 노란 상자와 추출 결과에, 저장 실패 등 오류는 상태 표시줄과 추출 결과에 사유와 함께 나타납니다.
- **파일 이름:** 금지 문자(`<>:"/\|?*`)와 제어 문자는 `_`로 바꾸고, 120자로 자른 뒤 끝의 공백·마침표를 지웁니다. `CON`·`PRN`·`AUX`·`NUL`·`COM1`–`COM9`·`LPT1`–`LPT9`(대소문자·확장자 무관)에는 `_`를 붙이고, 한 번의 추출 안에서 겹치는 이름에는 번호를 붙입니다.
- **인코딩·안전 처리:** 선두 UTF-8 BOM을 제거하고 `#TITLE`·액션 문자의 제어 문자·개행을 정리하며, 비유한/0 이하 BPM은 `120`으로 폴백합니다. 파일 저장·추출은 같은 폴더의 임시 파일에 쓴 뒤 원자적으로 교체해 실패 시 원본 손상과 잔여 임시 파일을 방지합니다. 추출 시 커버가 매칭된 채보의 디코딩에 실패하면 경고를 표시합니다.

## 알려진 한계
- 음원 시각 기준점이 없어 오프셋을 계산하지 않습니다. 실제 게임 음원과 맞춰 본 싱크 검증도 아직 없습니다.
- 악보 안의 BPM 변화는 지원하지 않고, 처음 찾은 BPM 하나만 씁니다.
- 같은 채널에 겹친 동시 노트(예: `[12]`)는 1/768 마디(120 BPM에서 약 2.6 ms) 간격의 두 노트가 됩니다.
- 액션 문자 종류가 255개를 넘으면 초과분은 출력되지 않고 경고만 표시됩니다.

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
npx tsc --noEmit
npm run build
cd src-tauri
cargo test --release -- --nocapture
cargo clippy --all-targets
```
게임 폴더를 찾지 못하면 실제 게임 폴더 테스트는 건너뜁니다.
