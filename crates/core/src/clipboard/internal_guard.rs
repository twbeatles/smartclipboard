use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long an internal-write mark stays valid.
const GUARD_TTL: Duration = Duration::from_secs(3);
/// How many recent internal writes are remembered. A single slot loses the
/// first echo when two internal writes land before the pipeline reads.
const GUARD_CAPACITY: usize = 8;

#[derive(Debug, Clone)]
struct GuardEntry {
    sequence: u32,
    content_hash: u64,
    expires_at: Instant,
}

pub struct InternalWriteGuard {
    state: Mutex<VecDeque<GuardEntry>>,
}

impl Default for InternalWriteGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl InternalWriteGuard {
    pub fn new() -> Self {
        Self {
            state: Mutex::new(VecDeque::with_capacity(GUARD_CAPACITY)),
        }
    }

    fn hash_content(content: &str) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        hasher.finish()
    }

    fn push(&self, sequence: u32, content_hash: u64) {
        if let Ok(mut lock) = self.state.lock() {
            let now = Instant::now();
            lock.retain(|entry| now <= entry.expires_at);
            if lock.len() >= GUARD_CAPACITY {
                lock.pop_front();
            }
            lock.push_back(GuardEntry {
                sequence,
                content_hash,
                expires_at: now + GUARD_TTL,
            });
        }
    }

    fn matches(&self, sequence: u32, content_hash: u64) -> bool {
        if let Ok(mut lock) = self.state.lock() {
            let now = Instant::now();
            lock.retain(|entry| now <= entry.expires_at);
            if let Some(index) = lock.iter().position(|entry| {
                (entry.sequence != 0 && entry.sequence == sequence)
                    || entry.content_hash == content_hash
            }) {
                lock.remove(index);
                return true;
            }
        }
        false
    }

    /// Mark that the application itself has written text to the clipboard
    pub fn mark_internal(&self, sequence: u32, content: &str) {
        self.push(sequence, Self::hash_content(content));
    }

    /// Returns true if this clipboard update event was caused by the app itself
    pub fn is_internal(&self, sequence: u32, content: &str) -> bool {
        self.matches(sequence, Self::hash_content(content))
    }
}

impl InternalWriteGuard {
    fn hash_bytes(bytes: &[u8]) -> u64 {
        use std::collections::hash_map::DefaultHasher;
        use std::hash::{Hash, Hasher};
        let mut hasher = DefaultHasher::new();
        bytes.hash(&mut hasher);
        hasher.finish()
    }

    /// Mark raw bytes (e.g. an encoded image) as an internal write.
    pub fn mark_internal_bytes(&self, sequence: u32, bytes: &[u8]) {
        self.push(sequence, Self::hash_bytes(bytes));
    }

    /// Returns true if these bytes were written by the app itself.
    pub fn is_internal_bytes(&self, sequence: u32, bytes: &[u8]) -> bool {
        self.matches(sequence, Self::hash_bytes(bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consecutive_internal_writes_are_all_recognized() {
        let guard = InternalWriteGuard::new();
        guard.mark_internal(11, "first");
        guard.mark_internal(12, "second");
        assert!(guard.is_internal(11, "first"));
        assert!(guard.is_internal(12, "second"));
        assert!(!guard.is_internal(13, "third"));
    }

    #[test]
    fn sequence_match_survives_content_rewrite() {
        let guard = InternalWriteGuard::new();
        guard.mark_internal(77, "stored-content");
        // The pipeline normalizes FILE content (missing paths filtered), so
        // only the sequence number matches: still an internal echo.
        assert!(guard.is_internal(77, "different-content"));
    }

    #[test]
    fn image_bytes_do_not_consume_text_marks() {
        let guard = InternalWriteGuard::new();
        guard.mark_internal(21, "hello");
        guard.mark_internal_bytes(22, &[1, 2, 3]);
        assert!(guard.is_internal(21, "hello"));
        assert!(guard.is_internal_bytes(22, &[1, 2, 3]));
    }
}
