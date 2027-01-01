//! Fetch policy constants (Single Responsibility: tunables in one place).

use std::time::Duration;

pub const TITLE_FETCH_MAX_BYTES: usize = 1024 * 1024;
pub const TITLE_FETCH_MAX_THREADS: usize = 4;
pub const TITLE_FETCH_MAX_REDIRECTS: u32 = 5;
pub const TITLE_CACHE_MAX_ENTRIES: usize = 256;
pub const TITLE_CACHE_TTL: Duration = Duration::from_secs(24 * 60 * 60);
pub const URL_TRAILING_PUNCTUATION: &[char] = &['.', ',', '!', '?', ':', ';'];
pub const BLOCKED_TITLE_HOSTS: &[&str] = &[
    "localhost",
    "metadata.google.internal",
    "metadata.google.internal.",
];
pub(crate) const FETCH_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36";
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
pub(crate) const READ_TIMEOUT: Duration = Duration::from_secs(5);
