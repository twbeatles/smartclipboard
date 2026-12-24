//! Ordered background writes of notes and settings.
//!
//! The database has one connection, so a write waits for a running import.
//! Values are queued on the UI thread and written elsewhere, latest value
//! last. Other database work flushes the queue first (see `jobs::run`).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use async_channel::Sender;
use gpui_kit::{App, Global};
use smartclipboard_core::app_state::AppState;
use smartclipboard_core::database::Database;
use smartclipboard_core::errors::Result;
use smartclipboard_core::events::AppEvent;

use crate::shell::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Key {
    /// The note of a history item.
    Note(i64),
    Setting(&'static str),
}

#[derive(Default)]
struct Queue {
    pending: Mutex<BTreeMap<Key, String>>,
    writing: Mutex<()>,
}

#[derive(Clone)]
pub struct Saver {
    queue: Arc<Queue>,
    commands: Sender<Command>,
}

impl Global for Saver {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Saver {
    pub fn new(commands: Sender<Command>) -> Self {
        Self {
            queue: Arc::default(),
            commands,
        }
    }

    pub fn get(cx: &App) -> Self {
        cx.global::<Self>().clone()
    }

    /// Queues the value and writes it in the background.
    pub fn save(&self, state: &AppState, key: Key, value: String, cx: &App) {
        self.put(key, value);
        let (saver, db) = (self.clone(), state.db.clone());
        cx.background_executor()
            .spawn(async move {
                let command = match (saver.flush(&db), key) {
                    // A list loaded meanwhile may still show the old note.
                    (Ok(()), Key::Note(id)) => Command::Event(AppEvent::HistoryChanged {
                        id,
                        item_type: String::new(),
                        updated: true,
                    }),
                    (Ok(()), Key::Setting(_)) => return,
                    (Err(_), Key::Note(_)) => Command::Notice(
                        "메모를 저장하지 못했습니다. 잠시 뒤 다시 저장합니다.".into(),
                    ),
                    (Err(_), Key::Setting(_)) => {
                        Command::Notice("설정을 저장하지 못했습니다.".into())
                    }
                };
                let _ = saver.commands.try_send(command);
            })
            .detach();
    }

    fn put(&self, key: Key, value: String) {
        lock(&self.queue.pending).insert(key, value);
    }

    /// A note that the database does not have yet.
    pub fn pending_note(&self, id: i64) -> Option<String> {
        lock(&self.queue.pending).get(&Key::Note(id)).cloned()
    }

    /// Blocks until everything queued before the call is written. What fails
    /// stays queued for the next flush.
    pub fn flush(&self, db: &Database) -> Result<()> {
        let _writing = lock(&self.queue.writing);
        let queued: Vec<_> = lock(&self.queue.pending)
            .iter()
            .map(|(key, value)| (*key, value.clone()))
            .collect();
        let mut result = Ok(());
        for (key, value) in queued {
            let written = match key {
                Key::Note(id) => db.set_note(id, &value),
                Key::Setting(name) => db.set_setting(name, &value),
            };
            if let Err(e) = written {
                tracing::error!("Failed to save {:?}: {:?}", key, e);
                result = Err(e);
                continue;
            }
            let mut pending = lock(&self.queue.pending);
            // Keep a newer value that was queued during the write.
            if pending.get(&key) == Some(&value) {
                pending.remove(&key);
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_value_is_written_and_leaves_the_queue() {
        let path = std::env::temp_dir().join(format!("sc-saver-{}.db", std::process::id()));
        let db = Database::open_read_write(&path).unwrap();
        let (id, _) = db.add_item("글", None, "TEXT").unwrap();
        let saver = Saver::new(async_channel::unbounded().0);
        saver.put(Key::Note(id), "처음".into());
        saver.put(Key::Note(id), "나중".into());
        saver.put(Key::Setting("theme"), "dark".into());
        assert_eq!(saver.pending_note(id).as_deref(), Some("나중"));

        saver.flush(&db).unwrap();

        assert_eq!(saver.pending_note(id), None);
        assert_eq!(db.get_history_detail(id).unwrap().note, "나중");
        assert_eq!(db.get_setting("theme").unwrap().as_deref(), Some("dark"));
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn a_failed_write_stays_queued() {
        let path = std::env::temp_dir().join(format!("sc-saver-ro-{}.db", std::process::id()));
        drop(Database::open_read_write(&path).unwrap());
        let db = Database::open_read_only(&path).unwrap();
        let saver = Saver::new(async_channel::unbounded().0);
        saver.put(Key::Note(1), "글".into());
        assert!(saver.flush(&db).is_err());
        assert_eq!(saver.pending_note(1).as_deref(), Some("글"));
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }
}
