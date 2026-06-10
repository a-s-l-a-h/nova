// =============================================================================
// nova_bus_core/src/logging/dev_log.rs
// =============================================================================
// Development-time trace macros for nova_bus internals.
//
// HOW TO USE
// ─────────────────────────────────────────────────────────────────────────────
// During nova_bus development, add `dev_log!()` calls liberally to trace
// internal state:
//
//   dev_log!("entering write path for zone '{}'", zone_name);
//   dev_log!("permission check result: {:?}", perm);
//
// To enable output:
//   cargo build --features nova_bus_core/dev-trace
//   RUST_LOG=debug cargo test --features nova_bus_core/dev-trace
//
// In a release build (or when the feature flag is absent), every `dev_log!()`
// expands to `{}` — completely removed by the compiler.  Zero binary size,
// zero runtime cost.
//
// NEVER use dev_log! for production logging.  Use nova_bus_log!() instead.
// dev_log! output goes to stderr (not the structured JSON log file).
// ─────────────────────────────────────────────────────────────────────────────

/// Emit a developer trace message to stderr.
///
/// Compiled OUT when `dev-trace` feature is absent.
/// Output includes file, line number, and a timestamp for tracing sequences.
#[cfg(feature = "dev-trace")]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        use std::time::{SystemTime, UNIX_EPOCH};
        let ns = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        eprintln!(
            "[DEV-TRACE {ns}ns {}:{}] {}",
            file!(),
            line!(),
            format_args!($($arg)*)
        );
    }};
}

/// No-op when `dev-trace` feature is absent.
#[cfg(not(feature = "dev-trace"))]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {
        // Intentionally empty.
        // The compiler removes this entirely; it generates no code.
    };
}