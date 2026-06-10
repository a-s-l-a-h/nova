// =============================================================================
// nova_bus_core/src/zone/zone_registry.rs
// =============================================================================
// ZoneRegistry — an in-process HashMap of zone name → ZoneInfo.
//
// Used by:
//   - nova_bus_manager: stores all known zones and their state.
//   - nova_bus_client:  stores the subset of zones this process has opened.
//
// Thread safety: wrapped in `parking_lot::RwLock` internally.
// API is synchronous (no async) to keep the manager event loop simple.
// =============================================================================

use std::collections::HashMap;

use parking_lot::RwLock;

use crate::types::ZoneName;
use crate::zone::zone_info::ZoneInfo;

/// Thread-safe registry of ZoneInfo entries.
///
/// `RwLock` allows multiple concurrent readers (common in the manager's
/// metrics and health paths) while serialising writes (rare: zone
/// creation/destruction).
pub struct ZoneRegistry {
    inner: RwLock<HashMap<String, ZoneInfo>>,
}

impl ZoneRegistry {
    /// Create an empty registry.
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(HashMap::new()),
        }
    }

    /// Insert or replace a zone entry.
    pub fn insert(&self, info: ZoneInfo) {
        let key = info.name.as_str().to_owned();
        self.inner.write().insert(key, info);
    }

    /// Remove a zone entry.  Returns the removed entry or `None` if absent.
    pub fn remove(&self, zone: &str) -> Option<ZoneInfo> {
        self.inner.write().remove(zone)
    }

    /// Look up a zone by name (read-only borrow resolved immediately).
    ///
    /// Returns a clone of the `ZoneInfo` so the caller does not hold the lock.
    pub fn get(&self, zone: &str) -> Option<ZoneInfo> {
        self.inner.read().get(zone).cloned()
    }

    /// Returns `true` if the zone is registered.
    pub fn contains(&self, zone: &str) -> bool {
        self.inner.read().contains_key(zone)
    }

    /// Apply `f` to the entry for `zone` while holding the write lock.
    ///
    /// Use this to make atomic updates to a single field (e.g. `last_write_ns`).
    /// Returns `true` if the zone was found and the closure ran.
    pub fn update<F>(&self, zone: &str, f: F) -> bool
    where
        F: FnOnce(&mut ZoneInfo),
    {
        let mut guard = self.inner.write();
        if let Some(info) = guard.get_mut(zone) {
            f(info);
            true
        } else {
            false
        }
    }

    /// Collect a snapshot of all zone names.
    pub fn zone_names(&self) -> Vec<ZoneName> {
        self.inner
            .read()
            .values()
            .map(|i| i.name.clone())
            .collect()
    }

    /// Collect a full snapshot of all ZoneInfo entries.
    pub fn all_zones(&self) -> Vec<ZoneInfo> {
        self.inner.read().values().cloned().collect()
    }

    /// Returns the number of registered zones.
    pub fn len(&self) -> usize {
        self.inner.read().len()
    }

    /// Returns `true` if no zones are registered.
    pub fn is_empty(&self) -> bool {
        self.inner.read().is_empty()
    }
}

impl Default for ZoneRegistry {
    fn default() -> Self {
        Self::new()
    }
}