// =============================================================================
// nova_bus\nova_bus_manager\src\metrics_reporter.rs
// =============================================================================
// Background thread for periodically reporting zone topology and metadata.
//
// ARCHITECTURE NOTE:
//   The manager does *not* intercept every read/write to count them (that would
//   destroy IPC performance). Real byte throughput and latency metrics are
//   collected locally by the client libraries and reported via stdio directly 
//   from the developer process.
//
//   This thread's job is to periodically push the *manager's* view of the world
//   (who is connected, when the last write happened globally, etc.) to the
//   supervisor, ensuring the Control Panel UI stays perfectly in sync.
// =============================================================================

use std::sync::Arc;
use std::time::Duration;

use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::zone::zone_registry::ZoneRegistry;
use nova_bus_core::{dev_log, nova_bus_log};

use crate::stdio_protocol::{write_response, Response};

/// Entry point for the metrics reporter background thread.
///
/// Starts only if `metrics_enabled` is true in the config.
pub fn run(registry: Arc<ZoneRegistry>, interval_ms: u64) {
    nova_bus_log!(
        Level::Info,
        "metrics reporter thread started",
        component = "metrics_reporter",
        context = serde_json::json!({"interval_ms": interval_ms})
    );

    // Safeguard: don't let invalid configs cause a tight spin-loop.
    let safe_interval = if interval_ms < 100 { 100 } else { interval_ms };
    let sleep_duration = Duration::from_millis(safe_interval);

    loop {
        std::thread::sleep(sleep_duration);

        dev_log!("metrics reporter waking up to flush data");

        // 1. Gather a snapshot of all known zones.
        // `all_zones()` takes a quick read lock, clones the metadata structs, 
        // and releases the lock instantly.
        let all_zones = registry.all_zones();

        if all_zones.is_empty() {
            // Nothing to report yet, save the stdout bandwidth.
            continue;
        }

        // 2. Serialize to JSON.
        // The structure will map nicely to NovaSupervisor's expectations.
        let payload = serde_json::json!({
            "manager_metrics": {
                "active_zones_count": all_zones.len(),
                "timestamp_ns": nova_bus_core::zone::zone_info::now_ns(),
                "zones": all_zones,
            }
        });

        // 3. Write asynchronously to stdout.
        // NovaSupervisor reads this line and pushes it to Phoenix PubSub,
        // which instantly updates the Phoenix LiveView Control Panel.
        if let Err(e) = write_response(&Response::Metrics { data: payload }) {
            nova_bus_log!(
                Level::Error,
                "failed to emit metrics response",
                component = "metrics_reporter",
                context = serde_json::json!({"error": e.to_string()})
            );
        }
    }
}