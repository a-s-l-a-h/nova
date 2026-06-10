// =============================================================================
// nova_bus_client/src/observability.rs
// =============================================================================
// CHANGE FROM ORIGINAL:
//   println!() replaced with send_control_msg() — routes through the Unix
//   control socket rather than stdout.
// =============================================================================

use std::sync::atomic::Ordering;

use crate::client_state::ProcessState;
use crate::socket_writer::send_control_msg;

/// Triggers a disk flush of LTTng and IPC traces for a specific zone.
pub fn export_trace(zone: &str, path: &str) {
    send_control_msg(&format!("COMMAND EXPORT_TRACE {} {}", zone, path));
}

/// Exports a unified text-based Prometheus metrics payload.
pub fn prometheus_endpoint() -> String {
    if let Some(state) = ProcessState::get_if_initialized() {
        let metrics = &state.metrics;
        format!(
            "# HELP novabus_total_writes Total successful writes\n\
             # TYPE novabus_total_writes counter\n\
             novabus_total_writes {}\n\
             # HELP novabus_total_reads Total successful reads\n\
             # TYPE novabus_total_reads counter\n\
             novabus_total_reads {}\n\
             # HELP novabus_faults Total faults reported\n\
             # TYPE novabus_faults counter\n\
             novabus_faults {}\n",
            metrics.total_writes.load(Ordering::Relaxed),
            metrics.total_reads.load(Ordering::Relaxed),
            metrics.fault_count.load(Ordering::Relaxed)
        )
    } else {
        String::new()
    }
}