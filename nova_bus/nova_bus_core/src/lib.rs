// =============================================================================
// nova_bus_core/src/lib.rs
// =============================================================================
// Root of the nova_bus_core shared library.
//
// This file only re-exports sub-modules. It does NOT contain logic.
// Keep this file as an index — when you want to find something, start here.
//
// Public module tree:
//   error        → all Result / Error types
//   types        → ZoneName, Permission, ProcessStatus, ValidationMode …
//   config       → NovaBusConfig, ZoneConfig, PermissionConfig
//   transport    → iceoryx2 Node / Publisher / Subscriber wrappers
//   zone         → ZoneState, ZoneInfo, ZoneRegistry
//   permission   → PermissionCache, check helpers
//   metrics      → AtomicHistogram, ZoneMetrics, ProcessMetrics
//   watchdog     → WatchdogState, WatchdogChecker
//   logging      → nova_bus_log (structured JSON), dev_log (dev-time macros)
// =============================================================================

pub mod error;
pub mod types;
pub mod config;
pub mod transport;
pub mod zone;
pub mod permission;
pub mod metrics;
pub mod watchdog;
pub mod logging;

// ── Convenience re-exports ────────────────────────────────────────────────────
// Anything a downstream crate needs most of the time can be reached via
// `use nova_bus_core::prelude::*`.
pub mod prelude {
    pub use crate::error::{NovaBusError, Result};
    pub use crate::types::{
        Permission, ProcessStatus, ValidationMode, ZoneName, ZonePriority,
    };
    pub use crate::config::nova_bus_config::NovaBusConfig;
    pub use crate::logging::nova_bus_log;
}