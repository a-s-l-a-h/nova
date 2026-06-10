// =============================================================================
// nova_bus_client/src/lib.rs
// =============================================================================
// CHANGE 4: Added `pub mod signal_ops` for signal zone support.
// All other modules and re-exports are unchanged.
// =============================================================================

pub mod client_state;
pub mod connect;
pub mod status;
pub mod zone_ops;
pub mod write_handle;
pub mod read_handle;
pub mod fake_data;
pub mod zone_management;
pub mod observability;
pub mod safety;
pub mod socket_writer;
pub mod signal_ops;   // ← CHANGE 4: signal zone support

// Re-export core types for developer convenience
pub use nova_bus_core::types::{ProcessStatus, ZoneName, Permission};