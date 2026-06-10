// =============================================================================
// nova_bus_client/src/safety.rs
// =============================================================================

use nova_bus_core::error::Result;

use crate::socket_writer::send_control_msg;

/// Send a command to the NovaSupervisor to attach a watchdog to a zone dynamically.
pub fn set_zone_watchdog(zone: &str, interval_ms: u64, threshold_ms: u64) -> Result<()> {
    send_control_msg(&format!("COMMAND SET_WATCHDOG {} {} {}", zone, interval_ms, threshold_ms));
    Ok(())
}

/// Request the manager to forcibly detach an existing writer from a zone.
pub fn steal_writer(zone: &str, reason: &str) -> Result<()> {
    send_control_msg(&format!("COMMAND STEAL_WRITER {} {}", zone, reason));
    Ok(())
}

/// Generates a local deadlock report by analyzing waiting threads (stubbed graph analysis).
pub fn deadlock_report() -> String {
    serde_json::json!({
        "status": "healthy",
        "detected_cycles": []
    })
    .to_string()
}