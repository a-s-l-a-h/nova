// =============================================================================
// nova_bus_core/src/types.rs
// =============================================================================
// All shared domain types used across nova_bus crates.
//
// Keep types here: primitives, enums, newtype wrappers.
// Keep logic OUT of this file — it belongs in the relevant sub-module.
//
// Serde derives on every type so they can travel over JSON (config, stdio,
// metrics export) without extra boilerplate in each consumer.
// =============================================================================

use serde::{Deserialize, Serialize};

// ── ZoneName ─────────────────────────────────────────────────────────────────

/// Validated zone identifier.
///
/// A zone name must:
///   - be non-empty
///   - contain only ASCII alphanumeric, underscore, or hyphen characters
///   - be at most 63 characters (fits comfortably in a log line)
///
/// Use `ZoneName::new()` to construct; it returns an error on invalid input.
/// The inner String is private to enforce the invariant.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ZoneName(String);

impl ZoneName {
    /// Maximum byte length for a zone name.
    pub const MAX_LEN: usize = 63;

    /// Validate and wrap `name`.
    /// Returns `None` if the name is empty, too long, or contains invalid chars.
    pub fn new(name: impl Into<String>) -> Option<Self> {
        let s = name.into();
        if s.is_empty() || s.len() > Self::MAX_LEN {
            return None;
        }
        // Only allow: a-z A-Z 0-9 _ -
        if s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-') {
            Some(Self(s))
        } else {
            None
        }
    }

    /// Borrow the validated name as a `&str`.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ZoneName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

// ── Permission ────────────────────────────────────────────────────────────────

/// Access permission for a process on a specific zone.
///
/// NovaSupervisor sends the current permission via stdio at startup and
/// sends `PERMISSION_UPDATE` at runtime when the operator changes it.
///
/// The NovaBus library enforces these at the API call site (zero IPC overhead).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Permission {
    /// Process may both write to and read from the zone. (default for owner)
    ReadWrite,

    /// Process may only read from the zone.
    ReadOnly,

    /// Process may only write to the zone.
    WriteOnly,

    /// All read calls silently return plausible fake data generated from schema.
    /// All write calls are silently discarded.
    /// The process is unaware it is in fake mode.
    FakeData,

    /// All calls return `NovaBusError::PermissionDenied`.
    Deny,

    /// Zone appears to not exist; calls return `NovaBusError::ZoneNotFound`.
    /// Useful for testing how a process handles a missing upstream dependency.
    NoAccess,
}

impl Permission {
    /// Returns `true` if this permission level allows reading real data.
    pub fn can_read(&self) -> bool {
        matches!(self, Self::ReadWrite | Self::ReadOnly)
    }

    /// Returns `true` if this permission level allows writing real data.
    pub fn can_write(&self) -> bool {
        matches!(self, Self::ReadWrite | Self::WriteOnly)
    }

    /// Returns `true` if the process should receive fake data on read.
    pub fn is_fake(&self) -> bool {
        matches!(self, Self::FakeData)
    }
}

// ── ProcessStatus ─────────────────────────────────────────────────────────────

/// Status a developer process reports to NovaSupervisor via stdout.
///
/// Sent as: `STATUS initializing` `STATUS ready` `STATUS busy` etc.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProcessStatus {
    /// 1. "Init Started" - Process is connected but doing internal setup.
    Initializing,
    /// 2. "Init Completed" - Process is fully set up. Supervisor can start the next process.
    Ready,
    /// 3. Process is actively doing heavy work (optional to report).
    Busy,
    /// 4. Process has finished its entire job (for finite tasks/scripts).
    Done,
    /// 5. Process hit an error.
    Fault,
}

impl std::fmt::Display for ProcessStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Initializing => "initializing",
            Self::Ready        => "ready",
            Self::Busy         => "busy",
            Self::Done         => "done",
            Self::Fault        => "fault",
        };
        f.write_str(s)
    }
}

// ── ZonePriority ─────────────────────────────────────────────────────────────

/// Scheduling priority hint for a zone.
///
/// The manager uses this when configuring iceoryx2 service QoS and when
/// reporting metrics (high-priority zones get lower alert thresholds).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ZonePriority {
    /// Lowest latency target (< 1 ms).  Only for safety-critical paths.
    Realtime,
    /// Latency target < 5 ms.  For sensor data and control loops.
    High,
    /// Latency target < 50 ms.  General processing pipelines.
    Normal,
    /// Best-effort.  Logging, telemetry, non-critical data.
    Low,
}

impl Default for ZonePriority {
    fn default() -> Self {
        Self::Normal
    }
}

// ── ValidationMode ────────────────────────────────────────────────────────────

/// Controls how aggressively schema validation is applied to written data.
///
/// Applied per zone.  Choose based on the cost/benefit for each zone:
///   - Sensor raw data: `Off`  (trusted source, validated upstream)
///   - ML model output: `Warn` (catch regressions without blocking)
///   - Gate commands:   `Strict` (safety-critical, reject bad data)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValidationMode {
    /// Zero overhead — no validation code runs.
    Off,
    /// Validate 1 in N writes (N = 100 by default).  Catches drift cheaply.
    Sample,
    /// Validate every write; log failures but allow the write to proceed.
    Warn,
    /// Validate every write; return `ValidationFailed` error on bad data.
    Strict,
}

impl Default for ValidationMode {
    fn default() -> Self {
        Self::Off
    }
}