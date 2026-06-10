// =============================================================================
// nova_bus_core/src/logging/mod.rs
// =============================================================================
// Two logging systems for nova_bus:
//
//   nova_bus_log   → Production structured JSON logging.
//                Written to the configured `log_path`.
//                Used at runtime for NovaSupervisor to stream and analyse.
//                Always compiled in.
//
//   dev_log    → Development-time trace macros.
//                Compiled OUT when the `dev-trace` feature is absent.
//                Use these freely during development; they cost zero in
//                production builds (the compiler removes empty macro bodies).
//
// In production always use nova_bus_log!().
// During development add dev_log!() calls freely — remove before release or
// just build without the `dev-trace` feature.
// =============================================================================

pub mod nova_bus_log;
pub mod dev_log;