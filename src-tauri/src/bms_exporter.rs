use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write;

use crate::models::{ParsedChart, WavMappingItem};
use crate::morn_beat_parser::map_char_to_channel;

const TICKS_PER_MEASURE: usize = 192;

fn format_bpm(bpm: f64) -> String {
    let s = format!("{bpm:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    trimmed.to_string()
}

fn gcd(mut a: usize, mut b: usize) -> usize {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

fn gcd_all(arr: &[String]) -> usize {
    let mut g = TICKS_PER_MEASURE;
    for (i, v) in arr.iter().enumerate() {
        if v != "00" {
            g = gcd(g, i);
        }
    }
    g.max(1)
}

pub struct BmsBuildOutput {
    pub bms_text: String,
    pub wav_mappings: Vec<WavMappingItem>,
    pub channel_counts: BTreeMap<String, usize>,
}

/// Pastel☆Parade MornBeatScore 파싱 결과를 BMS(.bms)로 변환
pub fn to_bms(chart: &ParsedChart) -> BmsBuildOutput {
    let mut out = String::with_capacity(4096);
    writeln!(out, "*---------------------- HEADER FIELD").unwrap();
    writeln!(out, "#PLAYER 1").unwrap();
    writeln!(out, "#TITLE {}", chart.name).unwrap();
    writeln!(out, "#SUBTITLE PastelParade").unwrap();
    writeln!(out, "#BPM {}", format_bpm(chart.initial_bpm)).unwrap();
    writeln!(out, "#BMSEDITER_PROFILE pastel_parade").unwrap();

    // 사용된 문자별 빈도 및 #WAV01.. 할당
    let mut char_counts: HashMap<char, usize> = HashMap::new();
    let mut distinct_chars = BTreeSet::new();
    let mut channel_counts: BTreeMap<String, usize> = BTreeMap::new();
    for n in &chart.notes {
        *char_counts.entry(n.action_char).or_insert(0) += 1;
        distinct_chars.insert(n.action_char);
        *channel_counts.entry(n.channel.to_string()).or_insert(0) += 1;
    }

    let mut char_to_wav: HashMap<char, String> = HashMap::new();
    let mut wav_mappings = Vec::new();
    let mut next_wav = 1u32;
    for ch in distinct_chars {
        if next_wav > 255 {
            break;
        }
        let code = format!("{next_wav:02X}");
        let filename = format!("action_{ch}.wav");
        writeln!(out, "#WAV{code} {filename}").unwrap();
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

    writeln!(out).unwrap();
    writeln!(out, "*---------------------- MAIN DATA FIELD").unwrap();

    let mut events_by_measure: BTreeMap<(usize, &'static str), Vec<String>> = BTreeMap::new();
    for note in &chart.notes {
        let Some(code) = char_to_wav.get(&note.action_char) else {
            continue;
        };
        let mut measure = note.measure;
        let mut tick = (note.fraction * (TICKS_PER_MEASURE as f64)).round() as usize;
        if tick >= TICKS_PER_MEASURE {
            measure += 1;
            tick -= TICKS_PER_MEASURE;
        }
        let entry = events_by_measure
            .entry((measure, note.channel))
            .or_insert_with(|| vec!["00".to_string(); TICKS_PER_MEASURE]);
        entry[tick] = code.clone();
    }

    for ((measure, channel), arr) in &events_by_measure {
        let step = gcd_all(arr);
        write!(out, "#{measure:03}{channel}:").unwrap();
        let mut i = 0;
        while i < TICKS_PER_MEASURE {
            out.push_str(&arr[i]);
            i += step;
        }
        writeln!(out).unwrap();
    }

    BmsBuildOutput {
        bms_text: out,
        wav_mappings,
        channel_counts,
    }
}
