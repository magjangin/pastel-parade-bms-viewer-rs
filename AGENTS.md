# pastel-parade-bms-viewer-rs (`AGENTS.md`)

**Pastel☆Parade (Steam App ID `2685840`)** 전용 독립 BMS 뷰어 & 추출기의 **Tauri v2 + Rust + React** 완전 이식판.

## 1. 대상 게임 및 스캔 구조
- **기본 게임 경로:** `H:\steam\steamapps\common\PastelParade` (Steam Build `23822152`, LastUpdated `2026-06-22`, `AutoUpdateBehavior=0` 미고정)
- **런타임 엔진:** Unity 6 (TypeTree 미포함 `.assets` + Addressables UnityFS `.bundle`)
- **스캔 대상 (`rayon` 병렬 스캔):**
  - `PastelParade_Data\*.assets` (`sharedassets*.assets`, `resources.assets` 등) — 파일당 **1회 읽기/파싱**으로 `Thumbnail_*` 커버와 채보를 동시 수집
  - `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle` (`UnityBundle::open_assets_only`로 메타데이터 영역만 해제)
- **채보 파싱 (`src-tauri/src/morn_beat_parser.rs`):**
  - `MornBeatScore` 형식 판별(`looks_like_morn_beat_score`) 및 파싱(`parse_chart`)
  - 선두 UTF-8 BOM(`\u{FEFF}`) 제거, 제어 문자 제외, 비유한/0 이하 `default_bpm`의 `120.0` 폴백
  - 한 줄 = 1마디, `//` 주석 제거, `[ab]` 동시 틱 지원, `0`/`-`/`.`/`_` 등 빈 틱 처리
  - 채널 매핑: `1~4, v` → `11` (기본/좌측), `5~9` → `14` (보조/우측), `i, e, b, f` → `18` (연출/종료), 기타 → `12`
- **BMS 역변환 (`src-tauri/src/bms_exporter.rs`):**
  - `#BMSEDITER_PROFILE pastel_parade`, 192틱 GCD 압축, 원본 액션 문자를 `#WAVxx action_<ch>.wav`로 보존
  - `#TITLE` 개행·제어 문자 정화, `format_bpm` 비유한/0/`-0` 안전 폴백(`120`), 거대 `beat` 마디 클램핑
  - 겹치거나 반올림되는 마디 줄은 384/768로 세분화해 덮어쓰지 않음, 메타데이터 줄(`bpm 150`, `key: value`)은 마디로 읽지 않음, 음원 기준점이 없어 `#BMSEDITER_OFFSET`은 쓰지 않음 (README "BMS 출력 규칙" 참고)
- **커버 썸네일 디코딩 (`src-tauri/src/scanner.rs`, `src-tauri/src/unity_bundle.rs`):**
  - `sharedassets*.assets`(+ `.resS`)에서 `Thumbnail_<Stage>` (`1600×900`, `DXT5Crunched`) 인덱싱 (`X`/`Y`/`Z` 접미사 제거 폴백 및 최장 키 결정론적 부분 일치 포함)
  - Unity 6 TypeTree 미포함 `Texture2D` 직접 바이너리 리더 + `texture2ddecoder::decode_unity_crunch` + 제자리(in-place) 상하 반전 PNG 인코딩
  - 공유 `.resS` 안전 리더(`read_external_ress`: 경로 탈출·`:` NTFS ADS 차단, 파일 크기 검증, `try_reserve_exact`), 텍스처 해상도 상한(`16384×16384`) 및 체크드 곱셈·`try_reserve_exact` 가드

## 2. 프로젝트 구성
- **프론트엔드 (`src/`):** React 19 + TypeScript + Vite (dev port `1425`), 다크 모드 UI
  - 게임 폴더 선택/스캔, 검색·스테이지 그룹·커버 필터, 체크박스 일괄 선택/추출, BMS 뷰어/원본 `score.txt`/WAV 매핑/일괄 추출 탭
  - 스캔·상세 로드 요청 토큰으로 경합 조건(stale response) 방지, 재스캔 시 상세 로딩 상태 초기화, 중복 추출 진입 가드, StrictMode 정리 가드, 다이얼로그 예외 처리, 저장 기본 파일명 정화(120자·Windows 예약 장치 이름 포함), 내보내기 옵션 미선택 방지
- **백엔드 (`src-tauri/src/`):**
  - `unity_bundle.rs`: UnityFS 번들(`open_assets_only`, `info_at_end` 헤더 겹침 차단, LZMA `memlimit`/블록 크기 상한, LZ4 `decompress_into`, 정렬 경계 검증), Unity 6 `SerializedFile` 직접 리더(버전 `14..=99`·`data_offset`/`byte_start` 오버플로·음수 `type_id` 가드, `read_node` 중첩 깊이/0바이트 `Array` 루프 가드), 공유 `.resS` 리더(`read_external_ress`)
  - `morn_beat_parser.rs`: `MornBeatScore` 파서 (UTF-8 BOM 제거, 제어 문자 제외, BPM 폴백)
  - `bms_exporter.rs`: BMS 익스포터 (`#TITLE` 정화, BPM 폴백, 충돌 없는 192→384→768 그리드)
  - `scanner.rs`: 단일 패스 `.assets` + 번들 `rayon` 병렬 스캔, 고유 채보 ID 중복 해소, 커버 디코딩·경고 로깅, 단일/일괄 패키지 추출(`export_batch` 커버 `.assets` 파일당 1회 적재 캐시, `<Name>.bms`, `score.txt`, `cover.png`)
  - `lib.rs`: Tauri IPC 커맨드 (`get_default_path`, `scan_library`, `load_chart_detail`, `export_charts`, `save_text_file`, `open_folder`), `Mutex` poison 복구, `export_charts`/`save_text_file` 입력 검증, `open_folder` 디렉터리 전용 가드 및 단위·실측 테스트
- **Tauri 식별자:** `com.hwayoungwang.pastel-parade-bms-viewer-rs` / Product Name: `Pastel Parade BMS Viewer RS`

## 3. 실측 검증 결과 (`H:\steam\steamapps\common\PastelParade`)
- **스캔 결과:** 75개 공식 채보 발견 (커버 매칭 38개), 단일 패스 `.assets` 병렬 인덱싱 **66~148 ms** (웜 캐시 기준; 이전 이중 스캔 604 ms)
- **샘플 BMS (`_Score_2-2Y`):** 81,402 bytes (마디 109, 노트 465, WAV 12 — 충돌 보존 768 세분화 포함)
- **샘플 커버 (`_Score_2-2Y` → `Thumbnail_2-2Y`):** `1600×900` `DXT5Crunched` → PNG 386,621 bytes 디코딩 성공 (최장 키 결정론적 매칭으로 `Thumbnail_2-2Y` 정확 매칭)

## 4. 빌드 및 테스트 명령
```powershell
cd "H:\source\repos\pastel-parade-bms-viewer-rs"
npm install
npx tsc --noEmit
npm run build

cd "H:\source\repos\pastel-parade-bms-viewer-rs\src-tauri"
cargo test --release -- --nocapture
cargo clippy --all-targets

cd "H:\source\repos\pastel-parade-bms-viewer-rs"
npx tauri build --no-bundle
```
- **Release 단일 실행 파일:** `H:\source\repos\pastel-parade-bms-viewer-rs\src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`

- **마디 첫머리의 동시 노트(2026-12-22):** 마디 첫 칸에는 앞(-1) 칸이 없어 세 개가 겹치면 하나를 잃었다(튜토리얼 4개 채보, 17개). 단노트는 `0, +1, -1, +2, -2, +3, -3, +4` 순으로 빈 칸을 찾는다(한 순간에 같은 채널로 최대 5개까지 겹침).
- **채보 판별(2026-12-22):** 이름이 `Score_`/`_Score_`로 시작하면 표기 문자만 확인한다. **실패했던 방법:** "한 줄 4~80자에 `0`이 두 개 이상"이라는 줄 모양 규칙은 마디가 `0`, `506`, `[46]`처럼 짧거나 48칸으로 긴 본편 채보 24개(`Score_1-4`, `Score_4-2`, `Score_4-5`, `Score_Parade` 등)를 경고 없이 빠뜨렸다. `_`는 빈 칸이다.
