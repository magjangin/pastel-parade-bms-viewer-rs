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
  - `#BMSEDITER_PROFILE pastel_parade`, 768틱 GCD 압축, 원본 액션 문자를 `#WAVxx action_<ch>.wav`로 보존
  - `#TITLE` 개행·제어 문자 정화, `format_bpm` 비유한/0/`-0` 안전 폴백(`120`), 거대 `beat` 마디 클램핑
  - 한 마디 768분할에 놓고 겹치면 이웃 칸으로 옮겨 덮어쓰지 않음, 메타데이터 줄(`bpm 150`, `key: value`)은 마디로 읽지 않음, 음원 기준점이 없어 `#BMSEDITER_OFFSET`은 쓰지 않음 (README "BMS 출력 규칙" 참고)
- **커버 썸네일 디코딩 (`src-tauri/src/scanner.rs`, `src-tauri/src/unity_bundle.rs`):**
  - `sharedassets*.assets`(+ `.resS`)에서 `Thumbnail_<Stage>` (`1600×900`, `DXT5Crunched`) 인덱싱 (`X`/`Y`/`Z` 접미사 제거 폴백 및 최장 키 결정론적 부분 일치 포함)
  - Unity 6 TypeTree 미포함 `Texture2D` 직접 바이너리 리더 + `texture2ddecoder::decode_unity_crunch` + 제자리(in-place) 상하 반전 PNG 인코딩
  - 공유 `.resS` 안전 리더(`read_external_ress`: 경로 탈출·`:` NTFS ADS 차단, 파일 크기 검증, `try_reserve_exact`), 텍스처 해상도 상한(`16384×16384`) 및 체크드 곱셈·`try_reserve_exact` 가드

## 2. 프로젝트 구성
- **프론트엔드 (`src/`):** React 19 + TypeScript + Vite (dev port `1425`), 다크 모드 UI
  - 게임 폴더 선택/스캔, 검색·스테이지 그룹·커버 필터, 체크박스 일괄 선택/추출, BMS 뷰어/원본 `score.txt`/WAV 매핑/일괄 추출 탭
  - 스캔·상세 로드 요청 토큰으로 경합 조건(stale response) 방지, 재스캔 시 상세 로딩 상태 초기화, 중복 추출 진입 가드, StrictMode 정리 가드, 다이얼로그 예외 처리, 저장 기본 파일명 정화(120자·Windows 예약 장치 이름 포함), 내보내기 옵션 미선택 방지
- **백엔드 (`src-tauri/src/`):**
  - `unity_bundle.rs`: UnityFS 번들(`open_assets_only`, `info_at_end` 헤더 겹침 차단, LZMA `memlimit`/블록 크기 상한, LZ4 `decompress_into`, 블록 확장 `try_reserve`, 정렬 경계 검증), Unity 6 `SerializedFile` 직접 리더(버전 `14..=99`·`data_offset`/`byte_start` 오버플로·음수 `type_id`·`AssetValue::as_i64` 오버플로/비유한수 가드, `read_node` 중첩 깊이/0바이트 `Array` 루프 가드), 공유 `.resS` 리더(`read_external_ress`)
  - `morn_beat_parser.rs`: `MornBeatScore` 파서 (UTF-8 BOM 제거, 제어 문자 제외, BPM 폴백)
  - `bms_exporter.rs`: BMS 익스포터 (`#TITLE` 정화, BPM 폴백, 충돌 없는 768분할 그리드)
  - `scanner.rs`: 단일 패스 `.assets` + 번들 `rayon` 병렬 스캔, 고유 채보 ID 중복 해소, 커버 디코딩·경고 로깅, `write_file_atomic` 동일 디렉터리 임시 파일 원자적 저장(실패 시 정리), 단일/일괄 패키지 추출(`export_batch` 커버 `.assets` 파일당 1회 적재 캐시·읽기 오류 경고 로그, `<Name>.bms`, `score.txt`, `cover.png`)
  - `lib.rs`: Tauri IPC 커맨드 (`get_default_path`, `scan_library`, `load_chart_detail`, `export_charts`, `save_text_file`, `open_folder`), `Mutex` poison 복구, `export_charts`/`save_text_file` 입력 검증 및 `write_file_atomic` 원자적 저장, `open_folder` 디렉터리 전용 가드 및 단위·실측 테스트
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

- **`cargo build --release`로 실행 파일을 만들지 말 것.** 화면 파일이 빠져, 켜면 "localhost 연결을 거부했습니다"만 나온다(2026-12-31에 만든 것이 그랬다). `src/main.rs`가 컴파일 단계에서 막는다. 만든 뒤에는 창 제목만 보지 말고 목록이 뜨는지까지 볼 것.
- **Release 단일 실행 파일:** `H:\source\repos\pastel-parade-bms-viewer-rs\src-tauri\target\release\pastel-parade-bms-viewer-rs.exe`

> **쓰는 실행 파일은 `publish\pastel-parade-bms-viewer-rs.exe`에 둔다(Git 제외, 2026-12-26):** `src-tauri\target`은 디스크를 정리할 때 통째로 지워져 EXE까지 두 번 사라졌다. 새로 빌드하면 `target\release`의 EXE를 `publish`로 복사한다.

- **마디 첫머리의 동시 노트(2026-12-22):** 마디 첫 칸에는 앞(-1) 칸이 없어 세 개가 겹치면 하나를 잃었다(튜토리얼 4개 채보, 17개). 단노트는 `0, +1, -1, +2, -2, +3, -3, +4` 순으로 빈 칸을 찾는다(한 순간에 같은 채널로 최대 5개까지 겹침).
- **채보 판별(2026-12-22):** 이름이 `Score_`/`_Score_`로 시작하면 표기 문자만 확인한다. **실패했던 방법:** "한 줄 4~80자에 `0`이 두 개 이상"이라는 줄 모양 규칙은 마디가 `0`, `506`, `[46]`처럼 짧거나 48칸으로 긴 본편 채보 24개(`Score_1-4`, `Score_4-2`, `Score_4-5`, `Score_Parade` 등)를 경고 없이 빠뜨렸다. `_`는 빈 칸이다.

## 노트를 놓는 격자 (2026-12-23)

- 노트와 BPM 변경은 한 마디 **768분할**에 반올림해 놓고, 줄 길이는 최대공약수로 줄인다(`src-tauri/src/bms_exporter.rs`의 `fine_tick`). 닷넷판 `BmsEventGrid.BasePos`와 같은 규칙이며, 두 판을 함께 고친다.
- 예전에는 192분할에 먼저 반올림하고 칸이 겹칠 때만 768분할을 썼다. 그래서 5·7연음처럼 격자 밖에 놓인 노트가 최대 1/384마디(BPM 120에서 5.2ms) 어긋났다. **192분할로 되돌리지 말 것.**
- 게임 채보 75개는 원래 격자에 맞아 출력 시각이 달라지지 않는다. 다시 뽑지 않아도 된다.
- 테스트: `grid_*` 포함 `cargo test --lib` 44개 통과.

## 곡 목록과 자켓 (2026-12-23)

- 왼쪽 목록은 리듬게임 곡 목록처럼 **맨 왼쪽에 자켓**이 온다. 자켓을 빼거나 글자만 있는 목록으로 되돌리지 말 것(사용자 요청). 닷넷판 `pastel-parade-bms-viewer`도 같은 모양이다.
- 자켓 출처: `Thumbnail_<스테이지>`(상세 화면의 커버와 같음). 튜토리얼 채보 37개는 그림이 없다.
- 제목 출처: `globalgamemanagers.assets`의 `LocalizeSettings`(형식 정보 없음, `titles.rs`). 이름, 기본 언어, 4+12바이트, 언어 목록 뒤로 언어마다 (키 목록, 글 목록)이 이어진다. `Score_2-1X` → 스테이지 `game.2-1.title`, 노래 `music.name.2_1X`. 한국어 → 일본어 → 영어 순.
- 쓰이지 않는 채보(`_Score_…`)가 맨 앞에 오지 않게 이름을 대문자로 바꿔 정렬한다(밑줄이 글자 뒤에 옴, 닷넷판과 같은 순서). `_Score_*Y` 5개는 이 앱의 커버 규칙에 따라 닷넷판과 다른 `Thumbnail_*Y`를 고른다.
- 화면에 보이는 제목·아티스트는 목록과 상세 제목에만 쓴다. BMS의 `#TITLE`과 추출 폴더 이름은 전과 같다.
- `src-tauri/src/jackets/`, `src/SongRow.tsx`, `src/song-row.css`는 `-rs` 뷰어 8곳이 함께 쓰는 같은 파일이다. **한 곳만 고치지 말 것.** 게임마다 다른 것은 자켓 위치(`JacketRef`)와 제목(`ListRow`)을 정하는 부분뿐이다.
- `src-tauri/src/texture_png.rs`(Unity 텍스처 → PNG)도 `-rs` 뷰어 일곱 곳(UNBEATABLE 제외)이 같은 파일을 쓴다. 텍스처 형식을 더하거나 고치면 일곱 곳에 함께 넣는다.
- 읽는 방식: 줄은 가상 목록이 아니라 `<img loading="lazy">`로 그린다. 보이는 줄의 그림을 `http://jacket.localhost/<곡 ID>`로 요청하면 `jackets::serve`가 작업자 2개로 읽는다. 방금 보인 것이 먼저고, 한 파일은 한 작업자만 연다. 번들은 풀지 않고 필요한 조각만 읽는다.
- 줄인 그림(짧은 변 112px PNG)은 `%LOCALAPPDATA%\hwa-bms-viewer-rs\jackets\pastel-parade`에 남아 다음 실행 때 바로 나온다. 게임 파일의 크기나 수정 시각이 바뀌면 새로 읽고, 4000장을 넘으면 오래된 것부터 지운다. 폴더를 통째로 지워도 된다.
- 화면 배치: `.workspace`의 오른쪽 칸은 `minmax(0, 1fr)`이다. `1fr`로 두면 긴 BMS 줄이 칸을 창보다 넓게 밀어내 추출·복사·저장 버튼이 잘린다(DEFLATE에서 실제로 잘려 있었다).
- 자켓을 읽지 못하면 ♪ 칸으로 두고 목록·변환·추출은 그대로 돌아간다.
- 확인: 단위 시험 40개. 실제 게임 자료로 모든 곡의 제목·아티스트·자켓을 읽어 닷넷판과 대조했고, 앱을 띄워 목록·선택·체크·중간으로 바로 내리기를 확인했다.
  - 모든 곡 표로 뽑기: `$env:JACKET_ROWS="C:\경로\rows.tsv"; cargo test --release --lib -- --nocapture`

## UI/UX · 비동기 IPC · 일괄 추출 최적화 (2026-12-31)
- **프론트엔드 반응성 (`src/App.tsx`):** `SongRow`에 `useCallback` 안정 참조 핸들러(`onSelectId`/`onCheckId`)를 연결해 체크/선택 시 변경된 줄만 리렌더. `searchBlobs`와 검색 토큰에 `.normalize("NFC").toLowerCase()` + `useDeferredValue`를 적용하고 검색어 `Escape`/지우기 버튼, 대용량 BMS/`score.txt` `<pre>`의 `useDeferredValue`, 좌측 곡 목록 `ArrowUp`/`ArrowDown` 탐색(`scrollIntoView({ block: "nearest" })`), `exportingRef` 중복 실행 방지 및 언마운트 시 `scanReqIdRef`/`detailReqIdRef` 무효화를 추가.
- **비동기 IPC & 일괄 추출 (`src-tauri/src/lib.rs`, `scanner.rs`):** `get_default_path`, `save_text_file`, `open_folder`에 `#[tauri::command(async)]`를 적용해 창 스레드 블로킹을 제거(별도 콘솔 서브프로세스 없음, `explorer` 제외). 일괄 추출(커버 캐시 적재 포함)을 `rayon::ThreadPoolBuilder::new().num_threads(4)`로 제한하고 `export-progress` 이벤트(80ms 쓰로틀 + 완료 즉시 전송)로 진행 상태(`완료/전체`)를 UI에 표시.

