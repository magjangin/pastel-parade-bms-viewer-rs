use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::jackets::ListRow;

#[derive(Debug, Clone)]
pub struct StageChartEntry {
    pub id: String,
    pub name: String,
    pub source_file: String,
    pub bpm: f64,
    pub raw_score_text: String,
    pub cover_asset_file: Option<String>,
    pub cover_path_id: Option<i64>,
    pub cover_name: Option<String>,
    /// 곡 목록에 보일 것
    pub row: ListRow,
}

#[derive(Debug, Clone)]
pub struct ParsedNote {
    pub measure: usize,
    pub fraction: f64,
    pub action_char: char,
    pub channel: &'static str,
}

#[derive(Debug, Clone)]
pub struct ParsedChart {
    pub name: String,
    pub initial_bpm: f64,
    pub measure_count: usize,
    pub notes: Vec<ParsedNote>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartSummary {
    pub id: String,
    pub name: String,
    pub source_file: String,
    pub stage_group: String,
    pub bpm: f64,
    pub measure_count: usize,
    pub note_count: usize,
    pub has_cover: bool,
    pub cover_name: Option<String>,
    /// 곡 목록에 보일 것
    pub row: ListRow,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResponse {
    pub game_root: String,
    pub total_charts: usize,
    pub with_cover_count: usize,
    pub source_files: Vec<String>,
    pub duration_ms: u128,
    pub charts: Vec<ChartSummary>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WavMappingItem {
    pub code: String,
    pub action_char: String,
    pub channel: String,
    pub filename: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartDetailResponse {
    pub id: String,
    pub name: String,
    pub source_file: String,
    pub bpm: f64,
    pub measure_count: usize,
    pub note_count: usize,
    pub channel_counts: BTreeMap<String, usize>,
    pub cover_name: Option<String>,
    pub cover_width: Option<u32>,
    pub cover_height: Option<u32>,
    pub cover_data_url: Option<String>,
    pub bms_text: String,
    pub raw_score_text: String,
    pub wav_mappings: Vec<WavMappingItem>,
    /// BMS 출력 경고 (충돌 병합 · WAV 테이블 초과)
    pub bms_warnings: Vec<String>,
    pub load_ms: u128,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportOptions {
    pub include_bms: bool,
    pub include_raw_score: bool,
    pub include_cover: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChartExportResult {
    pub id: String,
    pub name: String,
    pub ok: bool,
    pub out_dir: String,
    pub files_written: Vec<String>,
    /// 저장은 됐지만 확인이 필요한 항목 (BMS 변환 경고 등)
    pub warnings: Vec<String>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportBatchResult {
    pub total: usize,
    pub succeeded: usize,
    pub failed: usize,
    pub duration_ms: u128,
    pub results: Vec<ChartExportResult>,
}
