//! Bounded LRU title cache (Single Responsibility: 256-entry/24h store).

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

/// Bounded LRU title cache with TTL, mirroring the Python OrderedDict cache
/// (256 entries / 24h TTL).
pub struct TitleCache {
    max_entries: usize,
    ttl: Duration,
    map: HashMap<String, (String, Instant)>,
    order: VecDeque<String>,
}

impl TitleCache {
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            max_entries,
            ttl,
            map: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    fn evict_expired_locked(&mut self, now: Instant) {
        let ttl = self.ttl;
        self.map.retain(|_, (_, at)| now.duration_since(*at) <= ttl);
        let map = &self.map;
        self.order.retain(|k| map.contains_key(k));
    }

    pub fn get(&mut self, url: &str) -> Option<String> {
        let now = Instant::now();
        self.evict_expired_locked(now);
        let entry = self.map.get(url)?;
        let (title, _) = entry.clone();
        self.order.retain(|k| k != url);
        self.order.push_back(url.to_string());
        Some(title)
    }

    pub fn set(&mut self, url: &str, title: &str) {
        let now = Instant::now();
        self.evict_expired_locked(now);
        self.map.insert(url.to_string(), (title.to_string(), now));
        self.order.retain(|k| k != url);
        self.order.push_back(url.to_string());
        while self.map.len() > self.max_entries.max(1) {
            if let Some(old) = self.order.pop_front() {
                self.map.remove(&old);
            } else {
                break;
            }
        }
    }

    #[cfg(test)]
    #[cfg(test)]
    #[allow(clippy::len_without_is_empty)]
    pub fn len(&self) -> usize {
        self.map.len()
    }
}
