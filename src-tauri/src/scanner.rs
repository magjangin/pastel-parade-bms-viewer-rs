use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::time::Instant;

use base64::Engine;
use rayon::prelude::*;

use crate::bms_exporter;
use crate::models::{
    ChartExportResult, ExportBatchResult, ExportOptions, StageChartEntry,
};
use crate::morn_beat_parser;
use crate::unity_bundle::{
    AssetValue, SerializedFile, UnityBundle, CLASS_TEXTURE2D, CLASS_TEXT_ASSET,
};

pub const DEFAULT_GAME_PATH: &str = r"H:\steam\steamapps\common\PastelParade";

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

    // 1. Thumbnail_* 커버 텍스처 병렬 수집 (정렬 순서 유지하여 우선순위 일관성 보장)
    let per_file_covers: Vec<Vec<(String, CoverRef)>> = asset_files
        .par_iter()
        .map(|af| scan_thumbnail_textures(af))
        .collect();

    let mut cover_index: HashMap<String, CoverRef> = HashMap::new();
    for list in per_file_covers {
        for (key_lower, cref) in list {
            cover_index.entry(key_lower).or_insert(cref);
        }
    }

    // 2. 스캔 대상 목록 구성 (.assets + StreamingAssets/aa/StandaloneWindows64/*.bundle)
    let mut targets: Vec<(PathBuf, bool)> = asset_files.into_iter().map(|p| (p, false)).collect();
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
        for b in bundles {
            targets.push((b, true));
        }
    }

    // 3. MornBeatScore TextAsset 병렬 스캔
    let per_target_scores: Vec<Vec<(String, String, String)>> = targets
        .par_iter()
        .map(|(path, is_bundle)| scan_score_file(path, *is_bundle))
        .collect();

    let mut results = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for items in per_target_scores {
        for (asset_name, file_name, text) in items {
            let dedup_key = format!("{}@{}", asset_name, file_name).to_ascii_lowercase();
            if !seen.insert(dedup_key) {
                continue;
            }
            let cover = match_cover(&asset_name, &cover_index);
            results.push(StageChartEntry {
                id: asset_name.clone(),
                name: asset_name,
                source_file: file_name,
                bpm: 120.0,
                raw_score_text: text,
                cover_asset_file: cover.as_ref().map(|c| c.file_path.clone()),
                cover_path_id: cover.as_ref().map(|c| c.path_id),
                cover_name: cover.as_ref().map(|c| c.name.clone()),
            });
        }
    }

    results.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
    });

    Ok(results)
}

fn scan_thumbnail_textures(asset_file_path: &Path) -> Vec<(String, CoverRef)> {
    let Ok(bytes) = fs::read(asset_file_path) else {
        return Vec::new();
    };
    let Ok(sf) = SerializedFile::parse(&bytes) else {
        return Vec::new();
    };

    let file_path_str = asset_file_path.to_string_lossy().to_string();
    let mut out = Vec::new();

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
            out.push((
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
    out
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

    // 4. 부분 일치
    for (k_lower, v) in cover_index {
        if v.original_key.len() >= 3 && key_lower.contains(k_lower.as_str()) {
            return Some(v);
        }
    }

    None
}

fn scan_score_file(file_path: &Path, is_bundle: bool) -> Vec<(String, String, String)> {
    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_string();

    if is_bundle {
        let Ok(bundle) = UnityBundle::open_assets_only(file_path) else {
            return Vec::new();
        };
        let Some(entry) = bundle.main_assets_entry() else {
            return Vec::new();
        };
        let Some(bytes) = bundle.entry_bytes(entry) else {
            return Vec::new();
        };
        let Ok(sf) = SerializedFile::parse(bytes) else {
            return Vec::new();
        };
        extract_scores_from_sf(&sf, &file_name)
    } else {
        let Ok(bytes) = fs::read(file_path) else {
            return Vec::new();
        };
        let Ok(sf) = SerializedFile::parse(&bytes) else {
            return Vec::new();
        };
        extract_scores_from_sf(&sf, &file_name)
    }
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
    let sf = SerializedFile::parse(&bytes).ok()?;
    let obj = sf.find_object(path_id)?;

    // 1. TypeTree 존재 시 표준 경로
    if let Ok(tex) = sf.read_object(obj) {
        if let (Some(w), Some(h), Some(fmt)) = (
            tex.get("m_Width").and_then(AssetValue::as_i64),
            tex.get("m_Height").and_then(AssetValue::as_i64),
            tex.get("m_TextureFormat").and_then(AssetValue::as_i64),
        ) {
            if w > 0 && h > 0 {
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
                            if let Some(streamed) = read_external_ress(asset_path, spath, offset, size) {
                                raw = streamed;
                            }
                        }
                    }
                }

                if !raw.is_empty() {
                    if let Some(rgba) = decode_unity_texture(&raw, w as usize, h as usize, fmt as i32) {
                        if let Some(png) = encode_flipped_png(&rgba, w as u32, h as u32) {
                            return Some((w as u32, h as u32, png));
                        }
                    }
                }
            }
        }
    }

    // 2. Unity 6 TypeTree 미포함 직접 바이너리 리더
    let (w, h, fmt, raw) = sf.read_unity6_texture2d_direct(obj, asset_path)?;
    let rgba = decode_unity_texture(&raw, w, h, fmt)?;
    let png = encode_flipped_png(&rgba, w as u32, h as u32)?;
    Some((w as u32, h as u32, png))
}

fn read_external_ress(asset_path: &Path, stream_path: &str, offset: u64, size: u64) -> Option<Vec<u8>> {
    use std::io::{Read, Seek, SeekFrom};
    let file_name = stream_path
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(stream_path);
    let res_path = asset_path.parent()?.join(file_name);
    let mut f = fs::File::open(res_path).ok()?;
    f.seek(SeekFrom::Start(offset)).ok()?;
    let mut buf = vec![0u8; size as usize];
    f.read_exact(&mut buf).ok()?;
    Some(buf)
}

pub fn png_to_data_url(png_bytes: &[u8]) -> String {
    let b64 = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{b64}")
}

fn u32_bgra_to_rgba(pixels: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() * 4);
    for &p in pixels {
        let b = (p & 0xFF) as u8;
        let g = ((p >> 8) & 0xFF) as u8;
        let r = ((p >> 16) & 0xFF) as u8;
        let a = ((p >> 24) & 0xFF) as u8;
        out.extend_from_slice(&[r, g, b, a]);
    }
    out
}

fn decode_unity_texture(data: &[u8], w: usize, h: usize, fmt: i32) -> Option<Vec<u8>> {
    let count = w.checked_mul(h)?;
    match fmt {
        // RGB24
        3 => {
            if data.len() < count * 3 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for c in data[..count * 3].chunks_exact(3) {
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
            Some(out)
        }
        // RGBA32
        4 => {
            if data.len() < count * 4 {
                return None;
            }
            Some(data[..count * 4].to_vec())
        }
        // ARGB32
        5 => {
            if data.len() < count * 4 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for c in data[..count * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
            Some(out)
        }
        // BGRA32
        14 => {
            if data.len() < count * 4 {
                return None;
            }
            let mut out = Vec::with_capacity(count * 4);
            for c in data[..count * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
            Some(out)
        }
        // DXT1 (BC1)
        10 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc1(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // DXT5 (BC3)
        12 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc3(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // BC7
        25 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_bc7(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // DXT1Crunched (28) / DXT5Crunched (29) / ETC_RGB4Crunched (64) / ETC2_RGBA8Crunched (65)
        28 | 29 | 64 | 65 => {
            let mut buf = vec![0u32; count];
            if texture2ddecoder::decode_unity_crunch(data, w, h, &mut buf).is_ok() {
                return Some(u32_bgra_to_rgba(&buf));
            }
            if texture2ddecoder::decode_crunch(data, w, h, &mut buf).is_ok() {
                return Some(u32_bgra_to_rgba(&buf));
            }
            None
        }
        // ETC_RGB4
        34 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc1(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ETC2_RGB
        45 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc2_rgb(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        // ETC2_RGBA8
        47 => {
            let mut buf = vec![0u32; count];
            texture2ddecoder::decode_etc2_rgba8(data, w, h, &mut buf).ok()?;
            Some(u32_bgra_to_rgba(&buf))
        }
        _ => None,
    }
}

fn encode_flipped_png(rgba: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let row_bytes = (width as usize) * 4;
    if rgba.len() < row_bytes * (height as usize) {
        return None;
    }
    let mut flipped = Vec::with_capacity(rgba.len());
    for y in (0..height as usize).rev() {
        let start = y * row_bytes;
        flipped.extend_from_slice(&rgba[start..start + row_bytes]);
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(Cursor::new(&mut out), width, height);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut writer = enc.write_header().ok()?;
        writer.write_image_data(&flipped).ok()?;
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
        .trim_end_matches(|c: char| c == '.' || c == ' ')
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
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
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

pub fn export_batch(
    entries: &[StageChartEntry],
    output_dir: &Path,
    options: &ExportOptions,
) -> ExportBatchResult {
    let started = Instant::now();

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

    let results: Vec<ChartExportResult> = entries
        .par_iter()
        .zip(safe_names.into_par_iter())
        .map(|(entry, safe_name)| export_one(entry, output_dir, options, safe_name))
        .collect();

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
        if let Err(e) = fs::write(out_dir.join(&bms_name), built.bms_text.as_bytes()) {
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
        if let Err(e) = fs::write(out_dir.join("score.txt"), entry.raw_score_text.as_bytes()) {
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

    if options.include_cover {
        if let Some((_, _, png)) = load_cover_png(entry) {
            match fs::write(out_dir.join("cover.png"), &png) {
                Ok(()) => files_written.push("cover.png".to_string()),
                Err(e) => warnings.push(format!("cover.png 저장 실패: {e}")),
            }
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
            "CON", "prn", "Aux", "nul", "COM1", "com5", "Com9", "LPT1", "lpt3", "LPT9",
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
}
