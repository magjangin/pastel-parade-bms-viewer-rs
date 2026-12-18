# pastel-parade-bms-viewer-rs (`AGENTS.md`)

**Pastel☆Parade (Steam App ID `2685840`)** 전용 독립 BMS 뷰어 & 추출기의 **Tauri v2 + Rust + React** 완전 이식판.

## 1. 대상 게임 및 스캔 구조
- **기본 게임 경로:** `H:\steam\steamapps\common\PastelParade`
- **런타임 엔진:** Unity 6 (TypeTree 미포함 `.assets` + Addressables UnityFS `.bundle`)
- **스캔 대상 (`rayon` 병렬 스캔):**
  - `PastelParade_Data\*.assets` (`sharedassets*.assets`, `resources.assets` 등)
  - `PastelParade_Data\StreamingAssets\aa\StandaloneWindows64\*.bundle` (`UnityBundle::open_assets_only`로 메타데이터 영역만 해제)
- **채보 파싱 (`src-tauri/src/morn_beat_parser.rs`):**
  - `MornBeatScore` 형식 판별(`looks_like_morn_beat_score`) 및 파싱(`parse_chart`)
  - 한 줄 = 1마디, `//` 주석 제거, `[ab]` 동시 틱 지원, `0`/`-`/`.`/`_` 등 빈 틱 처리
  - 채널 매핑: `1~4, v` → `11` (기본/좌측), `5~9` → `14` (보조/우측), `i, e, b, f` → `18` (연출/종료), 기타 → `12`
- **BMS 역변환 (`src-tauri/src/bms_exporter.rs`):**
  - `#BMSEDITER_PROFILE pastel_parade`, 192틱 GCD 압축, 원본 액션 문자를 `#WAVxx action_<ch>.wav`로 보존
  - 겹치거나 반올림되는 마디 줄은 384/768로 세분화해 덮어쓰지 않음, 메타데이터 줄(`bpm 150`, `key: value`)은 마디로 읽지 않음, 음원 기준점이 없어 `#BMSEDITER_OFFSET`은 쓰지 않음 (README "BMS 출력 규칙" 참고)
- **커버 썸네일 디코딩 (`src-tauri/src/scanner.rs`, `src-tauri/src/unity_bundle.rs`):**
  - `sharedassets*.assets`(+ `.resS`)에서 `Thumbnail_<Stage>` (`1600×900`, `DXT5Crunched`) 인덱싱 (`X`/`Y`/`Z` 접미사 제거 폴백 포함)
  - Unity 6 TypeTree 미포함 `Texture2D` 직접 바이너리 리더 + `texture2ddecoder::decode_unity_crunch` + 상하 반전 PNG 인코딩

## 2. 프로젝트 구성
- **프론트엔드 (`src/`):** React 19 + TypeScript + Vite (dev port `1425`), 다크 모드 UI
  - 게임 폴더 선택/스캔, 검색·스테이지 그룹·커버 필터, 체크박스 일괄 선택/추출, BMS 뷰어/원본 `score.txt`/WAV 매핑/일괄 추출 탭
- **백엔드 (`src-tauri/src/`):**
  - `unity_bundle.rs`: UnityFS 번들(`open_assets_only`) 및 Unity 6 `SerializedFile` 직접 리더
  - `morn_beat_parser.rs`: `MornBeatScore` 파서
  - `bms_exporter.rs`: BMS 익스포터
  - `scanner.rs`: `rayon` 병렬 스캔, 커버 디코딩, 단일/일괄 패키지 추출 (`<Name>.bms`, `score.txt`, `cover.png`)
  - `lib.rs`: Tauri IPC 커맨드 (`get_default_path`, `scan_library`, `load_chart_detail`, `export_charts`, `save_text_file`, `open_folder`) 및 단위·실측 테스트
- **Tauri 식별자:** `com.hwayoungwang.pastel-parade-bms-viewer-rs` / Product Name: `Pastel Parade BMS Viewer RS`

## 3. 실측 검증 결과 (`H:\steam\steamapps\common\PastelParade`)
- **스캔 결과:** 51개 공식 채보 발견 (커버 매칭 25개), `rayon` 병렬 인덱싱 **604 ms**
- **샘플 BMS (`_Score_2-2Y`):** 3,558 bytes (마디 109, 노트 465, WAV 12)
- **샘플 커버 (`_Score_2-2Y` → `Thumbnail_2-2`):** `1600×900` `DXT5Crunched` → PNG 285,031 bytes 디코딩 성공

## 4. 빌드 및 테스트 명령
```powershell
cd "H:\source\repos\pastel-parade-bms-viewer-rs"
npm install
npm run build

cd "H:\source\repos\pastel-parade-bms-viewer-rs\src-tauri"
cargo test --release -- --nocapture

cd "H:\source\repos\pastel-parade-bms-viewer-rs"
npx tauri build --no-bundle
```
- **Release 단일 실행 파일:** `H:\source\repos\pastel-parade-bms-viewer-rs\src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`
