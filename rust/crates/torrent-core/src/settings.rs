//! Typed settings (BAB 13.3). Every key the app may store is listed here with its type and
//! range. Unknown keys and bad values are rejected before anything is written.

use serde_json::Value;
use torrent_db::Db;

use crate::events::CoreEvent;
use crate::{TorrentCoreError, TorrentEngine, db_err, locked, now_ms};

/// Largest settings file accepted by [`TorrentEngine::import_settings`] (64 KiB).
const MAX_SETTINGS_JSON_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Bool,
    Int { min: i64, max: i64 },
    Choice(&'static [&'static str]),
}

/// Every key the facade accepts. Defaults are seeded by migration V001.
const SPECS: &[(&str, Kind)] = &[
    (
        "stream_cache_quota_bytes",
        Kind::Int {
            min: 0,
            max: i64::MAX,
        },
    ),
    (
        "default_run_mode",
        Kind::Choice(&["download", "stream_only", "notify_only"]),
    ),
    (
        "global_max_dl_bps",
        Kind::Int {
            min: 0,
            max: i64::MAX,
        },
    ),
    (
        "global_max_ul_bps",
        Kind::Int {
            min: 0,
            max: i64::MAX,
        },
    ),
    ("no_seed_default", Kind::Bool),
    ("wifi_only", Kind::Bool),
    ("enable_dht", Kind::Bool),
    ("enable_pex", Kind::Bool),
    ("enable_lsd", Kind::Bool),
    ("enable_upnp", Kind::Bool),
    ("enable_utp", Kind::Bool),
    ("mse_mode", Kind::Choice(&["enabled", "disabled", "forced"])),
    (
        "listen_port",
        Kind::Int {
            min: 0,
            max: 65_535,
        },
    ),
    ("sequential_default", Kind::Bool),
    ("privacy_mask_peer_ips_in_logs", Kind::Bool),
    ("max_concurrent_torrents", Kind::Int { min: 1, max: 32 }),
    ("webseed_enabled", Kind::Bool),
];

fn kind_of(key: &str) -> Option<Kind> {
    SPECS.iter().find(|(k, _)| *k == key).map(|(_, kind)| *kind)
}

/// Checks a value against its key and returns the JSON text to store.
fn validate(key: &str, value: &Value) -> Result<String, TorrentCoreError> {
    let kind = kind_of(key)
        .ok_or_else(|| TorrentCoreError::InvalidInput(format!("unknown setting {key}")))?;
    let ok = match kind {
        Kind::Bool => value.is_boolean(),
        Kind::Int { min, max } => value.as_i64().is_some_and(|v| (min..=max).contains(&v)),
        Kind::Choice(options) => value.as_str().is_some_and(|v| options.contains(&v)),
    };
    if !ok {
        return Err(TorrentCoreError::InvalidInput(format!(
            "value for {key} is not allowed"
        )));
    }
    serde_json::to_string(value).map_err(|_| TorrentCoreError::Internal)
}

/// Reads one seeded setting. A missing row means the ledger is damaged, so it is `Internal`.
fn read_setting(db: &Db, key: &str) -> Result<Value, TorrentCoreError> {
    let raw = torrent_db::settings::get_setting_json(db, key)
        .map_err(db_err)?
        .ok_or(TorrentCoreError::Internal)?;
    serde_json::from_str(&raw).map_err(|_| TorrentCoreError::Internal)
}

pub(crate) fn bool_setting(db: &Db, key: &str) -> Result<bool, TorrentCoreError> {
    read_setting(db, key)?
        .as_bool()
        .ok_or(TorrentCoreError::Internal)
}

pub(crate) fn int_setting(db: &Db, key: &str) -> Result<i64, TorrentCoreError> {
    read_setting(db, key)?
        .as_i64()
        .ok_or(TorrentCoreError::Internal)
}

fn text_setting(db: &Db, key: &str) -> Result<String, TorrentCoreError> {
    read_setting(db, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or(TorrentCoreError::Internal)
}

/// The MSE/PE policy from `mse_mode`.
pub(crate) fn mse_mode(db: &Db) -> Result<torrent_engine::policy::MseMode, TorrentCoreError> {
    use torrent_engine::policy::MseMode;
    match text_setting(db, "mse_mode")?.as_str() {
        "disabled" => Ok(MseMode::Disabled),
        "forced" => Ok(MseMode::Forced),
        "enabled" => Ok(MseMode::Enabled),
        _ => Err(TorrentCoreError::Internal),
    }
}

impl TorrentEngine {
    /// Current value of a known setting. Unknown keys are `NotFound`.
    pub fn get_setting(&self, key: &str) -> Result<Value, TorrentCoreError> {
        if kind_of(key).is_none() {
            return Err(TorrentCoreError::NotFound);
        }
        read_setting(&self.db, key)
    }

    /// Stores one setting after checking its type and range. Effects that can apply now (log
    /// masking, the MSE policy, global limits) apply at once.
    pub fn set_setting(&self, key: &str, value: Value) -> Result<(), TorrentCoreError> {
        let json = validate(key, &value)?;
        torrent_db::settings::set_settings_json(&self.db, &[(key.to_owned(), json)], now_ms())
            .map_err(db_err)?;
        self.after_setting_change(key)?;
        self.emit(CoreEvent::SettingChanged {
            key: key.to_owned(),
        });
        Ok(())
    }

    /// Current value of a known setting as JSON text, for the platform layer.
    pub fn get_setting_json(&self, key: &str) -> Result<String, TorrentCoreError> {
        let value = self.get_setting(key)?;
        serde_json::to_string(&value).map_err(|_| TorrentCoreError::Internal)
    }

    /// Stores a setting from JSON text. The text is checked the same way as [`Self::set_setting`].
    pub fn set_setting_json(&self, key: &str, json: &str) -> Result<(), TorrentCoreError> {
        if json.len() > MAX_SETTINGS_JSON_BYTES {
            return Err(TorrentCoreError::InvalidInput(
                "setting value too large".to_owned(),
            ));
        }
        let value: Value = serde_json::from_str(json)
            .map_err(|_| TorrentCoreError::InvalidInput("setting value is not JSON".to_owned()))?;
        self.set_setting(key, value)
    }

    /// Every known setting with its value, sorted by key.
    pub fn list_settings(&self) -> Result<Vec<(String, Value)>, TorrentCoreError> {
        let rows = torrent_db::settings::list_settings_json(&self.db).map_err(db_err)?;
        rows.into_iter()
            .filter(|(key, _)| kind_of(key).is_some())
            .map(|(key, raw)| {
                let value = serde_json::from_str(&raw).map_err(|_| TorrentCoreError::Internal)?;
                Ok((key, value))
            })
            .collect()
    }

    /// Every known setting as one JSON object, for backup.
    pub fn export_settings(&self) -> Result<String, TorrentCoreError> {
        let map: serde_json::Map<String, Value> = self.list_settings()?.into_iter().collect();
        serde_json::to_string_pretty(&Value::Object(map)).map_err(|_| TorrentCoreError::Internal)
    }

    /// Restores settings from a JSON object made by [`Self::export_settings`]. Every entry is
    /// checked first, and the write is all or nothing. Returns how many keys were stored.
    pub fn import_settings(&self, json: &str) -> Result<usize, TorrentCoreError> {
        self.store_settings_object(json, "settings file")
    }

    /// Applies a partial patch: a JSON object with only the keys to change (BAB 13.3). Every
    /// key is checked like [`Self::set_setting`], and the write is all or nothing. Returns how
    /// many keys were stored. Unknown keys are refused.
    pub fn update_settings(&self, patch: &str) -> Result<usize, TorrentCoreError> {
        self.store_settings_object(patch, "settings patch")
    }

    /// Checks every key of a JSON object, then stores them together. `what` names the input in
    /// the error messages.
    fn store_settings_object(&self, json: &str, what: &str) -> Result<usize, TorrentCoreError> {
        if json.len() > MAX_SETTINGS_JSON_BYTES {
            return Err(TorrentCoreError::InvalidInput(format!("{what} too large")));
        }
        let value: Value = serde_json::from_str(json)
            .map_err(|_| TorrentCoreError::InvalidInput(format!("{what} is not JSON")))?;
        let Value::Object(map) = value else {
            return Err(TorrentCoreError::InvalidInput(format!(
                "{what} must be a JSON object"
            )));
        };
        let mut entries = Vec::with_capacity(map.len());
        for (key, value) in &map {
            entries.push((key.clone(), validate(key, value)?));
        }
        torrent_db::settings::set_settings_json(&self.db, &entries, now_ms()).map_err(db_err)?;
        for (key, _) in &entries {
            self.after_setting_change(key)?;
            self.emit(CoreEvent::SettingChanged { key: key.clone() });
        }
        Ok(entries.len())
    }

    /// Applies a changed setting to whatever already runs.
    fn after_setting_change(&self, key: &str) -> Result<(), TorrentCoreError> {
        match key {
            "privacy_mask_peer_ips_in_logs" => {
                let on = bool_setting(&self.db, key)?;
                locked(&self.logs)?.set_mask_peer_ips(on);
            }
            "mse_mode" => {
                let mode = mse_mode(&self.db)?;
                if let Some(session) = locked(&self.session)?.clone() {
                    session.set_mse(mode);
                }
            }
            "global_max_dl_bps" | "global_max_ul_bps" => self.reapply_download_limits()?,
            _ => {}
        }
        Ok(())
    }
}
