// =============================================================================
// nova_bus_core/src/error.rs
// =============================================================================
// Single authoritative location for every error variant used across nova_bus.
//
// Design rules:
//   1. One enum: NovaBusError.  No scattered error types across crates.
//   2. Each variant carries enough context to log without extra lookups.
//   3. Use `thiserror` so Display + Error are derived — no hand-rolling.
//   4. `Result<T>` is a workspace-level alias so callers write clean code.
// =============================================================================

use thiserror::Error;

/// Unified error type for all nova_bus operations.
///
/// Every function in nova_bus returns `Result<T, NovaBusError>`.
/// Match on this enum to handle specific failure modes.
#[derive(Debug, Error)]
pub enum NovaBusError {
    // ── Transport / iceoryx2 layer ────────────────────────────────────────────

    /// iceoryx2 Node could not be created.
    /// Usually means the iceoryx2 daemon is not running or misconfigured.
    #[error("failed to create iceoryx2 node: {reason}")]
    NodeCreationFailed { reason: String },

    /// A publish-subscribe service could not be opened or created.
    #[error("service '{service}' open/create failed: {reason}")]
    ServiceOpenFailed { service: String, reason: String },

    /// Publisher port could not be created on a service.
    #[error("publisher creation failed for service '{service}': {reason}")]
    PublisherCreationFailed { service: String, reason: String },

    /// iceoryx2 enforces single-writer per service; this is the clean signal for that.
    #[error("zone '{zone}' already has a writer attached")]
    WriterAlreadyExists { zone: String },

    /// Subscriber port could not be created on a service.
    #[error("subscriber creation failed for service '{service}': {reason}")]
    SubscriberCreationFailed { service: String, reason: String },

    /// A sample loan from the publisher failed (shared memory full).
    #[error("loan failed for zone '{zone}': shared memory exhausted")]
    LoanFailed { zone: String },

    /// Sending a sample over the publisher failed.
    #[error("send failed for zone '{zone}': {reason}")]
    SendFailed { zone: String, reason: String },

    // ── Zone layer ────────────────────────────────────────────────────────────

    /// Caller tried to open a zone that does not exist in the registry.
    #[error("zone '{zone}' not found")]
    ZoneNotFound { zone: String },

    /// Caller tried to write to a zone it does not own a WriteHandle for.
    #[error("zone '{zone}' is not open for writing")]
    NotWriter { zone: String },

    /// Caller tried to read from a zone it does not own a ReadHandle for.
    #[error("zone '{zone}' is not open for reading")]
    NotReader { zone: String },

    /// Attempted to create a zone that already exists.
    #[error("zone '{zone}' already exists")]
    ZoneAlreadyExists { zone: String },

    /// Zone was destroyed by the manager while a handle was open.
    #[error("zone '{zone}' was destroyed while handle was open")]
    ZoneDestroyed { zone: String },

    /// Zone TTL expired; the zone has been automatically removed.
    #[error("zone '{zone}' expired (TTL elapsed)")]
    ZoneExpired { zone: String },

    // ── Permission layer ──────────────────────────────────────────────────────

    /// Operation was rejected because the caller's permission is insufficient.
    #[error("permission denied on zone '{zone}': current permission is {current:?}")]
    PermissionDenied {
        zone: String,
        current: crate::types::Permission,
    },

    /// Permission cache could not be refreshed (e.g., supervisor unreachable).
    #[error("permission cache refresh failed: {reason}")]
    PermissionRefreshFailed { reason: String },

    // ── Schema / validation layer ─────────────────────────────────────────────

    /// Data failed strict schema validation.  Contains field-level details.
    #[error("schema validation failed for zone '{zone}': {detail}")]
    ValidationFailed { zone: String, detail: String },

    // ── IO / stdio protocol ───────────────────────────────────────────────────

    /// A line read from stdin was not a valid nova_bus protocol message.
    #[error("malformed protocol message: '{line}'")]
    MalformedProtocolMessage { line: String },

    /// Writing a response to stdout failed.
    #[error("stdout write failed: {reason}")]
    StdoutWriteFailed { reason: String },

    // ── Config ────────────────────────────────────────────────────────────────

    /// The JSON config passed to the manager was malformed.
    #[error("config parse error: {reason}")]
    ConfigParseError { reason: String },

    /// A required config field was absent.
    #[error("missing required config field: '{field}'")]
    ConfigMissingField { field: String },

    // ── General / catch-all ───────────────────────────────────────────────────

    /// Any unexpected internal condition that should never happen in production.
    /// Always log the context string before returning this.
    #[error("internal error: {context}")]
    Internal { context: String },

    /// Unix control socket connection failed (client → supervisor).
    #[error("control socket connect failed at '{path}': {reason}")]
    SocketConnectFailed { path: String, reason: String },

    /// Wraps a std::io::Error for file-IO operations (log writing, etc.).
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
}

/// Shorthand Result type used throughout nova_bus.
///
/// Always write `use nova_bus_core::error::Result;` at the top of each file
/// so you can write `Result<T>` instead of `Result<T, NovaBusError>`.
pub type Result<T> = std::result::Result<T, NovaBusError>;