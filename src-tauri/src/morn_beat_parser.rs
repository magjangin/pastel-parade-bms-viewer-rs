use std::sync::OnceLock;

use regex::Regex;

use crate::models::{ParsedChart, ParsedNote};

fn bpm_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"(?i)bpm\s*[:=]?\s*(\d+(?:\.\d+)?)").expect("valid bpm regex"))
}

/// `bpm 150`처럼 BPM만 적힌 줄
fn bpm_line_regex() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| {
        Regex::new(r"(?i)^bpm\s*[:=]?\s*\d+(?:\.\d+)?\s*$").expect("valid bpm line regex")
    })
}

/// 메타데이터 줄(`bpm 150`, `BPM: 145`, `title=...` 등) 판별. 악보 줄에는 `:`·`=`가 나오지 않는다.
fn is_metadata_line(line: &str) -> bool {
    line.contains(':') || line.contains('=') || bpm_line_regex().is_match(line)
}

fn strip_comment(line: &str) -> &str {
    match line.find("//") {
        Some(idx) => &line[..idx],
        None => line,
    }
}

fn tokenize_measure(line: &str) -> Vec<String> {
    let chars: Vec<char> = line.chars().collect();
    let mut result = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if matches!(c, ' ' | '\t' | '|' | ',') {
            i += 1;
            continue;
        }
        if c == '[' {
            if let Some(rel_end) = chars[i + 1..].iter().position(|&ch| ch == ']') {
                let end = i + 1 + rel_end;
                let group: String = chars[i + 1..end].iter().collect();
                result.push(group);
                i = end + 1;
                continue;
            }
        }
        result.push(c.to_string());
        i += 1;
    }
    result
}

pub fn map_char_to_channel(ch: char) -> &'static str {
    match ch {
        '1' | '2' | '3' | '4' | 'v' => "11", // 기본/좌측 액션
        '5' | '6' | '7' | '8' | '9' => "14", // 보조/우측 액션
        'i' | 'e' | 'b' | 'f' => "18",       // 연출/종료 이벤트
        _ => "12",
    }
}

fn is_score_char(c: char) -> bool {
    c.is_alphanumeric()
        || matches!(c, '-' | '[' | ']' | '_' | '.' | ' ' | '\t' | '|' | ',' | '/')
}

/// Pastel☆Parade MornBeatScore 텍스트 여부 판별
pub fn looks_like_morn_beat_score(name: &str, text: &str) -> bool {
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if text.trim().is_empty() || text.len() < 16 {
        return false;
    }
    let trimmed = text.trim_start();
    if trimmed.starts_with('{')
        || trimmed.starts_with('<')
        || trimmed
            .as_bytes()
            .get(..7)
            .map(|b| b.eq_ignore_ascii_case(b"Shader "))
            .unwrap_or(false)
    {
        return false;
    }

    // 게임 채보의 이름은 모두 Score_/_Score_로 시작한다. 마디 한 줄이 "0"이나 "[46]"처럼 짧거나
    // 48칸처럼 길 수도 있으므로, 이름이 맞으면 줄 모양은 표기 문자만 확인한다.
    let named = name
        .trim_start_matches('_')
        .get(..6)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("Score_"));
    if named {
        let mut lines = text
            .split('\n')
            .map(|l| strip_comment(l).trim())
            .filter(|l| !l.is_empty() && !is_metadata_line(l))
            .peekable();
        return lines.peek().is_some()
            // 제어 문자는 parse_chart가 건너뛴다
            && lines.all(|l| l.chars().all(|c| c.is_control() || is_score_char(c)));
    }

    let mut score_lines = 0usize;
    let mut total_lines = 0usize;
    let mut zero_count = 0usize;

    for raw_line in text.split('\n') {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        total_lines += 1;
        let char_len = line.chars().count();
        if (4..=80).contains(&char_len)
            && line.chars().all(is_score_char)
        {
            let z = line.chars().filter(|&c| c == '0' || c == '-').count();
            if z >= 2 {
                score_lines += 1;
                zero_count += z;
            }
        }
    }

    score_lines >= 4 && score_lines.saturating_mul(2) >= total_lines && zero_count >= 16
}

/// MornBeatScore 마디 텍스트 파싱
pub fn parse_chart(_id: &str, name: &str, raw_text: &str, default_bpm: f64) -> ParsedChart {
    let raw_text = raw_text.strip_prefix('\u{FEFF}').unwrap_or(raw_text);
    let mut bpm = if default_bpm.is_finite() && default_bpm > 0.0 {
        default_bpm
    } else {
        120.0
    };
    if let Some(caps) = bpm_regex().captures(raw_text) {
        if let Some(m) = caps.get(1) {
            if let Ok(parsed_bpm) = m.as_str().parse::<f64>() {
                if parsed_bpm.is_finite() && (30.0..=400.0).contains(&parsed_bpm) {
                    bpm = parsed_bpm;
                }
            }
        }
    }

    let mut notes = Vec::new();
    let mut measure = 0usize;

    for raw_line in raw_text.split('\n') {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() || is_metadata_line(line) {
            continue;
        }
        let tokens = tokenize_measure(line);
        if tokens.is_empty() {
            continue;
        }
        let token_count = tokens.len() as f64;
        for (i, tok) in tokens.iter().enumerate() {
            let frac = (i as f64) / token_count;
            for ch in tok.chars() {
                if ch.is_control() || matches!(ch, '0' | '-' | '.' | '_' | ' ' | ',' | '/') {
                    continue;
                }
                let channel = map_char_to_channel(ch);
                notes.push(ParsedNote {
                    measure,
                    fraction: frac,
                    action_char: ch,
                    channel,
                });
            }
        }
        measure += 1;
    }

    ParsedChart {
        name: name.to_string(),
        initial_bpm: bpm,
        measure_count: measure,
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_scores_with_short_or_long_measures_are_accepted() {
        // Score_4-2, Score_1-4, Score_Parade, _Score_2-4Y의 줄 모양
        assert!(looks_like_morn_beat_score("Score_4-2", "0\n0\n0\n506\n003\n040\n0\n506\n"));
        assert!(looks_like_morn_beat_score("Score_1-4", "[46K][4][56]0[46][4][56]0\n[Y47][5][Y5][5]\n"));
        assert!(looks_like_morn_beat_score("Score_Parade", "0\n[PC]\n0\nC\n0\nC\n0\nC\n0\n[PC]\n"));
        let long = "100000 200000  300000 400000    000000 000000  100000 200000";
        assert!(looks_like_morn_beat_score("_Score_2-4Y", &format!("{long}    {long}\n")));
        // 이름이 다르면 예전처럼 줄 모양까지 본다
        assert!(!looks_like_morn_beat_score("StageNames", "0\n0\n0\n506\n003\n040\n0\n506\n"));
        assert!(!looks_like_morn_beat_score("Score_Table", "title: 점수표\n합계 = 100점!\n(비고)\n"));
    }

    #[test]
    fn metadata_lines_are_not_parsed_as_measures() {
        let raw = "bpm 150\nBPM: 151\ntitle=Song\n00001000\n0000[1f]000\n";
        let chart = parse_chart("s", "s", raw, 120.0);
        assert!((chart.initial_bpm - 150.0).abs() < 1e-9);
        assert_eq!(chart.measure_count, 2);
        assert_eq!(chart.notes.len(), 3);
        assert_eq!(chart.notes[0].measure, 0);
        assert!(is_metadata_line("bpm150"));
        assert!(!is_metadata_line("0000b000"));
    }

    #[test]
    fn strips_utf8_bom_skips_control_chars_and_guards_default_bpm() {
        let raw = "\u{FEFF}00001000\n00002000\n00003000\n00004000\n0000\x0b5000\n";
        assert!(looks_like_morn_beat_score("Score_BOM", raw));
        let chart = parse_chart("s", "s", raw, f64::NAN);
        assert!((chart.initial_bpm - 120.0).abs() < 1e-9);
        assert_eq!(chart.measure_count, 5);
        assert_eq!(chart.notes.len(), 5);
        assert!(chart.notes.iter().all(|n| !n.action_char.is_control()));

        let chart_inf = parse_chart("s", "s", "00001000\n", f64::INFINITY);
        assert!((chart_inf.initial_bpm - 120.0).abs() < 1e-9);
    }
}
