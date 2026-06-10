// =============================================================================
// nova_bus_core/src/config/permission_config.rs
// =============================================================================
// PermissionMap — the per-process zone permission table from config JSON.
//
// In the config JSON this looks like:
//
//   "permissions": {
//     "process_a": { "camera_frames": "read_write", "sensor_data": "read_only" },
//     "default":   { "camera_frames": "fake_data" }
//   }
//
// `PermissionMap` is a thin newtype around HashMap so we can add methods
// without polluting the HashMap namespace.
// =============================================================================

use std::collections::HashMap;
use serde::{Deserialize, Serialize};

use crate::types::Permission;

/// Permission table for a single process: maps zone name → Permission.
///
/// Loaded from config and stored in the manager.
/// Updated at runtime via the `PERMISSION_UPDATE` stdio message.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PermissionMap(pub HashMap<String, Permission>);

impl PermissionMap {
    /// Look up the permission for `zone`.
    ///
    /// Returns `None` if the zone is not listed, meaning the caller should
    /// fall back to the `"default"` process entry, then to `Permission::Deny`.
    pub fn get(&self, zone: &str) -> Option<Permission> {
        self.0.get(zone).copied()
    }

    /// Insert or overwrite a zone's permission (used by runtime updates).
    pub fn set(&mut self, zone: impl Into<String>, permission: Permission) {
        self.0.insert(zone.into(), permission);
    }

    /// Iterate over all (zone, permission) pairs.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Permission)> {
        self.0.iter()
    }
}

/// Resolve the effective permission for `process` on `zone` given the full
/// permissions table from config.
///
/// Resolution order:
///   1. Exact match: `permissions[process][zone]`
///   2. Default entry: `permissions["default"][zone]`
///   3. Fallback: `Permission::Deny`  (deny by default; least privilege)
pub fn resolve_permission(
    all_permissions: &HashMap<String, PermissionMap>,
    process: &str,
    zone: &str,
) -> Permission {
    // 1. Process-specific entry.
    if let Some(pmap) = all_permissions.get(process) {
        if let Some(p) = pmap.get(zone) {
            return p;
        }
    }

    // 2. Default entry.
    if let Some(default_map) = all_permissions.get("default") {
        if let Some(p) = default_map.get(zone) {
            return p;
        }
    }

    // 3. Deny by default.
    Permission::Deny
}