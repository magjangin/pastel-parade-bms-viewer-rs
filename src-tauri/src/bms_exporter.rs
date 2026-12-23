use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use crate::models::{ParsedChart, WavMappingItem};
use crate::morn_beat_parser::map_char_to_channel;

fn format_bpm(bpm: f64) -> String {
    let safe = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        120.0
    };
    let s = format!("{safe:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed.is_empty() || trimmed == "0" || trimmed == "-" {
        "120".to_string()
    } else {
        trimmed.to_string()
    }
}

fn sanitize_bms_header(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_string()
}

// ---------------------------------------------------------------------------
// 공통 출력 규칙: 오프셋 · BPM 테이블 · 충돌 없는 마디 그리드
// ---------------------------------------------------------------------------

/// 가장 고운 분할(한 마디 768칸)
const FINE_TICKS: usize = 768;

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

// Pastel☆Parade는 홀드·BPM 변경이 없어 Tap만 쓰지만, 다른 뷰어와 같은 공용 그리드 코드를 유지한다.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SlotKind {
    Tap,
    HoldStart,
    HoldEnd,
    Bpm,
}

#[derive(Clone, Debug)]
struct GridEvent {
    /// 마디 안 위치 (0.0 이상 1.0 미만, 반올림 전 실제 값)
    pos: f64,
    code: String,
    kind: SlotKind,
}

/// 채널별 마디 라인 모음. 같은 칸이 겹쳐도 덮어쓰지 않고, 출력 시 해상도를 올리거나
/// 1/768 마디 안의 빈 칸으로 밀어 모든 이벤트를 보존한다.
#[derive(Default)]
struct EventGrid {
    lines: BTreeMap<(i32, String), Vec<GridEvent>>,
    max_measure: i32,
}

impl EventGrid {
    /// (마디, 마디 안 위치)
    fn locate(beat: f64) -> (i32, f64) {
        let b = if beat.is_finite() { beat.max(0.0) } else { 0.0 };
        // 마디 끝에서 반올림으로 다음 마디 첫 칸이 되는 이벤트는 다음 마디로 넘긴다
        let whole = b.floor();
        let carry = (fine_tick(b - whole) >= FINE_TICKS) as i64;
        let measure = (whole as i64).saturating_add(carry).min(i32::MAX as i64) as i32;
        let pos = (b - measure as f64).clamp(0.0, 1.0);
        (measure, pos)
    }

    fn place(&mut self, beat: f64, channel: &str, code: &str, kind: SlotKind) {
        let (measure, pos) = Self::locate(beat);
        if measure > self.max_measure {
            self.max_measure = measure;
        }
        self.lines
            .entry((measure, channel.to_string()))
            .or_default()
            .push(GridEvent {
                pos,
                code: code.to_string(),
                kind,
            });
    }

    /// 모든 라인을 `#mmmcc:` 형식으로 출력하고, 빈 칸을 찾지 못해 합쳐진(버려진) 이벤트 수를 돌려준다.
    fn render(&self, out: &mut String) -> usize {
        let mut merged = 0;
        for ((measure, channel), events) in &self.lines {
            let (res, slots, lost) = resolve_line(events);
            merged += lost;
            let step = slots.iter().fold(res, |g, &(t, _)| gcd(g, t)).max(1);
            let mut cells = vec!["00"; res / step];
            for &(t, code) in &slots {
                cells[t / step] = code;
            }
            let _ = write!(out, "#{measure:03}{channel}:");
            for c in cells {
                out.push_str(c);
            }
            out.push('\n');
        }
        merged
    }
}

/// 마디 안 위치를 놓을 768분할 칸(마디 끝이면 768). 192분할로 반올림하면 1/128·1/256마디나 5·7연음이
/// 최대 1/384마디 어긋난다(줄 길이는 `render`가 최대공약수로 줄이므로 길어지지 않는다).
fn fine_tick(pos: f64) -> usize {
    (pos * FINE_TICKS as f64).round().max(0.0) as usize
}

fn tick_at(pos: f64) -> usize {
    fine_tick(pos).min(FINE_TICKS - 1)
}

/// 한 라인의 이벤트를 칸에 배치한다. 반환: (해상도, (틱, 코드) 목록, 합쳐진 이벤트 수)
fn resolve_line(events: &[GridEvent]) -> (usize, Vec<(usize, &str)>, usize) {
    // 같은 위치의 BPM 변경은 마지막 값만 의미가 있으므로 덮어쓴다 (경고 대상 아님).
    let mut evs: Vec<&GridEvent> = Vec::with_capacity(events.len());
    for e in events {
        if e.kind == SlotKind::Bpm {
            let t = tick_at(e.pos);
            if let Some(i) = evs
                .iter()
                .position(|o| o.kind == SlotKind::Bpm && tick_at(o.pos) == t)
            {
                evs[i] = e;
                continue;
            }
        }
        evs.push(e);
    }

    // 1) 모든 이벤트가 서로 다른 칸에 들어가면 그대로 쓴다.
    let mut used = [false; FINE_TICKS];
    if evs
        .iter()
        .all(|e| !std::mem::replace(&mut used[tick_at(e.pos)], true))
    {
        let slots = evs.iter().map(|e| (tick_at(e.pos), e.code.as_str())).collect();
        return (FINE_TICKS, slots, 0);
    }

    // 2) 겹치면(동시 노트 · 끝=다음 시작) 끝 마커를 먼저 고정하고,
    //    나머지는 1/768 마디 이웃 빈 칸으로 민다. 홀드 시작은 뒤로만 민다.
    let rank = |k: SlotKind| match k {
        SlotKind::HoldEnd => 0,
        SlotKind::Bpm => 1,
        SlotKind::HoldStart | SlotKind::Tap => 2,
    };
    let mut order = evs;
    order.sort_by(|a, b| {
        rank(a.kind)
            .cmp(&rank(b.kind))
            .then(tick_at(a.pos).cmp(&tick_at(b.pos)))
    });
    let mut taken = vec![false; FINE_TICKS];
    let mut slots: Vec<(usize, &str)> = Vec::with_capacity(order.len());
    let mut lost = 0;
    for e in order {
        let d = tick_at(e.pos) as i64;
        let deltas: &[i64] = match e.kind {
            SlotKind::HoldEnd => &[0, -1, 1],
            SlotKind::HoldStart => &[0, 1],
            SlotKind::Bpm => &[0],
            // 한 순간에 같은 채널로 최대 5개까지 겹친다. 마디 첫 칸이면 앞쪽이 없으므로 뒤로 4칸까지 본다
            SlotKind::Tap => &[0, 1, -1, 2, -2, 3, -3, 4],
        };
        let free = deltas
            .iter()
            .map(|o| d + o)
            .find(|&t| t >= 0 && (t as usize) < FINE_TICKS && !taken[t as usize]);
        match free {
            Some(t) => {
                taken[t as usize] = true;
                slots.push((t as usize, e.code.as_str()));
            }
            None => lost += 1,
        }
    }
    slots.sort_by_key(|s| s.0);
    (FINE_TICKS, slots, lost)
}

pub struct BmsBuildOutput {
    pub bms_text: String,
    pub wav_mappings: Vec<WavMappingItem>,
    pub channel_counts: BTreeMap<String, usize>,
    /// 출력 중 생긴 손실 경고 (비어 있으면 문제 없음)
    pub warnings: Vec<String>,
}

/// Pastel☆Parade MornBeatScore 파싱 결과를 BMS(.bms)로 변환
///
/// 악보에는 음원 시각 기준점이 없으므로 `#BMSEDITER_OFFSET`은 쓰지 않는다 (마디 0 = 음원 0초로 간주).
pub fn to_bms(chart: &ParsedChart) -> BmsBuildOutput {
    let mut out = String::with_capacity(4096);
    let _ = writeln!(out, "*---------------------- HEADER FIELD");
    let _ = writeln!(out, "#PLAYER 1");
    let _ = writeln!(out, "#TITLE {}", sanitize_bms_header(&chart.name));
    let _ = writeln!(out, "#SUBTITLE PastelParade");
    let _ = writeln!(out, "#BPM {}", format_bpm(chart.initial_bpm));
    let _ = writeln!(out, "#BMSEDITER_PROFILE pastel_parade");

    // 사용된 문자별 빈도 및 #WAV01.. 할당
    let mut char_counts: HashMap<char, usize> = HashMap::new();
    let mut distinct_chars = BTreeSet::new();
    let mut channel_counts: BTreeMap<String, usize> = BTreeMap::new();
    for n in &chart.notes {
        if n.action_char.is_control() {
            continue;
        }
        *char_counts.entry(n.action_char).or_insert(0) += 1;
        distinct_chars.insert(n.action_char);
        *channel_counts.entry(n.channel.to_string()).or_insert(0) += 1;
    }

    let mut char_to_wav: HashMap<char, String> = HashMap::new();
    let mut wav_mappings = Vec::new();
    let mut next_wav = 1u32;
    let mut dropped_chars = 0usize;
    for ch in distinct_chars {
        if next_wav > 255 {
            dropped_chars += 1;
            continue;
        }
        let code = format!("{next_wav:02X}");
        let filename = format!("action_{ch}.wav");
        let _ = writeln!(out, "#WAV{code} {filename}");
        wav_mappings.push(WavMappingItem {
            code: code.clone(),
            action_char: ch.to_string(),
            channel: map_char_to_channel(ch).to_string(),
            filename,
            count: *char_counts.get(&ch).unwrap_or(&0),
        });
        char_to_wav.insert(ch, code);
        next_wav += 1;
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "*---------------------- MAIN DATA FIELD");

    let mut grid = EventGrid::default();
    let mut dropped_notes = 0usize;
    for note in &chart.notes {
        if note.action_char.is_control() {
            continue;
        }
        let Some(code) = char_to_wav.get(&note.action_char) else {
            dropped_notes += 1;
            continue;
        };
        grid.place(
            note.measure as f64 + note.fraction,
            note.channel,
            code,
            SlotKind::Tap,
        );
    }
    let merged = grid.render(&mut out);

    let mut warnings = Vec::new();
    if merged > 0 {
        warnings.push(format!(
            "같은 채널·위치에 겹친 노트 {merged}개를 옆 빈 칸에도 배치하지 못해 합쳤습니다."
        ));
    }
    if dropped_chars > 0 {
        warnings.push(format!(
            "액션 문자 종류가 255개를 넘어 {dropped_chars}종(노트 {dropped_notes}개)을 출력하지 못했습니다."
        ));
    }

    BmsBuildOutput {
        bms_text: out,
        wav_mappings,
        channel_counts,
        warnings,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::morn_beat_parser::parse_chart;

    #[test]
    fn simultaneous_actions_on_one_channel_are_all_kept() {
        // [12]: 둘 다 채널 11 → 한 칸에 겹치므로 두 번째는 1/768 마디 뒤로
        let chart = parse_chart("s", "s", "0000\n[12]000\n0000\n0000\n", 120.0);
        let built = to_bms(&chart);
        let line = built
            .bms_text
            .lines()
            .find(|l| l.starts_with("#00111:"))
            .expect("measure 1 line");
        let body = &line[7..];
        assert_eq!(body.len(), 768 * 2, "{line}");
        assert_eq!(&body[..4], "0102", "{line}");
        assert!(built.warnings.is_empty(), "{:?}", built.warnings);
        assert!(!built.bms_text.contains("#BMSEDITER_OFFSET"));
    }

    #[test]
    fn simultaneous_taps_up_to_five_are_all_kept() {
        let mut grid = EventGrid::default();
        for code in ["01", "02", "03", "04", "0A"] {
            grid.place(1.0, "11", code, SlotKind::Tap);
        }
        for code in ["05", "06", "07", "08", "09"] {
            grid.place(1.5, "11", code, SlotKind::Tap);
        }
        let mut out = String::new();
        assert_eq!(grid.render(&mut out), 0);
        assert!(out.starts_with("#00111:010203040A"), "{out}");
        assert!(out.contains("0907050608"), "{out}");
    }

    #[test]
    fn grid_prefers_a_resolution_that_keeps_positions_exact() {
        let mut grid = EventGrid::default();
        for i in 0..3 {
            grid.place(i as f64 / 128.0, "11", "01", SlotKind::Tap);
        }
        let mut out = String::new();
        assert_eq!(grid.render(&mut out), 0);
        let line = out.trim_end();
        assert!(line.starts_with("#00011:010101"), "{line}");
        assert_eq!(line.len() - "#00011:".len(), 128 * 2, "{line}");
    }

    #[test]
    fn sanitizes_title_and_guards_non_finite_bpm_and_huge_beat() {
        let mut chart = parse_chart("s", "Title\r\n#BPM 999\x07", "00001000\n", 120.0);
        chart.initial_bpm = f64::NAN;
        let built = to_bms(&chart);
        assert!(built.bms_text.contains("#TITLE Title  #BPM 999\n"));
        assert!(!built.bms_text.lines().any(|l| l == "#BPM 999"));
        assert!(built.bms_text.contains("#BPM 120\n"));

        assert_eq!(format_bpm(0.0), "120");
        assert_eq!(format_bpm(-0.0), "120");
        assert_eq!(format_bpm(f64::INFINITY), "120");
        assert_eq!(format_bpm(0.0001), "120");
        assert_eq!(format_bpm(135.5), "135.5");

        let (m, pos) = EventGrid::locate(1e20);
        assert!(m >= 0);
        assert!((0.0..=1.0).contains(&pos));
    }

    /// 렌더 결과 한 줄에서 채워진 칸의 (마디 안 위치) 목록
    fn line_positions(line: &str) -> Vec<f64> {
        let data = &line[7..];
        let n = data.len() / 2;
        (0..n)
            .filter(|i| &data[i * 2..i * 2 + 2] != "00")
            .map(|i| i as f64 / n as f64)
            .collect()
    }

    #[test]
    fn grid_rounds_off_grid_notes_to_768ths() {
        // 5·7연음은 192분할로 놓으면 최대 1/384마디(BPM 120에서 5.2ms) 어긋난다
        for div in [5usize, 7, 11] {
            let mut grid = EventGrid::default();
            for i in 0..div {
                grid.place(i as f64 / div as f64, "11", "01", SlotKind::Tap);
            }
            let mut out = String::new();
            assert_eq!(grid.render(&mut out), 0);
            let got = line_positions(out.trim_end());
            assert_eq!(got.len(), div, "{out}");
            for (i, pos) in got.iter().enumerate() {
                assert!(
                    (pos - i as f64 / div as f64).abs() <= 0.5001 / 768.0,
                    "1/{div} #{i}: {pos}"
                );
            }
        }
    }

    #[test]
    fn grid_keeps_jittered_notes_on_the_192_grid() {
        // 음원 시각에서 되돌린 위치의 작은 흔들림 때문에 줄이 768칸으로 늘어나지 않는다
        let mut grid = EventGrid::default();
        grid.place(0.25 + 0.0005, "11", "01", SlotKind::Tap);
        grid.place(0.75 - 0.0005, "11", "01", SlotKind::Tap);
        let mut out = String::new();
        assert_eq!(grid.render(&mut out), 0);
        assert_eq!(out.trim_end(), "#00011:00010001");
    }

    #[test]
    fn grid_carries_only_near_measure_ends_to_the_next_measure() {
        let mut grid = EventGrid::default();
        grid.place(1.0 - 0.4 / 768.0, "11", "01", SlotKind::Tap);
        grid.place(3.0 - 1.4 / 768.0, "11", "01", SlotKind::Tap);
        let mut out = String::new();
        assert_eq!(grid.render(&mut out), 0);
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "#00111:01");
        assert!(lines[1].starts_with("#00211:"), "{out}");
        assert_eq!(line_positions(lines[1]), vec![767.0 / 768.0]);
    }
}
