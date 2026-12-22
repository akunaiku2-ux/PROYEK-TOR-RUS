//! Embedded migrations (BAB 6.1).

use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use sha2::{Digest, Sha256};

use crate::{DbError, Result};

/// One embedded migration.
#[derive(Debug, Clone, Copy)]
pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

/// Every migration, in order. Never edit a published entry: add a new version instead.
pub const MIGRATIONS: &[Migration] = &[Migration {
    version: 1,
    name: "initial",
    sql: include_str!("sql/V001__initial.sql"),
}];

/// Creates the ledger table before any migration is checked. Identical to the first statement of
/// `V001__initial.sql`, so the file stays the single source of the schema.
const BOOTSTRAP: &str = "CREATE TABLE IF NOT EXISTS schema_migrations (
    version         INTEGER PRIMARY KEY,
    name            TEXT    NOT NULL,
    checksum_sha256 TEXT    NOT NULL,
    applied_at_ms   INTEGER NOT NULL
) STRICT;";

/// What a migration run did.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MigrationReport {
    /// Versions applied by this call.
    pub applied: Vec<i64>,
    /// Versions that were already present and matched their checksum.
    pub already_applied: Vec<i64>,
}

/// SHA-256 of a migration's SQL, lowercase hex.
pub fn checksum_sha256(sql: &str) -> String {
    hex::encode(Sha256::digest(sql.as_bytes()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// Apply pending migrations atomically. Each applied version is recorded with its checksum.
pub(crate) fn run(conn: &mut Connection) -> Result<MigrationReport> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    tx.execute_batch(BOOTSTRAP)?;
    let mut report = MigrationReport::default();
    for m in MIGRATIONS {
        let expected = checksum_sha256(m.sql);
        let stored: Option<String> = tx
            .query_row(
                "SELECT checksum_sha256 FROM schema_migrations WHERE version = ?1",
                params![m.version],
                |r| r.get(0),
            )
            .optional()?;
        match stored {
            Some(found) if found == expected => report.already_applied.push(m.version),
            Some(_) => return Err(DbError::ChecksumMismatch { version: m.version }),
            None => {
                tx.execute_batch(m.sql)?;
                tx.execute(
                    "INSERT INTO schema_migrations (version, name, checksum_sha256, applied_at_ms)
                     VALUES (?1, ?2, ?3, ?4)",
                    params![m.version, m.name, expected, now_ms()],
                )?;
                report.applied.push(m.version);
            }
        }
    }
    tx.commit()?;
    Ok(report)
}
