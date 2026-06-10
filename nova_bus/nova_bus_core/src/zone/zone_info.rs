// =============================================================================
// nova_bus_core/src/zone/zone_info.rs
// =============================================================================
// ZoneInfo — runtime metadata about a zone.
//
// Stored in the manager's zone registry alongside the iceoryx2 service handle.
// Serialised to JSON for the `novabus zone info` CLI command and for
// metrics snapshots sent via stdio.
// =============================================================================

use serde::{Deserialize, Serialize};

use crate::types::{ZoneName, ZonePriority};
use crate::zone::zone_state::ZoneState;

/// Runtime metadata for a single zone.
///
/// This is a data-only struct; no methods that modify state belong here.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneInfo {
    /// Validated zone identifier.
    pub name: ZoneName,

    /// Zone group (for display grouping in Control Panel).
    pub group: Option<String>,

    /// Configured size in bytes.
    pub size_bytes: usize,

    /// Configured TTL in milliseconds.  `None` = no expiry.
    pub ttl_ms: Option<u64>,

    /// Current lifecycle state.
    pub state: ZoneState,

    /// Priority hint.
    pub priority: ZonePriority,

    /// Unix nanosecond timestamp when the zone was created.
    pub created_at_ns: u128,

    /// Unix nanosecond timestamp of the most recent write.  `0` = never written.
    pub last_write_ns: u64,

    /// Name of the process that currently holds the write lock.
    /// `None` if no writer is connected.
    pub writer_process: Option<String>,

    /// Number of processes currently subscribed to read this zone.
    pub reader_count: u32,
}

impl ZoneInfo {
    /// Construct a new `ZoneInfo` for a freshly created zone.
    pub fn new(
        name: ZoneName,
        group: Option<String>,
        size_bytes: usize,
        ttl_ms: Option<u64>,
        priority: ZonePriority,
    ) -> Self {
        Self {
            name,
            group,
            size_bytes,
            ttl_ms,
            state: ZoneState::Creating,
            priority,
            created_at_ns: now_ns(),
            last_write_ns: 0,
            writer_process: None,
            reader_count: 0,
        }
    }

    /// Returns `true` if this zone has a TTL and it has elapsed.
    /// `now_ns` must be the current monotonic nanosecond timestamp.
    pub fn is_ttl_elapsed(&self, now_ns: u128) -> bool {
        if let Some(ttl_ms) = self.ttl_ms {
            let ttl_ns = ttl_ms as u128 * 1_000_000;
            // Stall: no write ever (last_write_ns == 0) means use created_at.
            let reference = if self.last_write_ns == 0 {
                self.created_at_ns
            } else {
                self.last_write_ns as u128
            };
            now_ns.saturating_sub(reference) > ttl_ns
        } else {
            false
        }
    }
}

/// Current wall-clock time as nanoseconds since UNIX epoch.
pub fn now_ns() -> u128 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}