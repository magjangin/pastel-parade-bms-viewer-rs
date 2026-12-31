use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Cursor, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use base64::Engine;
use rayon::prelude::*;

use crate::bms_exporter;
use crate::jackets::ListRow;
use crate::models::{
    ChartExportResult, ExportBatchResult, ExportOptions, StageChartEntry,
};
use crate::morn_beat_parser;
use crate::titles;
use crate::unity_bundle::{
    read_external_ress, AssetValue, SerializedFile, UnityBundle, CLASS_TEXTURE2D, CLASS_TEXT_ASSET,
};

const MAX_TEXTURE_DIM: usize = 16384;

pub const DEFAULT_GAME_PATH: &str = r"H:\steam\steamapps\common\PastelParade";

type RawScoreTuple = (String, String, String);
type AssetScanResult = (Vec<(String, CoverRef)>, Vec<RawScoreTuple>);

#[derive(Debug, Clone)]
struct CoverRef {
    file_path: String,
    path_id: i64,
    name: String,
    original_key: String,
}

pub fn normalize_game_root(input: Option<&str>) -> PathBuf {
    let raw = input.map(str::trim).filter(|s| !s.is_empty());
    let p = match raw {
        Some(s) => PathBuf::from(s),
        None => PathBuf::from(DEFAULT_GAME_PATH),
    };
    if p.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.eq_ignore_ascii_case("PastelParade_Data"))
        .unwrap_or(false)
    {
        if let Some(parent) = p.parent() {
            return parent.to_path_buf();
        }
    }
    p
}

pub fn stage_group_of(name: &str) -> String {
    let stripped = name
        .strip_prefix("Score_")
        .or_else(|| name.strip_prefix("score_"))
        .unwrap_or(name);
    if let Some((prefix, _)) = stripped.split_once('-') {
        if !prefix.is_empty() && prefix.chars().all(|c| c.is_ascii_digit()) {
            return format!("World {prefix}");
        }
    }
    if let Some((prefix, _)) = stripped.split_once('_') {
        if !prefix.is_empty() {
            return prefix.to_string();
        }
    }
    "기타".to_string()
}

pub fn scan_charts(game_root: &Path) -> Result<Vec<StageChartEntry>, String> {
    if !game_root.is_dir() {
        return Err(format!(
            "게임 폴더를 찾을 수 없습니다: {}",
            game_root.display()
        ));
    }
    let data_dir = game_root.join("PastelParade_Data");
    if !data_dir.is_dir() {
        return Err(format!(
            "PastelParade_Data 폴더가 없습니다: {}",
            data_dir.display()
        ));
    }

    let mut asset_files: Vec<PathBuf> = fs::read_dir(&data_dir)
        .map_err(|e| format!("디렉토리 읽기 실패: {e}"))?
        .filter_map(|e| e.ok().map(|x| x.path()))
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("assets"))
                    .unwrap_or(false)
        })
        .collect();
    asset_files.sort_by(|a, b| {
        a.to_string_lossy()
            .to_ascii_lowercase()
            .cmp(&b.to_string_lossy().to_ascii_lowercase())
    });

    // 1. .assets 파일은 1회만 읽고 파싱해 Thumbnail_* 커버와 MornBeatScore 채보를 동시에 수집한다.
    let per_asset_results: Vec<AssetScanResult> =
        asset_files
            .par_iter()
            .map(|af| scan_asset_file(af))
            .collect();

    let mut cover_index: HashMap<String, CoverRef> = HashMap::new();
    let mut all_scores: Vec<RawScoreTuple> = Vec::new();
    for (covers, scores) in per_asset_results {
        for (key_lower, cref) in covers {
            cover_index.entry(key_lower).or_insert(cref);
        }
        all_scores.extend(scores);
    }

    // 2. Addressables 번들 (StreamingAssets/aa/StandaloneWindows64/*.bundle) 병렬 스캔
    let aa_dir = data_dir
        .join("StreamingAssets")
        .join("aa")
        .join("StandaloneWindows64");
    if aa_dir.is_dir() {
        let mut bundles: Vec<PathBuf> = fs::read_dir(&aa_dir)
            .ok()
            .into_iter()
            .flatten()
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.is_file()
                    && p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("bundle"))
                        .unwrap_or(false)
            })
            .collect();
        bundles.sort();

        let per_bundle_scores: Vec<Vec<(String, String, String)>> = bundles
            .par_iter()
            .map(|path| scan_bundle_file(path))
            .collect();
        for items in per_bundle_scores {
            all_scores.extend(items);
        }
    }

    let mut results = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut used_ids: HashSet<String> = HashSet::new();

    for (asset_name, file_name, text) in all_scores {
        let dedup_key = format!("{}@{}", asset_name, file_name).to_ascii_lowercase();
        if !seen.insert(dedup_key) {
            continue;
        }
        let id = make_unique_chart_id(&asset_name, &file_name, &mut used_ids);
        let cover = match_cover(&asset_name, &cover_index);
        results.push(StageChartEntry {
            id,
            name: asset_name,
            source_file: file_name,
            bpm: 120.0,
            raw_score_text: text,
            cover_asset_file: cover.as_ref().map(|c| c.file_path.clone()),
            cover_path_id: cover.as_ref().map(|c| c.path_id),
            cover_name: cover.as_ref().map(|c| c.name.clone()),
            row: ListRow::default(),
        });
    }

    titles::apply(&mut results, &data_dir);
    // 쓰이지 않는 채보(`_Score_…`)가 맨 앞에 오지 않게 밑줄이 글자 뒤에 오는 대문자로 견준다.
    results.sort_by(|a, b| {
        a.name
            .to_ascii_uppercase()
            .cmp(&b.name.to_ascii_uppercase())
            .then_with(|| {
                a.source_file
                    .to_ascii_lowercase()
                    .cmp(&b.source_file.to_ascii_lowercase())
            })
    });

    Ok(results)
}

fn make_unique_chart_id(asset_name: &str, file_name: &str, used_ids: &mut HashSet<String>) -> String {
    if used_ids.insert(asset_name.to_string()) {
        return asset_name.to_string();
    }
    let with_file = format!("{asset_name}@{file_name}");
    if used_ids.insert(with_file.clone()) {
        return with_file;
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{with_file}#{n}");
        if used_ids.insert(cand.clone()) {
            return cand;
        }
        n += 1;
    }
}

fn scan_asset_file(asset_file_path: &Path) -> AssetScanResult {
    let bytes = match fs::read(asset_file_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[WARN] .assets 읽기 실패 ({}): {e}", asset_file_path.display());
            return (Vec::new(), Vec::new());
        }
    };
    let sf = match SerializedFile::parse(&bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[WARN] SerializedFile 파싱 실패 ({}): {e}", asset_file_path.display());
            return (Vec::new(), Vec::new());
        }
    };

    let file_path_str = asset_file_path.to_string_lossy().to_string();
    let file_name = asset_file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    let mut covers = Vec::new();
    for obj in sf.objects_of_class(CLASS_TEXTURE2D) {
        let Some(name) = sf.read_object_name_direct(obj) else {
            continue;
        };
        if name
            .as_bytes()
            .get(..10)
            .map(|b| b.eq_ignore_ascii_case(b"Thumbnail_"))
            .unwrap_or(false)
        {
            let key = &name[10..];
            covers.push((
                key.to_ascii_lowercase(),
                CoverRef {
                    file_path: file_path_str.clone(),
                    path_id: obj.path_id,
                    name: name.clone(),
                    original_key: key.to_string(),
                },
            ));
        }
    }

    let scores = extract_scores_from_sf(&sf, &file_name);
    (covers, scores)
}

fn match_cover<'a>(
    chart_name: &str,
    cover_index: &'a HashMap<String, CoverRef>,
) -> Option<&'a CoverRef> {
    let key = if chart_name
        .as_bytes()
        .get(..6)
        .map(|b| b.eq_ignore_ascii_case(b"Score_"))
        .unwrap_or(false)
    {
        &chart_name[6..]
    } else {
        chart_name
    };

    // 1. 정확 일치
    let key_lower = key.to_ascii_lowercase();
    if let Some(exact) = cover_index.get(&key_lower) {
        return Some(exact);
    }

    // 2. 끝의 X/Y/Z 변형 접미사 제거 폴백 (예: 1-1X -> 1-1)
    let trimmed = key.trim_end_matches(['X', 'Y', 'Z', 'x', 'y', 'z']);
    if !trimmed.is_empty() {
        let trimmed_lower = trimmed.to_ascii_lowercase();
        if let Some(base_match) = cover_index.get(&trimmed_lower) {
            return Some(base_match);
        }

        // 3. 언더스코어/하이픈 정규화 폴백
        let hyphen = trimmed_lower.replace('_', "-");
        if let Some(hyp_match) = cover_index.get(&hyphen) {
            return Some(hyp_match);
        }
    }

    // 4. 부분 일치 (가장 긴 키 우선, 동률이면 사전순으로 결정론적 선택)
    cover_index
        .iter()
        .filter(|(k_lower, v)| v.original_key.len() >= 3 && key_lower.contains(k_lower.as_str()))
        .max_by(|(ka, _), (kb, _)| ka.len().cmp(&kb.len()).then_with(|| kb.cmp(ka)))
        .map(|(_, v)| v)
}

fn scan_bundle_file(file_path: &Path) -> Vec<(String, String, String)> {
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    let bundle = match UnityBundle::open_assets_only(file_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("[WARN] 번들 열기 실패 ({}): {e}", file_path.display());
            return Vec::new();
        }
    };
    let Some(entry) = bundle.main_assets_entry() else {
        return Vec::new();
    };
    let Some(bytes) = bundle.entry_bytes(entry) else {
        return Vec::new();
    };
    let sf = match SerializedFile::parse(bytes) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("[WARN] 번들 내 SerializedFile 파싱 실패 ({}): {e}", file_path.display());
            return Vec::new();
        }
    };
    extract_scores_from_sf(&sf, &file_name)
}

fn extract_scores_from_sf(sf: &SerializedFile<'_>, file_name: &str) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for obj in sf.objects_of_class(CLASS_TEXT_ASSET) {
        let (name_opt, bytes_opt) = match sf.read_object(obj) {
            Ok(val) => {
                let n = val.get("m_Name").and_then(AssetValue::as_str).map(str::to_string);
                let b = val
                    .get("m_Script")
                    .and_then(|v| match v {
                        AssetValue::Bytes(bs) => Some(bs.clone()),
                        AssetValue::String(s) => Some(s.as_bytes().to_vec()),
                        _ => None,
                    });
                (n, b)
            }
            Err(_) => (None, None),
        };

        let (name, bytes) = match (name_opt, bytes_opt) {
            (n, Some(b)) => (n.unwrap_or_default(), b),
            _ => match sf.read_text_asset_direct(obj) {
                Some((n, b)) => (n, b),
                None => continue,
            },
        };

        if bytes.len() < 16 || bytes.len() > 512 * 1024 {
            continue;
        }

        let text = String::from_utf8_lossy(&bytes).to_string();
        let asset_name = if name.trim().is_empty() {
            format!("score_{}", obj.path_id)
        } else {
            name
        };

        if !morn_beat_parser::looks_like_morn_beat_score(&asset_name, &text) {
            continue;
        }

        out.push((asset_name, file_name.to_string(), text));
    }
    out
}

/// 커버 Texture2D 디코딩 → (width, height, png_bytes)
pub fn load_cover_png(entry: &StageChartEntry) -> Option<(u32, u32, Vec<u8>)> {
    let asset_file_str = entry.cover_asset_file.as_deref()?;
    let path_id = entry.cover_path_id?;
    let asset_path = Path::new(asset_file_str);
    if !asset_path.is_file() {
        return None;
    }

    let bytes = fs::read(asset_path).ok()?;
    load_cover_png_from_bytes(asset_path, path_id, &bytes)
}

fn load_cover_png_from_bytes(
    asset_path: &Path,
    path_id: i64,
    bytes: &[u8],
) -> Option<(u32, u32, Vec<u8>)> {
    let sf = SerializedFile::parse(bytes).ok()?;
    let obj = sf.find_object(path_id)?;

    // 1. TypeTree 존재 시 표준 경로
    if let Ok(tex) = sf.read_object(obj) {
        if let (Some(w), Some(h), Some(fmt)) = (
            tex.get("m_Width").and_then(AssetValue::as_i64),
            tex.get("m_Height").and_then(AssetValue::as_i64),
            tex.get("m_TextureFormat").and_then(AssetValue::as_i64),
        ) {
            if (1..=MAX_TEXTURE_DIM as i64).contains(&w)
                && (1..=MAX_TEXTURE_DIM as i64).contains(&h)
            {
                if let Ok(fmt_i32) = i32::try_from(fmt) {
                    let mut raw = tex
                        .get("image data")
                        .and_then(AssetValue::as_bytes)
                        .map(|b| b.to_vec())
                        .unwrap_or_default();

                    if raw.is_empty() {
                        if let Some(sd) = tex.get("m_StreamData") {
                            let offset = sd.get("offset").and_then(AssetValue::as_u64).unwrap_or(0);
                            let size = sd.get("size").and_then(AssetValue::as_u64).unwrap_or(0);
                            let spath = sd.get("path").and_then(AssetValue::as_str).unwrap_or("");
                            if size > 0 && !spath.is_empty() {
                                if let Some(streamed) =
                                    read_external_ress(asset_path, spath, offset, size)
                                {
                                    raw = streamed;
                                }
                            }
                        }
                    }

                    if !raw.is_empty() {
                        if let Some(rgba) =
                            decode_unity_texture(&raw, w as usize, h as usize, fmt_i32)
                        {
                            if let Some(png) = encode_flipped_png(rgba, w as u32, h as u32) {
                                return Some((w as u32, h as u32, png));
                            }
                        }
                    }
                }
            }
        }
    }

    // 2. Unity 6 TypeTree 미포함 직접 바이너리 리더
    let (w, h, fmt, raw) = match sf.read_unity6_texture2d_direct(obj, asset_path) {
        Some(v) => v,
        None => {
            eprintln!(
                "[WARN] Texture2D 직접 읽기 실패: {} (path_id={path_id})",
                asset_path.display()
            );
            return None;
        }
    };
    let rgba = decode_unity_texture(&raw, w, h, fmt)?;
    let png = encode_flipped_png(rgba, w as u32, h as u32)?;
    Some((w as u32, h as u32, png))
}

pub fn png_to_data_url(png_bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{b64}")
}

fn alloc_u32_buf(count: usize) -> Option<Vec<u32>> {
    let mut buf = Vec::new();
    buf.try_reserve_exact(count).ok()?;
    buf.resize(count, 0);
    Some(buf)
}

fn alloc_u8_with_capacity(cap: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    out.try_reserve_exact(cap).ok()?;
    Some(out)
}

fn u32_bgra_to_rgba(pixels: &[u32]) -> Option<Vec<u8>> {
    let cap = pixels.len().checked_mul(4)?;
    let mut out = alloc_u8_with_capacity(cap)?;
    for &p in pixels {
        let b = (p & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let r = ((p >> 16) & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    Some(out)
}

fn decode_unity_texture(data: &[u8], w: usize, h: usize, fmt: i32) -> Option<Vec<u8>> {
    if data.is_empty() || !(1..=MAX_TEXTURE_DIM).contains(&w) || !(1..=MAX_TEXTURE_DIM).contains(&h)
    {
        return None;
    }
    let count = w.checked_mul(h)?;
    match fmt {
        // RGB24
        3 => {
            let need = count.checked_mul(3)?;
            if data.len() < need {
                return None;
            }
            let cap = count.checked_mul(4)?;
            let mut out = alloc_u8_with_capacity(cap)?;
            for c in data[..need].as_chunks::<3>().0 {
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            Some(out)
        }
        // RGBA32
        4 => {
            let need = count.checked_mul(4)?;
            if data.len() < need {
                return None;
            }
            let mut out = alloc_u8_with_capacity(need)?;
            out.extend_from_slice(&data[..need]);
            Some(out)
        }
        // ARGB32
        5 => {
            let need = count.checked_mul(4)?;
            if data.len() < need {
                return None;
            }
            let mut out = alloc_u8_with_capacity(need)?;
            for c in data[..need].as_chunks::<4>().0 {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
            Some(out)
        }
        // BGRA32
        14 => {
            let need = count.checked_mul(4)?;
            if data.len() < need {
                return None;
            }
            let mut out = alloc_u8_with_capacity(need)?;
            for c in data[..need].as_chunks::<4>().0 {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            Some(out)
        }
        // DXT1 (BC1)
        10 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc1(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // DXT5 (BC3)
        12 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc3(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // BC7
        25 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_bc7(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // DXT1Crunched (28) / DXT5Crunched (29) / ETC_RGB4Crunched (64) / ETC2_RGBA8Crunched (65)
        28 | 29 | 64 | 65 => {
            let mut buf = alloc_u32_buf(count)?;
            if texture2ddecoder::decode_unity_crunch(data, w, h, &mut buf).is_ok() {
                return u32_bgra_to_rgba(&buf);
            }
            if texture2ddecoder::decode_crunch(data, w, h, &mut buf).is_ok() {
                return u32_bgra_to_rgba(&buf);
            }
            None
        }
        // ETC_RGB4
        34 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc1(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // ETC2_RGB
        45 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc2_rgb(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        // ETC2_RGBA8
        47 => {
            let mut buf = alloc_u32_buf(count)?;
            texture2ddecoder::decode_etc2_rgba8(data, w, h, &mut buf).ok()?;
            u32_bgra_to_rgba(&buf)
        }
        _ => None,
    }
}

fn encode_flipped_png(mut rgba: Vec<u8>, width: u32, height: u32) -> Option<Vec<u8>> {
    if width == 0 || height == 0 {
        return None;
    }
    let row_bytes = (width as usize).checked_mul(4)?;
    let total_bytes = row_bytes.checked_mul(height as usize)?;
    if rgba.len() < total_bytes {
        return None;
    }
    let buf = &mut rgba[..total_bytes];
    // 별도 버퍼 할당 없이 제자리에서 상하 행을 맞바꾼다.
    let mut top = 0usize;
    let mut bot = height as usize;
    while top + 1 < bot {
        bot -= 1;
        let top_start = top * row_bytes;
        let bot_start = bot * row_bytes;
        let (upper, lower) = buf.split_at_mut(bot_start);
        upper[top_start..top_start + row_bytes].swap_with_slice(&mut lower[..row_bytes]);
        top += 1;
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(buf).ok()?;
    }
    Some(out)
}

/// 파일·폴더 이름을 Windows/macOS/Linux 모두에서 안전하게 만든다.
/// - 금지 문자(`<>:"/\|?*`)와 제어 문자 → `_`
/// - 120자 제한 후 끝의 공백·마침표 제거, 비면 기본 이름
/// - 예약 장치 이름(CON, PRN, AUX, NUL, COM1-9, LPT1-9; 대소문자·확장자 무관)은 이름 뒤에 `_`
fn sanitize_filename(name: &str) -> String {
    let invalid = ['<', '>', ':', '"', '/', '\\', '|', '?', '*'];
    let mut s: String = name
        .chars()
        .map(|c| {
            if invalid.contains(&c) || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    if s.chars().count() > 120 {
        s = s.chars().take(120).collect();
    }
    s = s
        .trim()
        .trim_end_matches(['.', ' '])
        .to_string();
    if s.is_empty() {
        s = "chart".to_string();
    }
    if is_reserved_device_name(&s) {
        let stem_end = s.find('.').unwrap_or(s.len());
        s.insert(stem_end, '_');
    }
    s
}

/// Windows 예약 장치 이름인지 (`con`, `Com7.bms`, `LPT9.txt` 등)
fn is_reserved_device_name(name: &str) -> bool {
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        stem.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
    ) {
        return true;
    }
    match (stem.get(..3), stem.get(3..)) {
        (Some("COM" | "LPT"), Some(n)) => {
            matches!(
                n,
                "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        }
        _ => false,
    }
}

/// 같은 디렉터리의 임시 파일에 먼저 쓴 뒤 원자적으로 교체한다. 실패하면 임시 파일을 지운다.
pub(crate) fn write_file_atomic(path: &Path, data: &[u8]) -> std::io::Result<()> {
    static NEXT_TEMP_ID: AtomicU64 = AtomicU64::new(0);
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let pid = std::process::id();
    let mut last_err = None;
    let mut temp_path = None;
    let mut file = None;
    for _ in 0..16 {
        let seq = NEXT_TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let candidate = parent.join(format!(".write-{pid}-{seq}.tmp"));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(f) => {
                temp_path = Some(candidate);
                file = Some(f);
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                last_err = Some(e);
            }
            Err(e) => return Err(e),
        }
    }
    let (Some(temp_path), Some(mut file)) = (temp_path, file) else {
        return Err(last_err.unwrap_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "임시 파일을 만들지 못했습니다.",
            )
        }));
    };
    let write_res = file.write_all(data).and_then(|()| file.flush());
    drop(file);
    if let Err(e) = write_res {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    if let Err(e) = fs::rename(&temp_path, path) {
        let _ = fs::remove_file(&temp_path);
        return Err(e);
    }
    Ok(())
}

#[allow(dead_code)]
pub fn export_batch(
    entries: &[StageChartEntry],
    output_dir: &Path,
    options: &ExportOptions,
) -> ExportBatchResult {
    export_batch_with_progress(entries, output_dir, options, |_, _| {})
}

pub fn export_batch_with_progress(
    entries: &[StageChartEntry],
    output_dir: &Path,
    options: &ExportOptions,
    on_progress: impl Fn(usize, usize) + Sync,
) -> ExportBatchResult {
    let started = Instant::now();
    let total = entries.len();

    // 채보 폴더 이름을 한 번의 추출 안에서 대소문자 무시로 중복 제거한다
    // (다른 파일에 같은 이름의 채보가 있으면 덮어쓰지 않도록).
    let mut used = HashSet::new();
    let safe_names: Vec<String> = entries
        .iter()
        .map(|entry| {
            let base = sanitize_filename(&entry.name);
            let mut cand = base.clone();
            let mut n = 2;
            while !used.insert(cand.to_ascii_lowercase()) {
                cand = format!("{base} ({n})");
                n += 1;
            }
            cand
        })
        .collect();

    let done = AtomicUsize::new(0);
    let run_items = || {
        // 일괄 추출 시 동일 .assets 파일(예: 32MB sharedassets0.assets)을 반복 읽지 않도록 1회만 적재한다.
        let asset_cache: HashMap<String, Arc<Vec<u8>>> = if options.include_cover {
            let mut unique_files: HashSet<String> = HashSet::new();
            for entry in entries {
                if entry.cover_path_id.is_some() {
                    if let Some(ref f) = entry.cover_asset_file {
                        unique_files.insert(f.clone());
                    }
                }
            }
            unique_files
                .into_par_iter()
                .filter_map(|path_str| {
                    let p = Path::new(&path_str);
                    if !p.is_file() {
                        return None;
                    }
                    match fs::read(p) {
                        Ok(b) => Some((path_str, Arc::new(b))),
                        Err(e) => {
                            eprintln!("[WARN] 커버 캐시 읽기 실패 ({}): {e}", p.display());
                            None
                        }
                    }
                })
                .collect()
        } else {
            HashMap::new()
        };

        entries
            .par_iter()
            .zip(safe_names.into_par_iter())
            .map(|(entry, safe_name)| {
                let res = export_one(entry, output_dir, options, safe_name, &asset_cache);
                let cur = done.fetch_add(1, Ordering::Relaxed) + 1;
                on_progress(cur, total);
                res
            })
            .collect::<Vec<ChartExportResult>>()
    };

    // SMR HDD 병렬 쓰기 폭주를 줄이기 위해 추출 전용 풀을 4개 워커로 제한한다.
    let results: Vec<ChartExportResult> = match rayon::ThreadPoolBuilder::new().num_threads(4).build()
    {
        Ok(pool) => pool.install(run_items),
        Err(_) => run_items(),
    };

    let succeeded = results.iter().filter(|r| r.ok).count();
    let failed = results.len() - succeeded;

    ExportBatchResult {
        total: results.len(),
        succeeded,
        failed,
        duration_ms: started.elapsed().as_millis(),
        results,
    }
}

fn export_one(
    entry: &StageChartEntry,
    output_dir: &Path,
    options: &ExportOptions,
    safe_name: String,
    asset_cache: &HashMap<String, Arc<Vec<u8>>>,
) -> ChartExportResult {
    let out_dir = output_dir.join(&safe_name);
    let out_dir_str = out_dir.to_string_lossy().to_string();

    if let Err(e) = fs::create_dir_all(&out_dir) {
        return ChartExportResult {
            id: entry.id.clone(),
            name: entry.name.clone(),
            ok: false,
            out_dir: out_dir_str,
            files_written: Vec::new(),
            warnings: Vec::new(),
            error: Some(format!("폴더 생성 실패: {e}")),
        };
    }

    let mut files_written = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    if options.include_bms {
        let parsed = morn_beat_parser::parse_chart(
            &entry.id,
            &entry.name,
            &entry.raw_score_text,
            entry.bpm,
        );
        let built = bms_exporter::to_bms(&parsed);
        warnings.extend(built.warnings);
        let bms_name = format!("{safe_name}.bms");
        if let Err(e) = write_file_atomic(&out_dir.join(&bms_name), built.bms_text.as_bytes()) {
            return ChartExportResult {
                id: entry.id.clone(),
                name: entry.name.clone(),
                ok: false,
                out_dir: out_dir_str,
                files_written,
                warnings,
                error: Some(format!("BMS 저장 실패: {e}")),
            };
        }
        files_written.push(bms_name);
    }

    if options.include_raw_score {
        if let Err(e) = write_file_atomic(&out_dir.join("score.txt"), entry.raw_score_text.as_bytes()) {
            return ChartExportResult {
                id: entry.id.clone(),
                name: entry.name.clone(),
                ok: false,
                out_dir: out_dir_str,
                files_written,
                warnings,
                error: Some(format!("score.txt 저장 실패: {e}")),
            };
        }
        files_written.push("score.txt".to_string());
    }

    if options.include_cover && entry.cover_path_id.is_some() {
        let decoded = match (entry.cover_asset_file.as_deref(), entry.cover_path_id) {
            (Some(file_str), Some(path_id)) => asset_cache
                .get(file_str)
                .and_then(|bytes| load_cover_png_from_bytes(Path::new(file_str), path_id, bytes)),
            _ => None,
        };
        match decoded {
            Some((_, _, png)) => match write_file_atomic(&out_dir.join("cover.png"), &png) {
                Ok(()) => files_written.push("cover.png".to_string()),
                Err(e) => warnings.push(format!("cover.png 저장 실패: {e}")),
            },
            None => warnings.push(format!(
                "커버 썸네일 디코딩 실패: {}",
                entry.cover_name.as_deref().unwrap_or("unknown")
            )),
        }
    }

    ChartExportResult {
        id: entry.id.clone(),
        name: entry.name.clone(),
        ok: true,
        out_dir: out_dir_str,
        files_written,
        warnings,
        error: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_handles_reserved_device_names_case_insensitively() {
        for n in [
            "CON", "prn", "Aux", "nul", "CONIN$", "conout$", "COM1", "com5", "Com9", "LPT1",
            "lpt3", "LPT9",
        ] {
            let s = sanitize_filename(n);
            assert_ne!(s.to_ascii_uppercase(), n.to_ascii_uppercase(), "{n}");
            assert!(!is_reserved_device_name(&s), "{n} -> {s}");
        }
        assert_eq!(sanitize_filename("com7.bms"), "com7_.bms");
        assert_eq!(sanitize_filename("COM10"), "COM10");
        assert_eq!(sanitize_filename("CONSOLE"), "CONSOLE");
        assert_eq!(sanitize_filename("a:b?c*"), "a_b_c_");
        assert_eq!(sanitize_filename("  trailing. . "), "trailing");
        assert_eq!(sanitize_filename("..."), "chart");
        assert_eq!(sanitize_filename(&"가".repeat(200)).chars().count(), 120);
    }

    #[test]
    fn unique_chart_id_disambiguates_cross_file_collisions() {
        let mut used = HashSet::new();
        assert_eq!(make_unique_chart_id("Score_1-1", "a.assets", &mut used), "Score_1-1");
        assert_eq!(
            make_unique_chart_id("Score_1-1", "b.bundle", &mut used),
            "Score_1-1@b.bundle"
        );
        assert_eq!(
            make_unique_chart_id("Score_1-1", "b.bundle", &mut used),
            "Score_1-1@b.bundle#2"
        );
    }

    #[test]
    fn match_cover_prefers_longest_deterministic_match() {
        let mut idx = HashMap::new();
        idx.insert(
            "1-1".to_string(),
            CoverRef {
                file_path: "a".to_string(),
                path_id: 1,
                name: "Thumbnail_1-1".to_string(),
                original_key: "1-1".to_string(),
            },
        );
        idx.insert(
            "1-10".to_string(),
            CoverRef {
                file_path: "a".to_string(),
                path_id: 2,
                name: "Thumbnail_1-10".to_string(),
                original_key: "1-10".to_string(),
            },
        );
        let matched = match_cover("Score_1-10_hard", &idx).expect("cover match");
        assert_eq!(matched.name, "Thumbnail_1-10");
    }

    #[test]
    fn encode_flipped_png_flips_in_place_for_odd_and_even_heights() {
        // 2x3 RGBA: row0=red, row1=green, row2=blue
        let src = vec![
            255, 0, 0, 255, 255, 0, 0, 255,
            0, 255, 0, 255, 0, 255, 0, 255,
            0, 0, 255, 255, 0, 0, 255, 255,
        ];
        let png_bytes = encode_flipped_png(src, 2, 3).expect("png encode");
        let decoder = png::Decoder::new(Cursor::new(&png_bytes));
        let mut reader = decoder.read_info().expect("png header");
        let mut out = vec![0; reader.output_buffer_size()];
        reader.next_frame(&mut out).expect("png frame");
        assert_eq!(&out[0..4], &[0, 0, 255, 255]);
        assert_eq!(&out[8..12], &[0, 255, 0, 255]);
        assert_eq!(&out[16..20], &[255, 0, 0, 255]);

        assert!(decode_unity_texture(&[0u8; 4], 0, 1, 4).is_none());
        assert!(decode_unity_texture(&[0u8; 4], MAX_TEXTURE_DIM + 1, 1, 4).is_none());
        assert!(decode_unity_texture(&[], 2, 2, 4).is_none());
    }

    #[test]
    fn write_file_atomic_replaces_existing_and_cleans_up() {
        let dir = std::env::temp_dir().join(format!(
            "pastel-parade-atomic-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("sample.bms");
        write_file_atomic(&target, b"first").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"first");
        write_file_atomic(&target, b"second").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"second");
        // 대상이 디렉터리이면 실패하고 임시 파일이 남지 않아야 함
        let subdir = dir.join("existing_dir");
        fs::create_dir_all(&subdir).unwrap();
        assert!(write_file_atomic(&subdir, b"data").is_err());
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover temp files: {leftovers:?}");
        let _ = fs::remove_dir_all(&dir);
    }
}
