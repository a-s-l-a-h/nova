// =============================================================================
// nova_bus_core/src/watchdog/watchdog_state.rs
// =============================================================================
// WatchdogState — state of a zone's stall watchdog.
//
// Each zone with `expected_write_interval_ms` set has a watchdog entry.
// The manager's background health_monitor checks these periodically.
// =============================================================================

use serde::{Deserialize, Serialize};

/// State of a zone's stall-detection watchdog.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WatchdogState {
    /// Writes are arriving within the expected interval.  All good.
    Ok,

    /// No write has arrived yet but the zone was just created.
    /// Grace period: 3× `expected_write_interval_ms`.
    Initialising,

    /// Write interval has been exceeded but `stall_threshold_ms` not yet crossed.
    /// Warning only; not yet reported to supervisor.
    Late,

    /// `stall_threshold_ms` has been exceeded.
    /// Manager sends `HEALTH_FAIL` report to supervisor.
    Stalled,
}

/// Configuration for a zone's watchdog.
///
/// Stored alongside the zone in the manager's registry.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchdogConfig {
    /// Expected interval between successive writes (milliseconds).
    pub expected_interval_ms: u64,

    /// How many ms past `expected_interval_ms` before declaring stall.
    pub stall_threshold_ms: u64,
}

impl WatchdogConfig {
    /// Total milliseconds before declaring stall.
    pub fn total_stall_ms(&self) -> u64 {
        self.expected_interval_ms + self.stall_threshold_ms
    }
}

/// Runtime watchdog entry stored per-zone in the manager.
#[derive(Debug, Clone)]
pub struct WatchdogEntry {
    /// Static configuration.
    pub config: WatchdogConfig,

    /// Current state.
    pub state: WatchdogState,

    /// UNIX nanosecond timestamp of the last observed write.
    /// `0` if the zone was never written since creation.
    pub last_write_ns: u64,

    /// UNIX nanosecond timestamp when this entry was created.
    pub created_at_ns: u64,
}

impl WatchdogEntry {
    /// Create a new watchdog entry in `Initialising` state.
    pub fn new(config: WatchdogConfig, now_ns: u64) -> Self {
        Self {
            config,
            state: WatchdogState::Initialising,
            last_write_ns: 0,
            created_at_ns: now_ns,
        }
    }

    /// Notify the watchdog that a write just occurred.
    pub fn on_write(&mut self, now_ns: u64) {
        self.last_write_ns = now_ns;
        self.state = WatchdogState::Ok;
    }
}