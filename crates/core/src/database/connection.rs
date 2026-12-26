use rusqlite::{Connection, OpenFlags};
use rusqlite::{Transaction, TransactionBehavior};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::errors::{AppError, Result};

pub struct Database {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Database {
    /// Open SQLite database in read-only mode for safe backward compatibility (Milestone C)
    pub fn open_read_only<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref().to_path_buf();
        if !p.exists() {
            return Err(AppError::NotFound(format!(
                "Database file not found: {:?}",
                p
            )));
        }

        let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
            | OpenFlags::SQLITE_OPEN_URI
            | OpenFlags::SQLITE_OPEN_NO_MUTEX;

        let conn = Connection::open_with_flags(&p, flags)?;
        let _ = conn.query_row("PRAGMA synchronous=NORMAL", [], |_| Ok(()));

        Ok(Self {
            conn: Mutex::new(conn),
            path: p,
        })
    }

    /// Open in read-write mode (with existing WAL configuration) and ensure schema exists
    pub fn open_read_write<P: AsRef<Path>>(path: P) -> Result<Self> {
        let p = path.as_ref().to_path_buf();
        let conn = Connection::open(&p)?;
        let _ = conn.query_row("PRAGMA journal_mode=WAL", [], |_| Ok(()));
        let _ = conn.query_row("PRAGMA synchronous=NORMAL", [], |_| Ok(()));

        let db = Self {
            conn: Mutex::new(conn),
            path: p,
        };
        db.init_schema()?;
        db.migrate_schema()?;
        Ok(db)
    }

    /// Databases created by versions up to 10.9 have index triggers that use
    /// the FTS5 'delete' command, which only external-content tables accept:
    /// every update or delete of a history row failed. Dropped here so that
    /// `init_schema` creates the working ones.
    fn drop_broken_triggers(conn: &Connection) -> Result<()> {
        for name in ["history_ad", "history_au"] {
            let broken: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'trigger' \
                 AND name = ?1 AND sql LIKE '%''delete''%')",
                [name],
                |row| row.get(0),
            )?;
            if broken {
                conn.execute_batch(&format!("DROP TRIGGER {name}"))?;
            }
        }
        Ok(())
    }

    /// Legacy parity indexes (snippet shortcut uniqueness, history query
    /// plans). Best-effort: a database that already holds conflicting
    /// duplicates (possible on early native builds) keeps opening, and the
    /// app-level checks stop new ones.
    fn ensure_parity_indexes(conn: &Connection) {
        for sql in [
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_snippets_shortcut_unique \
             ON snippets(shortcut) WHERE shortcut IS NOT NULL AND shortcut != ''",
            "CREATE UNIQUE INDEX IF NOT EXISTS idx_collections_name_unique \
             ON collections(name)",
            "CREATE INDEX IF NOT EXISTS idx_history_timestamp ON history(timestamp)",
            "CREATE INDEX IF NOT EXISTS idx_history_type ON history(type)",
            "CREATE INDEX IF NOT EXISTS idx_history_bookmark ON history(bookmark)",
            "CREATE INDEX IF NOT EXISTS idx_history_pinned ON history(pinned)",
            "CREATE INDEX IF NOT EXISTS idx_history_file_signature ON history(file_signature)",
        ] {
            if let Err(e) = conn.execute_batch(sql) {
                tracing::warn!("Parity index skipped (open continues): {}", e);
            }
        }
    }

    pub fn init_schema(&self) -> Result<()> {
        self.with_conn(|conn| {
            Self::drop_broken_triggers(conn)?;
            Self::ensure_parity_indexes(conn);
            conn.execute_batch(
                "CREATE TABLE IF NOT EXISTS history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    content TEXT,
                    image_data BLOB,
                    type TEXT,
                    timestamp TEXT,
                    tags TEXT,
                    note TEXT,
                    bookmark INTEGER DEFAULT 0,
                    collection_id INTEGER,
                    pinned INTEGER DEFAULT 0,
                    pin_order INTEGER DEFAULT 0,
                    use_count INTEGER DEFAULT 0,
                    file_path TEXT DEFAULT '',
                    file_signature TEXT DEFAULT '',
                    url_title TEXT DEFAULT '',
                    expires_at TEXT DEFAULT NULL
                );

                CREATE TABLE IF NOT EXISTS collections (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT UNIQUE NOT NULL,
                    icon TEXT,
                    color TEXT,
                    created_at TEXT
                );

                CREATE TABLE IF NOT EXISTS snippets (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    content TEXT NOT NULL,
                    shortcut TEXT,
                    category TEXT DEFAULT '일반',
                    created_at TEXT
                );

                CREATE TABLE IF NOT EXISTS copy_rules (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL,
                    pattern TEXT NOT NULL,
                    action TEXT NOT NULL,
                    replacement TEXT,
                    enabled INTEGER DEFAULT 1,
                    priority INTEGER DEFAULT 0
                );

                CREATE TABLE IF NOT EXISTS deleted_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    original_id INTEGER,
                    content TEXT,
                    image_data BLOB,
                    type TEXT,
                    original_timestamp TEXT,
                    tags TEXT,
                    note TEXT,
                    bookmark INTEGER DEFAULT 0,
                    collection_id INTEGER,
                    pinned INTEGER DEFAULT 0,
                    pin_order INTEGER DEFAULT 0,
                    use_count INTEGER DEFAULT 0,
                    url_title TEXT,
                    deleted_at TEXT,
                    expires_at TEXT,
                    file_path TEXT DEFAULT '',
                    file_signature TEXT DEFAULT ''
                );

                CREATE TABLE IF NOT EXISTS secure_vault (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    encrypted_content BLOB NOT NULL,
                    label TEXT,
                    created_at TEXT
                );

                CREATE TABLE IF NOT EXISTS settings (
                    key TEXT PRIMARY KEY,
                    value TEXT
                );

                CREATE VIRTUAL TABLE IF NOT EXISTS history_fts USING fts5(
                    content, tags, note, url_title,
                    tokenize = 'unicode61'
                );

                CREATE TRIGGER IF NOT EXISTS history_ai AFTER INSERT ON history BEGIN
                    INSERT INTO history_fts(rowid, content, tags, note, url_title)
                    VALUES (new.id, COALESCE(new.content, ''), COALESCE(new.tags, ''),
                            COALESCE(new.note, ''), COALESCE(new.url_title, ''));
                END;

                CREATE TRIGGER IF NOT EXISTS history_ad AFTER DELETE ON history BEGIN
                    DELETE FROM history_fts WHERE rowid = old.id;
                END;

                CREATE TRIGGER IF NOT EXISTS history_au
                AFTER UPDATE OF content, tags, note, url_title ON history BEGIN
                    DELETE FROM history_fts WHERE rowid = old.id;
                    INSERT INTO history_fts(rowid, content, tags, note, url_title)
                    VALUES (new.id, COALESCE(new.content, ''), COALESCE(new.tags, ''),
                            COALESCE(new.note, ''), COALESCE(new.url_title, ''));
                END;",
            )?;
            Ok(())
        })
    }

    /// Current schema revision for PRAGMA user_version tracking.
    pub const SCHEMA_VERSION: i64 = 2;

    fn table_columns(conn: &Connection, table: &str) -> Result<std::collections::HashSet<String>> {
        let mut stmt = conn.prepare(&format!("PRAGMA table_info({})", table))?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(1))?;
        let mut cols = std::collections::HashSet::new();
        for r in rows {
            cols.insert(r?);
        }
        Ok(cols)
    }

    fn ensure_columns(conn: &Connection, table: &str, columns: &[(&str, &str)]) -> Result<()> {
        let existing = Self::table_columns(conn, table)?;
        for (name, ddl) in columns {
            if !existing.contains(*name) {
                conn.execute(&format!("ALTER TABLE {} ADD COLUMN {}", table, ddl), [])?;
            }
        }
        Ok(())
    }

    /// Bring an older database file up to the current schema.
    /// Fresh files already match; legacy files gain missing columns so that
    /// reader/writer queries never fail with "no such column".
    pub fn migrate_schema(&self) -> Result<()> {
        self.with_conn(|conn| {
            let version: i64 = conn
                .query_row("PRAGMA user_version", [], |row| row.get(0))
                .unwrap_or(0);

            Self::ensure_columns(
                conn,
                "history",
                &[
                    ("content", "content TEXT"),
                    ("image_data", "image_data BLOB"),
                    ("type", "type TEXT"),
                    ("timestamp", "timestamp TEXT"),
                    ("tags", "tags TEXT"),
                    ("note", "note TEXT"),
                    ("bookmark", "bookmark INTEGER DEFAULT 0"),
                    ("collection_id", "collection_id INTEGER"),
                    ("pinned", "pinned INTEGER DEFAULT 0"),
                    ("pin_order", "pin_order INTEGER DEFAULT 0"),
                    ("use_count", "use_count INTEGER DEFAULT 0"),
                    ("file_path", "file_path TEXT DEFAULT ''"),
                    ("file_signature", "file_signature TEXT DEFAULT ''"),
                    ("url_title", "url_title TEXT DEFAULT ''"),
                    ("expires_at", "expires_at TEXT DEFAULT NULL"),
                ],
            )?;

            Self::ensure_columns(
                conn,
                "deleted_history",
                &[
                    ("original_id", "original_id INTEGER"),
                    ("content", "content TEXT"),
                    ("image_data", "image_data BLOB"),
                    ("type", "type TEXT"),
                    ("original_timestamp", "original_timestamp TEXT"),
                    ("tags", "tags TEXT"),
                    ("note", "note TEXT"),
                    ("bookmark", "bookmark INTEGER DEFAULT 0"),
                    ("collection_id", "collection_id INTEGER"),
                    ("pinned", "pinned INTEGER DEFAULT 0"),
                    ("pin_order", "pin_order INTEGER DEFAULT 0"),
                    ("use_count", "use_count INTEGER DEFAULT 0"),
                    ("url_title", "url_title TEXT"),
                    ("deleted_at", "deleted_at TEXT"),
                    ("expires_at", "expires_at TEXT"),
                    ("file_path", "file_path TEXT DEFAULT ''"),
                    ("file_signature", "file_signature TEXT DEFAULT ''"),
                ],
            )?;

            Self::ensure_parity_indexes(conn);

            if version < Self::SCHEMA_VERSION {
                conn.execute(
                    &format!("PRAGMA user_version = {}", Self::SCHEMA_VERSION),
                    [],
                )?;
            }
            Ok(())
        })
    }

    pub fn with_conn<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&Connection) -> Result<R>,
    {
        let conn = self
            .conn
            .lock()
            .map_err(|e| AppError::Internal(format!("Mutex poisoned: {}", e)))?;
        f(&conn)
    }

    /// Runs several writes as one transaction. `IMMEDIATE` takes the write lock
    /// up front, so a locked database is waited for: a connection that already
    /// has a read open gets "database is locked" at once instead.
    pub fn with_write<F, R>(&self, f: F) -> Result<R>
    where
        F: FnOnce(&Connection) -> Result<R>,
    {
        self.with_conn(|conn| {
            // Rolls back when dropped without a commit.
            let tx = Transaction::new_unchecked(conn, TransactionBehavior::Immediate)?;
            let result = f(&tx)?;
            tx.commit()?;
            Ok(result)
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}
