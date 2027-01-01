//! Writer helpers (Single Responsibility: timestamps + tag merging).

use std::collections::HashSet;

pub(crate) fn current_timestamp() -> String {
    use std::time::SystemTime;
    let now = SystemTime::now();
    let datetime: chrono::DateTime<chrono::Local> = now.into();
    datetime.format("%Y-%m-%d %H:%M:%S").to_string()
}

pub(crate) fn merge_tag_strings(tags_a: &str, tags_b: &str) -> String {
    let mut set = HashSet::new();
    let mut order = Vec::new();

    for t in tags_a.split(',').chain(tags_b.split(',')) {
        let trimmed = t.trim();
        if !trimmed.is_empty() && !set.contains(trimmed) {
            set.insert(trimmed.to_string());
            order.push(trimmed.to_string());
        }
    }
    order.join(", ")
}
