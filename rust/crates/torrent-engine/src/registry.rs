//! Serialized registration of torrent ids (BAB 7.2 invariant 2, mitigation for concurrent-add
//! races such as rqbit #711).
//!
//! The critical section only checks and inserts into a map. Network work happens outside it, so
//! the lock is never held across an `await` or a network call.

use std::collections::HashMap;
use std::sync::Mutex;

use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("torrent {0} is already registered under another id")]
    Duplicate(String),
    #[error("registry lock poisoned")]
    Poisoned,
}

/// Maps info-hash hex to the id it was registered under.
#[derive(Debug, Default)]
pub struct Registry {
    by_hash: Mutex<HashMap<String, u64>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Reserve `info_hash` for `id`. Exactly one of N concurrent callers for the same hash wins.
    pub fn register(&self, info_hash: &str, id: u64) -> Result<(), RegistryError> {
        let mut map = self.by_hash.lock().map_err(|_| RegistryError::Poisoned)?;
        if map.contains_key(info_hash) {
            return Err(RegistryError::Duplicate(info_hash.to_owned()));
        }
        map.insert(info_hash.to_owned(), id);
        Ok(())
    }

    /// Release a reservation (used when an add fails after registration).
    pub fn release(&self, info_hash: &str) -> Result<(), RegistryError> {
        let mut map = self.by_hash.lock().map_err(|_| RegistryError::Poisoned)?;
        map.remove(info_hash);
        Ok(())
    }

    pub fn id_for(&self, info_hash: &str) -> Result<Option<u64>, RegistryError> {
        let map = self.by_hash.lock().map_err(|_| RegistryError::Poisoned)?;
        Ok(map.get(info_hash).copied())
    }

    pub fn len(&self) -> usize {
        self.by_hash.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}
