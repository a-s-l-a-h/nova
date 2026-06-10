// =============================================================================
// nova_bus_client/src/status.rs
// =============================================================================

use nova_bus_core::types::ProcessStatus;

use crate::socket_writer::send_control_msg;

/// Tell NovaSupervisor the current state of this process.
///
/// Supervisor uses this for visual grouping in the Control Panel and
/// for startup order synchronization.
pub fn set_process_status(status: ProcessStatus) {
    send_control_msg(&format!("STATUS {}", status));
}

/// Report a fatal anomaly to the supervisor.
///
/// Triggers a Safe Stop and captures an LTTng ring-buffer snapshot.
pub fn report_fault(code: u32, description: &str) {
    send_control_msg(&format!("FAULT {} {}", code, description));
}