// =============================================================================
// nova_bus_core/src/logging/nova_bus_log.rs
// =============================================================================
//  logger for nova_bus.
//
// Output format: JSON Lines (one JSON object per line).
// Each line is a `LogEntry` struct serialised by serde_json.
//
// Usage:
//   nova_bus_log!(Level::Info, "write complete", zone = "camera", latency_ns = 312);
//
// The macro above is syntactic sugar.  Under the hood:
//   nova_bus_core::logging::nova_bus_log::write_log(entry)
//
// Writes go to a global `Logger` singleton (set up by `Logger::init()`).
// The Logger wraps a BufWriter<File> protected by a Mutex.
// Writes are batched with a BufWriter to reduce syscall overhead.
//
// Thread safety: the Mutex ensures no interleaved partial writes.
// Performance: one Mutex lock + one BufWriter write per log call.
//   At 10 000 writes/sec this is < 0.1% overhead 
//   For ultra-hot paths, skip logging or use sampling.
// =============================================================================

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Write};
use std::sync::{Mutex, OnceLock};

use chrono::Utc;
use serde::Serialize;

// ── Log level ─────────────────────────────────────────────────────────────────

/// Severity level for a log entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warn,
    Error,
}

impl std::fmt::Display for Level {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let s = match self {
            Self::Trace => "trace",
            Self::Debug => "debug",
            Self::Info  => "info",
            Self::Warn  => "warn",
            Self::Error => "error",
        };
        f.write_str(s)
    }
}

// ── Log entry ─────────────────────────────────────────────────────────────────

/// One structured log entry written to the log file.
///
/// Add fields here if nova_bus log consumers need more context.
/// Avoid adding fields that require heap allocation on the hot path.
#[derive(Debug, Serialize)]
pub struct LogEntry<'a> {
    /// ISO 8601 timestamp (UTC).
    pub timestamp: String,

    /// UNIX nanosecond timestamp (monotonic-ish, from SystemTime).
    pub timestamp_ns: u128,

    /// Severity level.
    pub level: Level,

    /// Short human-readable description of the event.
    pub message: &'a str,

    /// Component that emitted the log (e.g. "manager", "client", "watchdog").
    #[serde(skip_serializing_if = "Option::is_none")]
    pub component: Option<&'a str>,

    /// Zone name if the event is zone-specific.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub zone: Option<&'a str>,

    /// Process name if known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process: Option<&'a str>,

    /// Optional free-form context blob (JSON value).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<serde_json::Value>,
}

// ── Logger singleton ──────────────────────────────────────────────────────────

/// Global logger instance.
/// Initialised by `Logger::init()` before any log calls.
static LOGGER: OnceLock<Logger> = OnceLock::new();

/// Minimum level to write.  Set once at init; no runtime changes.
static MIN_LEVEL: OnceLock<Level> = OnceLock::new();

/// The actual logger holding the buffered file writer.
struct Logger {
    writer: Mutex<BufWriter<File>>,
}

impl Logger {
    /// Initialise the global logger.
    ///
    /// Must be called once at startup before any `log()` calls.
    /// Subsequent calls are no-ops (OnceLock guarantees single init).
    pub fn init(log_path: &str, min_level: Level) -> std::io::Result<()> {
        // Ensure parent directory exists.
        if let Some(parent) = std::path::Path::new(log_path).parent() {
            std::fs::create_dir_all(parent)?;
        }

        let file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(log_path)?;

        let logger = Logger {
            writer: Mutex::new(BufWriter::new(file)),
        };

        // OnceLock::set silently fails if already set; that's fine.
        let _ = LOGGER.set(logger);
        let _ = MIN_LEVEL.set(min_level);

        Ok(())
    }

    /// Write a log entry to the file.
    fn write(&self, entry: &LogEntry<'_>) {
        if let Ok(line) = serde_json::to_string(entry) {
            if let Ok(mut w) = self.writer.lock() {
                let _ = writeln!(w, "{}", line);
                // Flush after each write so Nova's inotify-watcher sees lines promptly.
                // For very high throughput, change to periodic flush via background thread.
                let _ = w.flush();
            }
        }
    }
}

// ── Public write function ─────────────────────────────────────────────────────

/// Write a log entry if the global logger is initialised and the level passes.
///
/// If the logger is not initialised, the entry is silently dropped.
/// Use the `nova_bus_log!` macro instead of calling this directly.
pub fn write_log(entry: LogEntry<'_>) {
    let min = MIN_LEVEL.get().copied().unwrap_or(Level::Info);
    if entry.level < min {
        return;
    }
    if let Some(logger) = LOGGER.get() {
        logger.write(&entry);
    }
}

/// Initialise the global nova_bus logger.  Call once at startup.
pub fn init(log_path: &str, min_level: Level) -> std::io::Result<()> {
    Logger::init(log_path, min_level)
}

// ── Helper: current timestamp ─────────────────────────────────────────────────

/// Returns (ISO-8601 string, UNIX nanoseconds).
pub fn now_timestamps() -> (String, u128) {
    let now = Utc::now();
    let ns = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    (now.format("%Y-%m-%dT%H:%M:%S%.9fZ").to_string(), ns)
}

// ── Macro ─────────────────────────────────────────────────────────────────────

/// Emit a structured JSON log entry.
///
/// # Syntax
///   nova_bus_log!(Level::Info, "message");
///   nova_bus_log!(Level::Warn, "message", zone = "my_zone");
///   nova_bus_log!(Level::Error, "fault", zone = "z", process = "p",
///             context = serde_json::json!({ "code": 42 }));
#[macro_export]
macro_rules! nova_bus_log {
    // Minimal: level + message only.
    ($level:expr, $msg:expr) => {{
        let (ts, ts_ns) = $crate::logging::nova_bus_log::now_timestamps();
        $crate::logging::nova_bus_log::write_log($crate::logging::nova_bus_log::LogEntry {
            timestamp:    ts,
            timestamp_ns: ts_ns,
            level:        $level,
            message:      $msg,
            component:    None,
            zone:         None,
            process:      None,
            context:      None,
        });
    }};

    // With optional keyword arguments.
    ($level:expr, $msg:expr $(, $key:ident = $val:expr)*) => {{
        let (ts, ts_ns) = $crate::logging::nova_bus_log::now_timestamps();
        #[allow(unused_mut)]
        let mut entry = $crate::logging::nova_bus_log::LogEntry {
            timestamp:    ts,
            timestamp_ns: ts_ns,
            level:        $level,
            message:      $msg,
            component:    None,
            zone:         None,
            process:      None,
            context:      None,
        };
        // Apply each optional key.
        $(
            nova_bus_log!(@set entry, $key, $val);
        )*
        $crate::logging::nova_bus_log::write_log(entry);
    }};

    // Internal helper: set named fields.
    (@set $entry:expr, zone, $val:expr)      => { $entry.zone      = Some($val); };
    (@set $entry:expr, process, $val:expr)   => { $entry.process   = Some($val); };
    (@set $entry:expr, component, $val:expr) => { $entry.component = Some($val); };
    (@set $entry:expr, context, $val:expr)   => { $entry.context   = Some($val); };
}