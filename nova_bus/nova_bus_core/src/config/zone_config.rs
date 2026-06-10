// =============================================================================
// nova_bus_core/src/config/zone_config.rs
// =============================================================================
//  Blackboard zone mode
//
// Added field:
//   blackboard: bool  (default false)
//
// When blackboard: true, the manager configures the iceoryx2 publish-subscribe
// service with history_size(1) and subscriber_max_buffer_size(1).
// This makes every reader always get the LATEST value on open — perfect for
// config updates, state feeds, slow sensor channels.
//
// JSON config example:
//   "zones": {
//     "robot_mode": { "size": 4096, "blackboard": true }
//   }
//
// =============================================================================

use serde::{Deserialize, Serialize};

use crate::types::{ValidationMode, ZonePriority};

/// Configuration for a single shared-memory zone.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneConfig {
    // ── Size ─────────────────────────────────────────────────────────────────

    /// Shared memory size for this zone in bytes.
    ///
    /// Plain integer — no string parsing, no unit suffixes.
    /// Example: 1048576 = 1 MB, 67108864 = 64 MB
    /// Minimum: 4096 bytes (one OS page).
    /// Default: 67108864 (64 MB)
    #[serde(default = "default_zone_size")]
    pub size: usize,

    // ── Blackboard mode ───────────────────────────────────────────────────────

    /// Blackboard mode: every reader always receives the latest value on open.
    ///
    /// When true the iceoryx2 service is created with:
    ///   .history_size(1)              — publisher keeps 1 sample in history
    ///   .subscriber_max_buffer_size(1) — each subscriber sees exactly 1 sample
    ///
    /// This is ideal for:
    ///   - Slow-changing config / state zones (robot mode, calibration offsets)
    ///   - Zones where only the CURRENT value matters (no queue needed)
    ///   - Processes that join mid-stream and need the last known value
    ///     immediately without waiting for the next publish cycle
    ///
    /// When false (default), history_size defaults to iceoryx2's default (0 = no
    /// history) and buffer size is unconstrained by this flag.
    ///
    /// JSON: "blackboard": true
    #[serde(default)]
    pub blackboard: bool,

    // ── Lifetime ──────────────────────────────────────────────────────────────

    /// Time-to-live in milliseconds.  `null` means no expiry.
    #[serde(default)]
    pub ttl_ms: Option<u64>,

    // ── Priority ──────────────────────────────────────────────────────────────

    /// Scheduling priority hint.
    #[serde(default)]
    pub priority: ZonePriority,

    // ── Group ─────────────────────────────────────────────────────────────────

    /// Zone group name for display grouping in Control Panel.
    #[serde(default)]
    pub group: Option<String>,

    // ── Watchdog ──────────────────────────────────────────────────────────────

    /// Expected interval between writes in milliseconds.
    /// Set to `None` to disable the watchdog for this zone.
    #[serde(default)]
    pub expected_write_interval_ms: Option<u64>,

    /// How many milliseconds past `expected_write_interval_ms` before stall.
    #[serde(default)]
    pub stall_threshold_ms: Option<u64>,

    // ── Security ──────────────────────────────────────────────────────────────

    /// What happens when a process with insufficient permission accesses this zone.
    #[serde(default = "default_unauthorized_behavior")]
    pub unauthorized_behavior: String,

    // ── Validation ────────────────────────────────────────────────────────────

    /// Validation mode override for this zone.
    #[serde(default)]
    pub validation_mode: Option<ValidationMode>,

    // ── Preview ───────────────────────────────────────────────────────────────

    /// Whether the Control Panel should display a live preview of this zone.
    #[serde(default)]
    pub preview_enabled: bool,

    /// How the preview is rendered: "graph", "text", "image", "hex", "custom".
    #[serde(default)]
    pub preview_type: Option<String>,
}

// ── Defaults ──────────────────────────────────────────────────────────────────

fn default_zone_size() -> usize {
    67_108_864 // 64 MB in bytes
}

fn default_unauthorized_behavior() -> String {
    "error".to_owned()
}

impl Default for ZoneConfig {
    fn default() -> Self {
        Self {
            size: default_zone_size(),
            blackboard: false,
            ttl_ms: None,
            priority: ZonePriority::default(),
            group: None,
            expected_write_interval_ms: None,
            stall_threshold_ms: None,
            unauthorized_behavior: default_unauthorized_behavior(),
            validation_mode: None,
            preview_enabled: false,
            preview_type: None,
        }
    }
}