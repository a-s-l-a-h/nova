// =============================================================================
// nova_bus\nova_bus_manager\src\health_monitor.rs
// =============================================================================
// Background thread for monitoring zone health and detecting stalled writers.
//
// HOW IT WORKS:
//   1. Wakes up periodically (e.g., every 50ms).
//   2. Acquires read lock on the zone registry to get current timestamps.
//   3. Acquires write lock on the watchdogs map.
//   4. Updates each watchdog with the latest `last_write_ns` from the registry.
//   5. Runs `watchdog_checker::check()` on every entry.
//   6. If a zone transitions into `Stalled` state, emits a `HEALTH_FAIL`
//      response via stdio so NovaSupervisor can take corrective action
//      (e.g., restart the writer process).
//
// WHY A BACKGROUND THREAD?
//   We cannot block the main stdin event loop. Health checks must fire reliably
//   based on wall-clock time, even if no commands are coming from the supervisor.
// =============================================================================

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;

use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::watchdog::watchdog_checker;
use nova_bus_core::watchdog::watchdog_state::{WatchdogEntry, WatchdogState};
use nova_bus_core::zone::zone_info::now_ns;
use nova_bus_core::zone::zone_registry::ZoneRegistry;
use nova_bus_core::{dev_log, nova_bus_log};

use crate::stdio_protocol::{write_response, Response};

/// Sleep duration between complete health sweeps.
/// 50ms gives high responsiveness without burning CPU cycles.
const HEALTH_SWEEP_INTERVAL_MS: u64 = 50;

/// Entry point for the health monitor background thread.
///
/// This function loops forever until the process exits.
pub fn run(
    registry: Arc<ZoneRegistry>,
    watchdogs: Arc<RwLock<HashMap<String, WatchdogEntry>>>,
) {
    nova_bus_log!(Level::Info, "health monitor thread started", component = "health_monitor");

    loop {
        // Sleep to avoid busy-waiting.
        std::thread::sleep(Duration::from_millis(HEALTH_SWEEP_INTERVAL_MS));

        let now = now_ns();

        // ── 1. Fetch latest write timestamps ──────────────────────────────
        // We do this first, holding a short read lock, to minimize contention.
        let mut latest_writes = HashMap::new();
        for info in registry.all_zones() {
            latest_writes.insert(info.name.as_str().to_owned(), info.last_write_ns as u64);
        }

        // ── 2. Evaluate watchdogs ─────────────────────────────────────────
        let mut guard = watchdogs.write();
        let mut stall_events = Vec::new();

        for (zone_name, entry) in guard.iter_mut() {
            // Update the watchdog's view of the last write time
            if let Some(&latest_ns) = latest_writes.get(zone_name) {
                if latest_ns > entry.last_write_ns && latest_ns > 0 {
                    entry.on_write(latest_ns);
                }
            }

            // Run the pure-logic checker
            let report = watchdog_checker::check(zone_name, entry, now as u64);

            // If state changed to Stalled, we must alert the supervisor.
            if report.state_changed {
                dev_log!("watchdog state change for '{}': {:?}", zone_name, report.new_state);

                match report.new_state {
                    WatchdogState::Stalled => {
                        let reason = format!(
                            "zone stalled: {}ms elapsed (limit {}ms)",
                            report.ms_since_last_write,
                            entry.config.total_stall_ms()
                        );

                        nova_bus_log!(
                            Level::Warn,
                            "stall detected",
                            zone = zone_name.as_str(),
                            context = serde_json::json!({
                                "elapsed_ms": report.ms_since_last_write,
                                "limit_ms": entry.config.total_stall_ms()
                            })
                        );

                        // Queue event to send after dropping lock
                        stall_events.push((zone_name.clone(), reason));
                    }
                    WatchdogState::Ok => {
                        nova_bus_log!(
                            Level::Info,
                            "zone recovered from stall",
                            zone = zone_name.as_str()
                        );
                    }
                    _ => {} // Intermediate states like 'Late' just wait silently
                }
            }
        }

        // Drop the write lock before doing I/O
        drop(guard);

        // ── 3. Send alerts to NovaSupervisor ──────────────────────────────
        for (zone, reason) in stall_events {
            // Write HEALTH_FAIL to stdout. The supervisor is listening.
            if let Err(e) = write_response(&Response::HealthFail { zone, reason }) {
                nova_bus_log!(
                    Level::Error,
                    "failed to send health fail response",
                    component = "health_monitor",
                    context = serde_json::json!({"error": e.to_string()})
                );
            }
        }
    }
}