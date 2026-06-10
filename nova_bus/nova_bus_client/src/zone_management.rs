// =============================================================================
// nova_bus_client/src/zone_management.rs
// =============================================================================

use nova_bus_core::error::Result;

use crate::socket_writer::send_control_msg;

/// Requests the Manager to dynamically create a zone at runtime.
pub fn request_zone(name: &str, size_bytes: usize, ttl_ms: Option<u64>) -> Result<()> {
    let ttl_str = ttl_ms.map_or("null".to_string(), |t| t.to_string());
    send_control_msg(&format!("COMMAND CREATE {} {} {}", name, size_bytes, ttl_str));
    Ok(())
}

/// Requests the Manager to destroy a zone.
pub fn destroy_zone(name: &str) -> Result<()> {
    send_control_msg(&format!("COMMAND DESTROY {}", name));
    Ok(())
}

/// Extends the Time-To-Live for an expiring runtime zone.
pub fn extend_ttl(name: &str, extra_ms: u64) -> Result<()> {
    send_control_msg(&format!("COMMAND EXTEND_TTL {} {}", name, extra_ms));
    Ok(())
}