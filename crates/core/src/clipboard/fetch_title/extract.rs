//! First-URL extraction (Single Responsibility: find + normalize URLs).

use regex::Regex;

use super::constants::URL_TRAILING_PUNCTUATION;

static RE_FIRST_URL: std::sync::LazyLock<Regex> = std::sync::LazyLock::new(|| {
    Regex::new("https?://[^\\s<>'\"\\]\\)]+").expect("first-url regex must compile")
});

/// Normalize an extracted URL the way the Python implementation does.
pub fn normalize_extracted_url(url: &str) -> String {
    url.trim_end_matches(URL_TRAILING_PUNCTUATION).to_string()
}

/// Extract the first URL embedded in clipboard text, if any.
pub fn extract_first_url(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    RE_FIRST_URL
        .find(text)
        .map(|m| normalize_extracted_url(m.as_str()))
        .filter(|u| !u.is_empty())
}
