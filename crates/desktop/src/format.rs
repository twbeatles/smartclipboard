//! Presentation helpers for history rows.

use chrono::{Local, NaiveDate, NaiveDateTime};
use smartclipboard_core::database::HistoryItem;

const SUMMARY_CHARS: usize = 200;

pub fn type_label(item_type: &str) -> &'static str {
    match item_type {
        "LINK" => "링크",
        "IMAGE" => "이미지",
        "CODE" => "코드",
        "COLOR" => "색상",
        "FILE" => "파일",
        _ => "텍스트",
    }
}

/// Single-line summary for list rows.
pub fn summarize(item: &HistoryItem) -> String {
    let summary = match item.r#type.as_str() {
        "IMAGE" if item.content.is_empty() => "이미지".to_string(),
        "IMAGE" => item.content.clone(),
        "FILE" => {
            let names: Vec<&str> = item
                .content
                .lines()
                .filter(|path| !path.is_empty())
                .map(|path| path.rsplit(['\\', '/']).next().unwrap_or(path))
                .collect();
            match names.as_slice() {
                [] => String::new(),
                [name] => name.to_string(),
                [name, rest @ ..] => format!("{} 외 {}개", name, rest.len()),
            }
        }
        _ if !item.url_title.is_empty() => item.url_title.clone(),
        _ => collapse_whitespace(&item.content, SUMMARY_CHARS),
    };
    if summary.is_empty() {
        "(내용 없음)".to_string()
    } else {
        summary
    }
}

/// Stops after `limit` characters, so huge clips stay cheap to summarize.
pub fn collapse_whitespace(text: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in text.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
            count += 1;
        }
        for ch in word.chars() {
            if count >= limit {
                return out;
            }
            out.push(ch);
            count += 1;
        }
    }
    out
}

/// App timestamps are local "YYYY-MM-DD HH:MM:SS".
pub fn relative_time(timestamp: &str) -> String {
    relative_time_at(timestamp, Local::now().naive_local())
}

fn relative_time_at(timestamp: &str, now: NaiveDateTime) -> String {
    let Some(then) = parse_time(timestamp) else {
        return timestamp.to_string();
    };
    // Calendar days, like the group headings of the list.
    match (now.date() - then.date()).num_days() {
        ..=0 => match (now - then).num_seconds() {
            ..60 => "방금".to_string(),
            seconds @ 60..3600 => format!("{}분 전", seconds / 60),
            seconds => format!("{}시간 전", seconds / 3600),
        },
        1 => "어제".to_string(),
        days @ 2..7 => format!("{days}일 전"),
        _ => then.format("%Y-%m-%d").to_string(),
    }
}

fn parse_time(timestamp: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(&timestamp.replace('T', " "), "%Y-%m-%d %H:%M:%S%.f").ok()
}

/// The exact time, without the seconds.
pub fn full_time(timestamp: &str) -> String {
    match parse_time(timestamp) {
        Some(time) => time.format("%Y-%m-%d %H:%M").to_string(),
        None => timestamp.to_string(),
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Day {
    Today,
    Yesterday,
    Earlier,
}

pub fn day(timestamp: &str, today: NaiveDate) -> Day {
    match parse_time(timestamp).map(|time| (today - time.date()).num_days()) {
        Some(..=0) => Day::Today,
        Some(1) => Day::Yesterday,
        _ => Day::Earlier,
    }
}

/// `#RGB` or `#RRGGBB`.
pub fn parse_color(text: &str) -> Option<u32> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    match hex.len() {
        6 => Some(value),
        3 => {
            let (r, g, b) = (value >> 8, value >> 4 & 0xf, value & 0xf);
            Some((r << 16 | g << 8 | b) * 0x11)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(item_type: &str, content: &str) -> HistoryItem {
        HistoryItem {
            id: 1,
            content: content.into(),
            r#type: item_type.into(),
            timestamp: String::new(),
            pinned: false,
            pin_order: 0,
            use_count: 0,
            bookmark: false,
            tags: String::new(),
            note: String::new(),
            url_title: String::new(),
            collection_id: None,
            has_image: false,
        }
    }

    #[test]
    fn text_summary_is_one_line_and_bounded() {
        assert_eq!(summarize(&item("TEXT", "  가\n\t나  다 ")), "가 나 다");
        assert_eq!(
            summarize(&item("TEXT", &"한".repeat(500))).chars().count(),
            200
        );
        assert_eq!(summarize(&item("TEXT", " \n ")), "(내용 없음)");
    }

    #[test]
    fn file_summary_names_the_first_file() {
        assert_eq!(summarize(&item("FILE", "C:\\a\\b.txt")), "b.txt");
        assert_eq!(
            summarize(&item("FILE", "C:\\a\\b.txt\nC:\\c.txt\nC:\\d.txt")),
            "b.txt 외 2개"
        );
    }

    #[test]
    fn link_summary_prefers_the_page_title() {
        let mut link = item("LINK", "https://example.com");
        link.url_title = "예제".into();
        assert_eq!(summarize(&link), "예제");
    }

    #[test]
    fn relative_time_steps() {
        let now =
            NaiveDateTime::parse_from_str("2026-12-24 12:00:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let at = |t: &str| relative_time_at(t, now);
        assert_eq!(at("2026-12-24 11:59:30"), "방금");
        assert_eq!(at("2026-12-24 11:30:00"), "30분 전");
        assert_eq!(at("2026-12-24 09:00:00"), "3시간 전");
        assert_eq!(at("2026-12-22 12:00:00"), "2일 전");
        assert_eq!(at("2026-12-01 12:00:00"), "2026-12-01");
        assert_eq!(at("알 수 없음"), "알 수 없음");
    }

    #[test]
    fn relative_time_follows_the_calendar() {
        let now =
            NaiveDateTime::parse_from_str("2026-12-24 00:10:00", "%Y-%m-%d %H:%M:%S").unwrap();
        let at = |t: &str| relative_time_at(t, now);
        assert_eq!(at("2026-12-24 00:05:00"), "5분 전");
        assert_eq!(at("2026-12-23 23:59:00"), "어제");
        assert_eq!(at("2026-12-23 00:00:00"), "어제");
        assert_eq!(at("2026-12-22 23:59:00"), "2일 전");
        assert_eq!(at("2026-12-17 12:00:00"), "2026-12-17");
    }

    #[test]
    fn days_follow_the_calendar_not_24_hours() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
        assert_eq!(day("2026-12-24 00:01:00", today), Day::Today);
        assert_eq!(day("2026-12-23 23:59:00", today), Day::Yesterday);
        assert_eq!(day("2026-12-22 23:59:00", today), Day::Earlier);
        assert_eq!(day("?", today), Day::Earlier);
    }

    #[test]
    fn colors_parse_short_and_long_hex() {
        assert_eq!(parse_color(" #1D3F72 "), Some(0x1d3f72));
        assert_eq!(parse_color("#1af"), Some(0x11aaff));
        assert_eq!(parse_color("#12"), None);
        assert_eq!(parse_color("#+12345"), None);
        assert_eq!(parse_color("rgb(1,2,3)"), None);
    }
}
