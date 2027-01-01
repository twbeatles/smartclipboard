//! Remote page-title fetch for captured links (G-4).
//!
//! Mirrors `legacy/python/smartclipboard_core/automation/fetch_title.py`,
//! `network_guard.py` and the title-cache portion of `manager.py`:
//! first-URL extraction, SSRF preflight (scheme/host/DNS scoping) before
//! every request including redirects, manual redirect chain (max 5),
//! HTML-only capped streaming reads (1 MiB), 256-entry/24h title cache,
//! in-flight URL de-duplication and at most 4 concurrent fetch threads.
//!
//! Split by responsibility (SOLID/SRP): `constants` owns tunables,
//! `extract` finds URLs, `ssrf` guards requests, `http` fetches,
//! `html` parses titles, `cache` stores them, `fetcher` orchestrates.
//! Re-exported here so `crate::clipboard::fetch_title::{...}`
//! keeps working with no caller changes.

mod cache;
mod constants;
mod extract;
mod fetcher;
mod html;
mod http;
mod ssrf;

pub use cache::TitleCache;
pub use constants::{
    BLOCKED_TITLE_HOSTS, TITLE_CACHE_MAX_ENTRIES, TITLE_CACHE_TTL, TITLE_FETCH_MAX_BYTES,
    TITLE_FETCH_MAX_REDIRECTS, TITLE_FETCH_MAX_THREADS, URL_TRAILING_PUNCTUATION,
};
pub use extract::{extract_first_url, normalize_extracted_url};
pub use fetcher::{TitleEvent, TitleFetcher};
pub use html::extract_html_title;
pub use http::{fetch_http_title, fetch_http_title_validated, fetch_title_for_url, FetchOutcome};
pub use ssrf::{is_blocked_title_fetch_reason, resolve_redirect, validate_title_fetch_url};
