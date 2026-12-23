//! SQLite ledger (Master Prompt BAB 6).
//!
//! * One connection behind a `Mutex`: a single writer, no shared-cache surprises.
//! * Migrations are embedded SQL, applied inside `BEGIN IMMEDIATE`, each recorded with a SHA-256
//!   checksum in `schema_migrations`. A changed checksum is an error, never a silent re-apply.
//! * Refuses to run on SQLite older than 3.54.1 (RUSTSEC-2026-0459).

pub mod catalog;
pub mod downloads;
mod migrate;
pub mod repo;
pub mod rss;
pub mod settings;

use std::path::Path;
use std::sync::Mutex;

use rusqlite::Connection;

pub use migrate::{MIGRATIONS, Migration, MigrationReport, checksum_sha256};

/// Minimum SQLite library version (as an integer, `3.54.1` -> `3054001`).
pub const MIN_SQLITE_VERSION_NUMBER: i32 = 3_054_001;

/// Version string of the linked SQLite library, for diagnostics.
pub fn linked_sqlite_version() -> &'static str {
    rusqlite::version()
}

/// Whether the linked SQLite meets [`MIN_SQLITE_VERSION_NUMBER`] (RUSTSEC-2026-0459).
pub fn linked_sqlite_ok() -> bool {
    rusqlite::version_number() >= MIN_SQLITE_VERSION_NUMBER
}

#[derive(Debug, thiserror::Error)]
pub enum DbError {
    #[error("sqlite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("migration {version} was modified after it was applied (checksum mismatch)")]
    ChecksumMismatch { version: i64 },
    #[error("bundled SQLite {found} is older than 3.54.1 (RUSTSEC-2026-0459)")]
    SqliteTooOld { found: String },
    #[error("database lock is poisoned")]
    Poisoned,
    #[error("row not found")]
    NotFound,
    #[error("invalid stored value: {0}")]
    InvalidValue(String),
}

pub type Result<T> = std::result::Result<T, DbError>;

/// The ledger. All access goes through [`Db::with_conn`].
#[derive(Debug)]
pub struct Db {
    conn: Mutex<Connection>,
}

impl Db {
    /// Open (or create) a database file, apply the pragmas and run the migrations.
    pub fn open(path: &Path) -> Result<Self> {
        Self::init(Connection::open(path)?)
    }

    /// An in-memory database with the same schema. Used by tests and by ephemeral sessions.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        let found = rusqlite::version_number();
        if found < MIN_SQLITE_VERSION_NUMBER {
            return Err(DbError::SqliteTooOld {
                found: rusqlite::version().to_owned(),
            });
        }
        // journal_mode and secure_delete are set before any transaction (WAL cannot change inside one).
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "busy_timeout", 5000)?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.pragma_update(None, "secure_delete", "ON")?;
        let db = Db {
            conn: Mutex::new(conn),
        };
        db.migrate()?;
        Ok(db)
    }

    /// Run `f` with the connection. The closure must not block for long (it holds the lock).
    pub fn with_conn<T>(&self, f: impl FnOnce(&mut Connection) -> Result<T>) -> Result<T> {
        let mut guard = self.conn.lock().map_err(|_| DbError::Poisoned)?;
        f(&mut guard)
    }

    /// Apply all pending migrations.
    pub fn migrate(&self) -> Result<MigrationReport> {
        self.with_conn(migrate::run)
    }

    /// The linked SQLite version string, e.g. `3.54.1`.
    pub fn sqlite_version(&self) -> &'static str {
        rusqlite::version()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linked_sqlite_is_at_least_3_54_1() {
        let db = Db::open_in_memory().expect("open");
        assert!(rusqlite::version_number() >= MIN_SQLITE_VERSION_NUMBER);
        assert!(!db.sqlite_version().is_empty());
    }
}
