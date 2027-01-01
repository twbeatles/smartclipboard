//! Background title fetcher (Single Responsibility: dedup + threads).
//!
//! Cache-first, in-flight URL de-duplication, at most 4 concurrent fetch
//! threads. Holds the DB handle to write back `url_title` with a
//! stale-URL recheck, like the Python manager.

use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};

use crate::database::Database;

use super::cache::TitleCache;
use super::constants::{TITLE_CACHE_MAX_ENTRIES, TITLE_CACHE_TTL, TITLE_FETCH_MAX_THREADS};
use super::http::fetch_http_title;
use super::ssrf::{is_blocked_title_fetch_reason, validate_title_fetch_url};

/// Result broadcast for one completed fetch (possibly shared by several rows).
#[derive(Debug, Clone)]
pub struct TitleEvent {
    pub item_ids: Vec<i64>,
    pub url: String,
    pub title: Option<String>,
    pub message: String,
}

struct FetcherInner {
    db: Arc<Database>,
    cache: Mutex<TitleCache>,
    inflight: Mutex<HashMap<String, Vec<i64>>>,
    running: Mutex<usize>,
    slot_free: Condvar,
}

/// Background title fetcher: cache-first, in-flight URL de-duplication,
/// at most 4 concurrent fetch threads. Holds the DB handle to write back
/// `url_title` with a stale-URL recheck, like the Python manager.
#[derive(Clone)]
pub struct TitleFetcher {
    inner: Arc<FetcherInner>,
}

impl TitleFetcher {
    pub fn new(db: Arc<Database>) -> Self {
        Self {
            inner: Arc::new(FetcherInner {
                db,
                cache: Mutex::new(TitleCache::new(TITLE_CACHE_MAX_ENTRIES, TITLE_CACHE_TTL)),
                inflight: Mutex::new(HashMap::new()),
                running: Mutex::new(0),
                slot_free: Condvar::new(),
            }),
        }
    }

    fn cached_title(&self, url: &str) -> Option<String> {
        self.inner.cache.lock().ok()?.get(url)
    }

    fn store_title(&self, url: &str, title: &str) {
        if let Ok(mut cache) = self.inner.cache.lock() {
            cache.set(url, title);
        }
    }

    fn acquire_slot(&self) {
        if let Ok(mut running) = self.inner.running.lock() {
            while *running >= TITLE_FETCH_MAX_THREADS {
                running = self
                    .inner
                    .slot_free
                    .wait(running)
                    .unwrap_or_else(|e| e.into_inner());
            }
            *running += 1;
        }
    }

    fn release_slot(&self) {
        if let Ok(mut running) = self.inner.running.lock() {
            *running = running.saturating_sub(1);
        }
        self.inner.slot_free.notify_one();
    }

    /// Queue a title fetch for a history row. `on_done` fires once per
    /// completed fetch (possibly covering several rows for one URL).
    pub fn fetch_async<F>(&self, url: &str, item_id: i64, on_done: F)
    where
        F: Fn(TitleEvent) + Send + Sync + 'static,
    {
        let url = url.to_string();
        if let Err(reason) = validate_title_fetch_url(&url) {
            tracing::info!("Title fetch precheck rejected {}: {}", url, reason);
            let message = if is_blocked_title_fetch_reason(&reason) {
                "보안상 로컬/사설 주소의 제목 가져오기는 건너뜁니다.".to_string()
            } else {
                "URL 제목을 가져오기 전에 주소 검증에 실패했습니다.".to_string()
            };
            on_done(TitleEvent {
                item_ids: vec![item_id],
                url,
                title: None,
                message,
            });
            return;
        }
        if let Some(title) = self.cached_title(&url) {
            let updated = self
                .inner
                .db
                .update_url_title_if_current(item_id, &url, &title)
                .unwrap_or(false);
            let message = if updated {
                String::new()
            } else {
                "URL 제목을 저장하지 못했습니다.".to_string()
            };
            on_done(TitleEvent {
                item_ids: vec![item_id],
                url: url.clone(),
                title: Some(title),
                message,
            });
            return;
        }
        {
            let mut inflight = match self.inner.inflight.lock() {
                Ok(g) => g,
                Err(_) => return,
            };
            if let Some(waiters) = inflight.get_mut(&url) {
                waiters.push(item_id);
                return;
            }
            inflight.insert(url.clone(), vec![item_id]);
        }
        let worker = self.clone();
        std::thread::spawn(move || {
            worker.acquire_slot();
            let outcome = fetch_http_title(&url);
            worker.release_slot();
            let waiters = worker
                .inner
                .inflight
                .lock()
                .ok()
                .and_then(|mut g| g.remove(&url))
                .unwrap_or_default();
            let mut updated_any = false;
            if let Some(title) = outcome.title.as_deref() {
                worker.store_title(&url, title);
                for id in &waiters {
                    if worker
                        .inner
                        .db
                        .update_url_title_if_current(*id, &url, title)
                        .unwrap_or(false)
                    {
                        updated_any = true;
                    }
                }
            }
            let message = match (&outcome.title, updated_any) {
                (Some(_), true) => String::new(),
                (Some(_), false) => "URL 제목을 저장하지 못했습니다.".to_string(),
                (None, _) => outcome
                    .error
                    .unwrap_or_else(|| "URL 제목을 가져오지 못했습니다.".to_string()),
            };
            on_done(TitleEvent {
                item_ids: waiters,
                url,
                title: outcome.title,
                message,
            });
        });
    }
}
