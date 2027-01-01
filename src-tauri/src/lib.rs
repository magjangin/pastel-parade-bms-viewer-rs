mod bms_exporter;
mod jackets;
mod models;
mod morn_beat_parser;
mod scanner;
mod texture_png;
mod titles;
mod unity_bundle;

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use rayon::prelude::*;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ExportProgressEvent {
    done: usize,
    total: usize,
}

use models::{
    ChartDetailResponse, ChartSummary, ExportBatchResult, ExportOptions, ScanResponse,
    StageChartEntry,
};

struct AppState {
    charts_by_id: Mutex<HashMap<String, StageChartEntry>>,
    scan_gen: AtomicU64,
}

#[tauri::command(async)]
fn get_default_path() -> String {
    scanner::DEFAULT_GAME_PATH.to_string()
}

#[tauri::command]
async fn scan_library(
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<ScanResponse, String> {
    let game_root = scanner::normalize_game_root(path.as_deref());
    let gen = state.scan_gen.fetch_add(1, Ordering::AcqRel) + 1;
    let game_root_str = game_root.to_string_lossy().to_string();

    let (entries, summaries, source_files, duration_ms) =
        tauri::async_runtime::spawn_blocking(move || {
            let started = Instant::now();
            let entries = scanner::scan_charts(&game_root)?;

            let summaries: Vec<ChartSummary> = entries
                .par_iter()
                .map(|entry| {
                    let parsed = morn_beat_parser::parse_chart(
                        &entry.id,
                        &entry.name,
                        &entry.raw_score_text,
                        entry.bpm,
                    );
                    ChartSummary {
                        id: entry.id.clone(),
                        name: entry.name.clone(),
                        source_file: entry.source_file.clone(),
                        stage_group: scanner::stage_group_of(&entry.name),
                        bpm: parsed.initial_bpm,
                        measure_count: parsed.measure_count,
                        note_count: parsed.notes.len(),
                        has_cover: entry.cover_path_id.is_some(),
                        cover_name: entry.cover_name.clone(),
                        row: entry.row.clone(),
                    }
                })
                .collect();

            let source_files: Vec<String> = entries
                .iter()
                .map(|e| e.source_file.clone())
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();

            let elapsed = started.elapsed().as_millis();
            Ok::<_, String>((entries, summaries, source_files, elapsed))
        })
        .await
        .map_err(|e| format!("스캔 스레드 오류: {e}"))??;

    let total_charts = summaries.len();
    let with_cover_count = summaries.iter().filter(|c| c.has_cover).count();

    // 더 최신 스캔이 시작됐으면 오래된 스캔 결과로 백엔드 상태를 덮어쓰지 않는다.
    if state.scan_gen.load(Ordering::Acquire) == gen {
        let mut map = state
            .charts_by_id
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if state.scan_gen.load(Ordering::Acquire) == gen {
            map.clear();
            for e in entries {
                map.insert(e.id.clone(), e);
            }
        }
    }

    Ok(ScanResponse {
        game_root: game_root_str,
        total_charts,
        with_cover_count,
        source_files,
        duration_ms,
        charts: summaries,
    })
}

#[tauri::command]
async fn load_chart_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<ChartDetailResponse, String> {
    let entry = {
        let map = state
            .charts_by_id
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        map.get(&id)
            .cloned()
            .ok_or_else(|| format!("채보를 찾을 수 없습니다: {id}"))?
    };

    tauri::async_runtime::spawn_blocking(move || {
        let started = Instant::now();

        let parsed = morn_beat_parser::parse_chart(
            &entry.id,
            &entry.name,
            &entry.raw_score_text,
            entry.bpm,
        );
        let built = bms_exporter::to_bms(&parsed);

        let cover = scanner::load_cover_png(&entry);
        let (cover_width, cover_height, cover_data_url) = match cover {
            Some((w, h, png)) => (Some(w), Some(h), Some(scanner::png_to_data_url(&png))),
            None => (None, None, None),
        };

        Ok(ChartDetailResponse {
            id: entry.id,
            name: entry.name,
            source_file: entry.source_file,
            bpm: parsed.initial_bpm,
            measure_count: parsed.measure_count,
            note_count: parsed.notes.len(),
            channel_counts: built.channel_counts,
            cover_name: entry.cover_name,
            cover_width,
            cover_height,
            cover_data_url,
            bms_text: built.bms_text,
            raw_score_text: entry.raw_score_text,
            wav_mappings: built.wav_mappings,
            bms_warnings: built.warnings,
            load_ms: started.elapsed().as_millis(),
        })
    })
    .await
    .map_err(|e| format!("채보 로드 스레드 오류: {e}"))?
}

#[tauri::command]
async fn export_charts(
    app: AppHandle,
    state: State<'_, AppState>,
    ids: Vec<String>,
    output_dir: String,
    options: ExportOptions,
) -> Result<ExportBatchResult, String> {
    if output_dir.trim().is_empty() {
        return Err("추출 출력 폴더 경로가 비어 있습니다.".into());
    }
    if !options.include_bms && !options.include_raw_score && !options.include_cover {
        return Err("추출할 항목을 하나 이상 선택하세요.".into());
    }
    let entries: Vec<StageChartEntry> = {
        let map = state
            .charts_by_id
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut seen = BTreeSet::new();
        ids.iter()
            .filter(|id| seen.insert(id.as_str()))
            .filter_map(|id| map.get(id).cloned())
            .collect()
    };
    if entries.is_empty() {
        return Err("추출할 채보가 없습니다.".into());
    }
    let out_path = PathBuf::from(output_dir.trim());

    tauri::async_runtime::spawn_blocking(move || {
        let last_emit = Mutex::new(None::<Instant>);
        scanner::export_batch_with_progress(&entries, &out_path, &options, |done, total| {
            let should_emit = {
                let mut last = last_emit.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                if done >= total
                    || last.is_none_or(|t| now.duration_since(t) >= Duration::from_millis(80))
                {
                    *last = Some(now);
                    true
                } else {
                    false
                }
            };
            if should_emit {
                let _ = app.emit("export-progress", ExportProgressEvent { done, total });
            }
        })
    })
    .await
    .map_err(|e| format!("추출 스레드 오류: {e}"))
}

#[tauri::command(async)]
fn save_text_file(path: String, content: String) -> Result<usize, String> {
    let target = path.trim();
    if target.is_empty() {
        return Err("저장 경로가 비어 있습니다.".into());
    }
    let bytes = content.as_bytes();
    scanner::write_file_atomic(Path::new(target), bytes)
        .map_err(|e| format!("파일 저장 실패: {e}"))?;
    Ok(bytes.len())
}

#[tauri::command(async)]
fn open_folder(path: String) -> Result<(), String> {
    let p = Path::new(path.trim());
    if !p.is_dir() {
        return Err(format!("폴더가 존재하지 않습니다: {path}"));
    }
    Command::new("explorer")
        .arg(p)
        .spawn()
        .map_err(|e| format!("탐색기 실행 실패: {e}"))?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .manage(AppState {
            charts_by_id: Mutex::new(HashMap::new()),
            scan_gen: AtomicU64::new(0),
        })
        .register_asynchronous_uri_scheme_protocol(jackets::SCHEME, {
            let loader = jackets::JacketLoader::new("pastel-parade");
            move |context, request, responder| {
                let state = context.app_handle().state::<AppState>();
                jackets::serve(&loader, &request, responder, |id| {
                    let songs = state.charts_by_id.lock().unwrap_or_else(|e| e.into_inner());
                    songs.get(id)?.row.jacket.clone()
                });
            }
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_default_path,
            scan_library,
            load_chart_detail,
            export_charts,
            save_text_file,
            open_folder,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SCORE: &str = "\
00001000
0000[1f]000
00002000
00001000
";

    #[test]
    fn looks_like_morn_beat_score_detects_valid_score() {
        assert!(morn_beat_parser::looks_like_morn_beat_score(
            "Score_1-1",
            SAMPLE_SCORE
        ));
        assert!(!morn_beat_parser::looks_like_morn_beat_score(
            "readme",
            "hello world"
        ));
        assert!(!morn_beat_parser::looks_like_morn_beat_score(
            "config",
            "{\"00000000\": \"00000000\"}"
        ));
    }

    #[test]
    fn parse_and_export_preserves_simultaneous_tick_and_profile() {
        let chart = morn_beat_parser::parse_chart("Score_1-1", "Score_1-1", SAMPLE_SCORE, 130.0);
        assert_eq!(chart.name, "Score_1-1");
        assert!((chart.initial_bpm - 130.0).abs() < 1e-9);
        assert_eq!(chart.measure_count, 4);
        assert_eq!(chart.notes.len(), 5);

        let built = bms_exporter::to_bms(&chart);
        assert!(built.bms_text.contains("#BMSEDITER_PROFILE pastel_parade"));
        assert!(built.bms_text.contains("#BPM 130"));
        assert!(built.bms_text.contains("#WAV01 action_1.wav"));
        assert!(built.bms_text.contains("#WAV02 action_2.wav"));
        assert!(built.bms_text.contains("#WAV03 action_f.wav"));
        // 마디 1에서 [1f]가 채널 11과 18에 동일 틱(0.5)으로 배치되어야 함
        assert!(built.bms_text.contains("#00111:0001"));
        assert!(built.bms_text.contains("#00118:0003"));
    }

    #[test]
    fn parse_comment_and_inline_bpm() {
        let raw = "\
// BPM: 145.5
00001000 // comment
00005000
0000e000
0000x000
";
        let chart = morn_beat_parser::parse_chart("Score_Test", "Score_Test", raw, 120.0);
        assert!((chart.initial_bpm - 145.5).abs() < 1e-9);
        assert_eq!(chart.notes.len(), 4);
        assert_eq!(chart.notes[0].channel, "11");
        assert_eq!(chart.notes[1].channel, "14");
        assert_eq!(chart.notes[2].channel, "18");
        assert_eq!(chart.notes[3].channel, "12");
    }

    #[test]
    fn real_game_folder_scan_and_decode_verification() {
        let game_root = Path::new(scanner::DEFAULT_GAME_PATH);
        if !game_root.join("PastelParade_Data").is_dir() {
            println!(
                "[SKIP] 실제 게임 폴더 없음: {}",
                game_root.display()
            );
            return;
        }

        let started = Instant::now();
        let charts = scanner::scan_charts(game_root).expect("실제 게임 스캔 실패");
        let elapsed_ms = started.elapsed().as_millis();
        let with_cover = charts.iter().filter(|c| c.cover_path_id.is_some()).count();

        println!(
            "[REAL] PastelParade 스캔 완료: {}개 채보 (커버 매칭 {}개) / {} ms",
            charts.len(),
            with_cover,
            elapsed_ms
        );
        assert!(
            charts.len() >= 75,
            "예상 채보 수(75개)보다 적습니다: {}",
            charts.len()
        );

        let first = &charts[0];
        let parsed = morn_beat_parser::parse_chart(
            &first.id,
            &first.name,
            &first.raw_score_text,
            first.bpm,
        );
        let built = bms_exporter::to_bms(&parsed);
        println!(
            "[REAL] 샘플 BMS ({}): {} bytes (마디={}, 노트={}, WAV={})",
            first.name,
            built.bms_text.len(),
            parsed.measure_count,
            parsed.notes.len(),
            built.wav_mappings.len()
        );
        assert!(built.bms_text.contains("#BMSEDITER_PROFILE pastel_parade"));
        assert!(built.bms_text.len() > 200);

        if let Some(with_cov) = charts.iter().find(|c| c.cover_path_id.is_some()) {
            let cov = scanner::load_cover_png(with_cov);
            assert!(
                cov.is_some(),
                "커버 디코딩 실패: {} ({:?})",
                with_cov.name,
                with_cov.cover_name
            );
            let (w, h, png) = cov.unwrap();
            println!(
                "[REAL] 샘플 커버 ({} -> {:?}): {}x{}, PNG {} bytes",
                with_cov.name,
                with_cov.cover_name,
                w,
                h,
                png.len()
            );
            assert!(w > 0 && h > 0 && png.len() > 1000);
        }
    }
}
