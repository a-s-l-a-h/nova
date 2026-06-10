// =============================================================================
// nova_bus_core/src/watchdog/watchdog_checker.rs
// =============================================================================
// WatchdogChecker — runs the stall-detection logic against a WatchdogEntry.
//
// Called by the manager's health_monitor every `check_interval_ms`.
// Returns a `WatchdogReport` the manager can act on (log, send stdio message).
//
// This is pure logic — no I/O, no locks.  The caller owns the entry and
// passes it by mutable reference so the state is updated in place.
// =============================================================================

use crate::watchdog::watchdog_state::{WatchdogEntry, WatchdogState};

/// Outcome of a single watchdog check.
#[derive(Debug, Clone)]
pub struct WatchdogReport {
    /// Zone that was checked.
    pub zone: String,

    /// State before the check.
    pub previous_state: WatchdogState,

    /// State after the check.
    pub new_state: WatchdogState,

    /// `true` if the state changed (caller should log or send a stdio alert).
    pub state_changed: bool,

    /// How many milliseconds since the last write (or since creation).
    pub ms_since_last_write: u64,
}

/// Run one watchdog check on `entry` for `zone`.
///
/// `now_ns` is the current UNIX nanosecond timestamp.
///
/// Updates `entry.state` in place and returns a report describing the result.
pub fn check(zone: &str, entry: &mut WatchdogEntry, now_ns: u64) -> WatchdogReport {
    let previous_state = entry.state;

    // Compute elapsed since the last write (or since creation if never written).
    let reference_ns = if entry.last_write_ns == 0 {
        entry.created_at_ns
    } else {
        entry.last_write_ns
    };

    let elapsed_ns = now_ns.saturating_sub(reference_ns);
    let elapsed_ms = elapsed_ns / 1_000_000;

    // Grace period: 3× expected interval.  During this time we don't transition
    // out of Initialising even if the interval is exceeded.
    let grace_ms = entry.config.expected_interval_ms * 3;

    let new_state = match previous_state {
        // During initialisation, only exit grace period after 3× interval.
        WatchdogState::Initialising => {
            if elapsed_ms < grace_ms {
                WatchdogState::Initialising
            } else if elapsed_ms < entry.config.total_stall_ms() {
                WatchdogState::Late
            } else {
                WatchdogState::Stalled
            }
        }

        // Normal states: simple threshold checks.
        WatchdogState::Ok | WatchdogState::Late => {
            if elapsed_ms < entry.config.expected_interval_ms {
                WatchdogState::Ok
            } else if elapsed_ms < entry.config.total_stall_ms() {
                WatchdogState::Late
            } else {
                WatchdogState::Stalled
            }
        }

        // Once stalled, remain stalled until a write resets to Ok.
        // (The `on_write` method resets to Ok directly.)
        WatchdogState::Stalled => WatchdogState::Stalled,
    };

    entry.state = new_state;

    WatchdogReport {
        zone: zone.to_owned(),
        previous_state,
        new_state,
        state_changed: new_state != previous_state,
        ms_since_last_write: elapsed_ms,
    }
}