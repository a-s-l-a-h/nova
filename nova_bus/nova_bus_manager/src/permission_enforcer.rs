// =============================================================================
// nova_bus\nova_bus_manager\src\permission_enforcer.rs
// =============================================================================
// Updates the manager's master permission table at runtime.
//
// WHY MANAGER KEEPS A COPY:
//   Even though IPC clients enforce permissions locally (in `nova_bus_client`), 
//   the manager is the central authority. When a new process joins or asks for
//   its initial permission layout, the manager relies on this map.
//
// DYNAMIC UPDATES:
//   When a user clicks "Change to Read-Only" in the Control Panel:
//     1. Supervisor updates Mnesia DB.
//     2. Supervisor sends `PERMISSION_UPDATE` stdio line to the manager.
//     3. Supervisor sends `PERMISSION_UPDATE` stdio line to the client process.
//     4. This file applies the update to the manager's map in memory.
// =============================================================================

use std::collections::HashMap;

use nova_bus_core::config::permission_config::PermissionMap;
use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::types::Permission;
use nova_bus_core::{dev_log, nova_bus_log};

/// Apply a permission update sent by the supervisor.
///
/// Modifies the `permissions` table in place. No I/O is performed here;
/// we just keep our in-memory cache synchronized with the supervisor's reality.
pub fn apply_update(
    process: &str,
    zone: &str,
    new_permission: Permission,
    permissions: &mut HashMap<String, PermissionMap>,
) {
    dev_log!(
        "applying permission update: proc='{}', zone='{}', perm='{:?}'",
        process,
        zone,
        new_permission
    );

    // 1. Get or create the nested PermissionMap for this process.
    // <-- FIXED: PermissionMap is a tuple struct wrapping a HashMap
    let process_map = permissions
        .entry(process.to_owned())
        .or_insert_with(|| PermissionMap(HashMap::new()));

    // 2. Update the specific zone's permission.
    // <-- FIXED: Using .0.insert() to access the inner HashMap of the tuple struct
    process_map.0.insert(zone.to_owned(), new_permission);

    // 3. Log securely for auditing.
    // Permissions are critical for system safety (e.g. Robot gate commands),
    // so we always log permission changes at Info level to the JSON log.
    nova_bus_log!(
        Level::Info,
        "permission updated",
        component = "permission_enforcer",
        process = process,
        zone = zone,
        context = serde_json::json!({
            "new_permission": new_permission,
        })
    );
}

/// Helper function to retrieve the current permission for a given process and zone.
///
/// Falls back to the `"default"` process entry if the specific process isn't found.
/// If still not found, defaults securely to `Permission::Deny`.
#[allow(dead_code)]
pub fn get_permission(
    process: &str,
    zone: &str,
    permissions: &HashMap<String, PermissionMap>,
) -> Permission {
    // Check specific process first
    if let Some(map) = permissions.get(process) {
        // <-- FIXED: Removed `&` because `get()` returns Option<Permission> directly
        if let Some(perm) = map.get(zone) {
            return perm;
        }
    }

    // Fall back to the configured "default" roles if defined
    if let Some(default_map) = permissions.get("default") {
        // <-- FIXED: Removed `&` because `get()` returns Option<Permission> directly
        if let Some(perm) = default_map.get(zone) {
            return perm;
        }
    }

    // Secure by default: Deny access if not explicitly granted.
    Permission::Deny
}