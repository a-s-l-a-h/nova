// =============================================================================
// nova_bus_core/src/permission/permission_cache.rs
// =============================================================================
// PermissionCache — per-process in-memory cache of zone → Permission entries.
//
// WHY a cache?
//   Every read/write call checks permission.  If we looked up permission from
//   a shared map on every call, we'd need a lock on every IPC operation —
//   defeating the point of zero-overhead IPC.
//
//   Instead:
//     - At process start, supervisor sends all permissions via stdio.
//     - The cache is populated from those messages.
//     - At runtime, supervisor sends `PERMISSION_UPDATE` via stdio.
//     - The background thread in ProcessState (client layer) applies updates.
//     - Permission check in write/read path: one RwLock::read() → HashMap lookup.
//       This is nanoseconds under no contention.
//
// The cache itself does NOT communicate with the supervisor.
// The client layer owns the stdio thread that calls `update()`.
// =============================================================================

use std::collections::HashMap;

use parking_lot::RwLock;

use crate::types::Permission;

/// Per-process cache of (zone_name → Permission).
///
/// `RwLock` is used so many concurrent reads are possible with zero contention
/// (write path and read path of different zones don't block each other).
pub struct PermissionCache {
    map: RwLock<HashMap<String, Permission>>,
}

impl PermissionCache {
    /// Create an empty cache.
    pub fn new() -> Self {
        Self {
            map: RwLock::new(HashMap::new()),
        }
    }

    /// Look up the permission for `zone`.
    ///
    /// Returns `Permission::Deny` if the zone is not in the cache.
    /// This is the safe default — deny unless explicitly granted.
    #[inline]
    pub fn get(&self, zone: &str) -> Permission {
        self.map
            .read()
            .get(zone)
            .copied()
            .unwrap_or(Permission::Deny)
    }

    /// Insert or overwrite a single zone's permission.
    ///
    /// Called by the background stdio-reader thread when a `PERMISSION` or
    /// `PERMISSION_UPDATE` message arrives from the supervisor.
    pub fn update(&self, zone: impl Into<String>, permission: Permission) {
        self.map.write().insert(zone.into(), permission);
    }

    /// Populate the cache from an iterator of (zone, permission) pairs.
    ///
    /// Used at startup to load all permissions sent by the supervisor before
    /// the `READY` message arrives.
    pub fn load_all(&self, entries: impl IntoIterator<Item = (String, Permission)>) {
        let mut guard = self.map.write();
        for (zone, perm) in entries {
            guard.insert(zone, perm);
        }
    }

    /// Remove a zone from the cache (e.g., after `ZONE_EXPIRED`).
    pub fn remove(&self, zone: &str) {
        self.map.write().remove(zone);
    }

    /// Returns a snapshot of all current (zone, permission) entries.
    /// Used for diagnostics and the `is_receiving_fake_data` API.
    pub fn snapshot(&self) -> Vec<(String, Permission)> {
        self.map
            .read()
            .iter()
            .map(|(k, v)| (k.clone(), *v))
            .collect()
    }
}

impl Default for PermissionCache {
    fn default() -> Self {
        Self::new()
    }
}