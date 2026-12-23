//! 게임의 언어 표(`globalgamemanagers.assets`의 `LocalizeSettings`)에서 스테이지·노래 제목을 읽는다.
//! 채보 `Score_2-1X`의 스테이지 제목은 `game.2-1.title`, 노래 제목은 `music.name.2_1X`에 있다.

use std::collections::HashMap;
use std::path::Path;

use crate::jackets::reader::Reader;
use crate::jackets::{some_text, AssetFile, JacketRef, ListRow};
use crate::models::StageChartEntry;

/// 앞에 있는 언어부터 쓴다.
const LANGUAGES: [&str; 3] = ["ko", "jp", "en"];

/// 채보 목록에 보일 제목과 자켓을 채운다.
pub fn apply(charts: &mut [StageChartEntry], data_dir: &Path) {
    let texts = load(&data_dir.join("globalgamemanagers.assets")).unwrap_or_else(|e| {
        eprintln!("[pastel-parade] 언어 표를 읽지 못했습니다: {e}"); // 채보 이름으로 보여 준다.
        HashMap::new()
    });
    for chart in charts {
        let file = &chart.source_file;
        let (stage, music) = keys(&chart.name).map_or((None, None), |(stage, music)| {
            (texts.get(&stage), texts.get(&music))
        });
        chart.row = ListRow {
            title: stage.unwrap_or(&chart.name).clone(),
            artist: stage.and(music).cloned(),
            info: Some(if stage.is_some() {
                format!("{}  ·  {file}", chart.name)
            } else {
                file.clone()
            }),
            jacket: chart
                .cover_asset_file
                .as_ref()
                .zip(chart.cover_path_id)
                .map(|(file, id)| JacketRef::new(file, format!("#{id}"))),
        };
    }
}

fn load(path: &Path) -> Result<HashMap<String, String>, String> {
    let mut found = None;
    AssetFile::open(path)?.read_behaviours(None, usize::MAX, |data| {
        if data
            .get(4..)
            .is_some_and(|name| name.starts_with(b"LocalizeSettings"))
        {
            found = Some(parse(data));
        }
        found.is_none()
    })?;
    found.unwrap_or_else(|| Err("LocalizeSettings가 없습니다.".into()))
}

/// 이름, 기본 언어, 값 하나, 오브젝트 하나, 언어 목록 뒤로 언어마다 (키 목록, 글 목록)이 이어진다.
fn parse(data: &[u8]) -> Result<HashMap<String, String>, String> {
    let mut r = Reader::new(data);
    r.text()?; // m_Name
    r.text()?; // 기본 언어
    r.skip(4 + 12)?;
    let languages = texts(&mut r)?;
    let mut tables = HashMap::new();
    for i in 0..r.count(8)? {
        let (keys, values) = (texts(&mut r)?, texts(&mut r)?);
        let language = languages
            .get(i)
            .filter(|_| keys.len() == values.len())
            .ok_or("언어 표의 줄 수가 맞지 않습니다.")?;
        tables.insert(
            language.as_str(),
            keys.into_iter().zip(values).collect::<Vec<_>>(),
        );
    }
    let mut result = HashMap::new();
    for (key, value) in LANGUAGES
        .iter()
        .filter_map(|language| tables.remove(language))
        .flatten()
    {
        if let Some(value) = some_text(&value) {
            result.entry(key).or_insert(value);
        }
    }
    Ok(result)
}

fn texts(r: &mut Reader) -> Result<Vec<String>, String> {
    (0..r.count(4)?).map(|_| r.text()).collect()
}

/// 채보 이름 `Score_2-1X`로 스테이지 제목과 노래 제목의 키를 만든다.
fn keys(chart_name: &str) -> Option<(String, String)> {
    let (world, rest) = chart_name.strip_prefix("Score_")?.split_once('-')?;
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    let stage = &rest[..digits];
    if digits == 0 || world.is_empty() || !world.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let variant = rest[digits..]
        .chars()
        .next()
        .filter(|c| matches!(c, 'X' | 'Y' | 'Z'))
        .map_or(String::new(), String::from);
    Some((
        format!("game.{world}-{stage}.title"),
        format!("music.name.{world}_{stage}{variant}"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jackets::reader::Bytes;

    fn list(bytes: Bytes, items: &[&str]) -> Bytes {
        items
            .iter()
            .fold(bytes.int(items.len() as i32), |b, x| b.text(x))
    }

    #[test]
    fn korean_comes_first_and_empty_texts_fall_back() {
        let mut bytes = Bytes::default()
            .text("LocalizeSettings")
            .text("jp")
            .int(1)
            .pointer(0, 0);
        bytes = list(bytes, &["key", "jp", "ko"]).int(3);
        for values in [["키", "x"], ["日本", "日本 2"], [" 한국 ", ""]] {
            bytes = list(list(bytes, &["a", "b"]), &values);
        }
        let texts = parse(&bytes.0).unwrap();
        assert_eq!(
            (texts["a"].as_str(), texts["b"].as_str()),
            ("한국", "日本 2")
        );
        assert!(parse(&bytes.0[..bytes.0.len() - 8]).is_err());
    }

    #[test]
    fn chart_names_become_table_keys() {
        let expect = |stage: &str, music: &str| Some((stage.to_string(), music.to_string()));
        assert_eq!(
            keys("Score_2-1X"),
            expect("game.2-1.title", "music.name.2_1X")
        );
        assert_eq!(
            keys("Score_10-3"),
            expect("game.10-3.title", "music.name.10_3")
        );
        assert_eq!(
            keys("Score_1-2_old"),
            expect("game.1-2.title", "music.name.1_2")
        );
        assert_eq!(keys("Score_Tutorial-1"), None);
        assert_eq!(keys("Score_1-"), None);
        assert_eq!(keys("Tutorial"), None);
    }

    #[test]
    fn real_charts_have_titles_and_jackets() {
        let root = Path::new(crate::scanner::DEFAULT_GAME_PATH);
        if !root.is_dir() {
            return;
        }
        let charts = crate::scanner::scan_charts(root).unwrap();
        crate::jackets::check_rows(charts.iter().map(|c| &c.row));
        assert!(charts.iter().filter(|c| c.row.artist.is_some()).count() >= 30);
    }
}
