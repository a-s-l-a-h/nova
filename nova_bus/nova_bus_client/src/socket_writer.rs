// =============================================================================
// nova_bus_client/src/socket_writer.rs
// =============================================================================
// Thread-safe Unix socket writer for sending control messages to NovaSupervisor.
//
// WHY THIS EXISTS:
//   The original design used println!() (stdout) for control messages like
//   STATUS, FAULT, COMMAND, REGISTER. This breaks any developer app that also
//   writes to stdout (logs, TUI, REST output, etc.).
//
//   This module owns a single Arc<Mutex<BufWriter<UnixStream>>> global and
//   exposes send_control_msg() — one lock, one write, one flush per message.
//   All control messages are atomic from the OS perspective.
//
// DEADMAN SWITCH:
//   A background thread reads the socket. If EOF or connection reset is
//   received (supervisor died), it calls process::exit(1). This replaces the
//   stdin EOF watcher from the old design.
//
// THREAD SAFETY:
//   OnceLock guarantees single initialisation.
//   Mutex<BufWriter> serialises concurrent writers (e.g. STATUS + FAULT racing).
// =============================================================================

use std::io::{BufRead, BufReader, BufWriter, Write};
use std::os::unix::net::UnixStream;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::logging::nova_bus_log::{self, Level, LogEntry};
use nova_bus_core::types::Permission;

/// Global write-half of the control socket.
/// Initialised once by `init_control_socket()`. Never mutated after init.
static CONTROL_WRITER: OnceLock<Arc<Mutex<BufWriter<UnixStream>>>> = OnceLock::new();

// =============================================================================
// Public API
// =============================================================================

/// Connect to the supervisor's control socket with exponential backoff retry.
///
/// Attempts up to `max_attempts` times:
///   - attempt 1:  waits `base_delay_ms`
///   - attempt 2:  waits `base_delay_ms * 2`
///   - ...capped at 1000ms per attempt
///
/// Returns `Ok(UnixStream)` on success, `Err(SocketConnectFailed)` after all
/// attempts are exhausted.
pub fn retry_connect(sock_path: &str, max_attempts: u32, base_delay_ms: u64) -> Result<UnixStream> {
    let mut delay_ms = base_delay_ms;

    for attempt in 1..=max_attempts {
        match UnixStream::connect(sock_path) {
            Ok(stream) => {
                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Info,
                    message: "connected to supervisor control socket",
                    component: Some("socket_writer"),
                    zone: None,
                    process: None,
                    context: Some(serde_json::json!({
                        "path": sock_path,
                        "attempt": attempt
                    })),
                });
                return Ok(stream);
            }
            Err(e) => {
                if attempt == max_attempts {
                    return Err(NovaBusError::SocketConnectFailed {
                        path: sock_path.to_owned(),
                        reason: format!("all {} attempts exhausted: {}", max_attempts, e),
                    });
                }
                // Log once at start and every 5 attempts to avoid spam
                if attempt == 1 || attempt % 5 == 0 {
                    let (ts, ts_ns) = nova_bus_log::now_timestamps();
                    nova_bus_log::write_log(LogEntry {
                        timestamp: ts,
                        timestamp_ns: ts_ns,
                        level: Level::Warn,
                        message: "control socket not ready, retrying",
                        component: Some("socket_writer"),
                        zone: None,
                        process: None,
                        context: Some(serde_json::json!({
                            "path": sock_path,
                            "attempt": attempt,
                            "next_retry_ms": delay_ms
                        })),
                    });
                }
                std::thread::sleep(Duration::from_millis(delay_ms));
                delay_ms = (delay_ms * 2).min(1000); // exponential backoff, cap 1s
            }
        }
    }

    unreachable!("loop always exits via return inside the body")
}

/// Initialise the global control socket writer from a connected `UnixStream`.
///
/// Splits the stream into a write half (stored in the global) and a read half
/// (returned to the caller as a `BufReader` for the handshake phase).
///
/// Must be called once, before any `send_control_msg()` calls.
/// Subsequent calls are silently ignored (OnceLock semantics).
pub fn init_control_socket(stream: UnixStream) -> Result<BufReader<UnixStream>> {
    // Clone gives two independent file descriptors on the same socket.
    let write_stream = stream.try_clone().map_err(|e| NovaBusError::SocketConnectFailed {
        path: "<cloned fd>".to_owned(),
        reason: format!("try_clone failed: {}", e),
    })?;

    // Store the write half in the global.
    let writer = Arc::new(Mutex::new(BufWriter::new(write_stream)));
    let _ = CONTROL_WRITER.set(Arc::clone(&writer));

    // Return read half for handshake (connect.rs reads PERMISSION/READY from it).
    Ok(BufReader::new(stream))
}

/// Spawn the background deadman-switch + runtime-message thread.
///
/// Reads supervisor messages after the READY handshake:
///   PERMISSION_UPDATE {zone} {level}  → updates PermissionCache
///   ZONE_EXPIRED {zone}               → sets NoAccess in PermissionCache
///   SHUTDOWN                          → exits cleanly (code 0)
///   EOF / connection error            → exits with code 1 (supervisor died)
///
/// Call this AFTER the READY handshake in connect.rs.
pub fn spawn_deadman_thread(reader: BufReader<UnixStream>) {
    std::thread::Builder::new()
        .name("nova_bus_deadman".into())
        .spawn(move || run_deadman(reader))
        .expect("failed to spawn nova_bus_deadman thread");
}

/// Send one newline-terminated control message to the supervisor.
///
/// Thread-safe: acquires the global Mutex, writes the line, flushes.
/// Errors are logged to stderr rather than propagated — control messages
/// are best-effort during shutdown. If the socket is not yet initialised,
/// falls back to eprintln! so the message is not silently lost.
pub fn send_control_msg(msg: &str) {
    match CONTROL_WRITER.get() {
        Some(arc) => match arc.lock() {
            Ok(mut w) => {
                let _ = writeln!(w, "{}", msg);
                let _ = w.flush();
            }
            Err(poisoned) => {
                // Mutex poisoned: a thread panicked while holding the lock.
                // Recover the guard and try anyway.
                let mut w = poisoned.into_inner();
                let _ = writeln!(w, "{}", msg);
                let _ = w.flush();
            }
        },
        None => {
            // send_control_msg called before connect() — programming error.
            eprintln!("[novabus] WARN: send_control_msg before connect(): {}", msg);
        }
    }
}

// =============================================================================
// Internal: deadman thread body
// =============================================================================

fn run_deadman(reader: BufReader<UnixStream>) {
    use std::io::ErrorKind;

    for line_result in reader.lines() {
        match line_result {
            Ok(line) => {
                handle_runtime_message(line.trim());
            }
            Err(e) => {
                match e.kind() {
                    // Transient: socket set non-blocking elsewhere, or signal interrupted.
                    // These are not real disconnects — keep looping.
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted => {
                        continue;
                    }
                    // All other errors (ConnectionReset, UnexpectedEof, BrokenPipe, etc.)
                    // mean the supervisor is gone. Fall through to exit below.
                    _ => break,
                }
            }
        }
    }

    // Socket closed (EOF) or unrecoverable error → supervisor is dead.
    let (ts, ts_ns) = nova_bus_log::now_timestamps();
    nova_bus_log::write_log(LogEntry {
        timestamp: ts,
        timestamp_ns: ts_ns,
        level: Level::Error,
        message: "Lost connection to NovaSupervisor (socket closed). Deadman switch triggered.",
        component: Some("deadman"),
        zone: None,
        process: None,
        context: None,
    });

    std::process::exit(1);
}

fn handle_runtime_message(line: &str) {
    if line.is_empty() {
        return;
    }

    if line == "SHUTDOWN" {
        let (ts, ts_ns) = nova_bus_log::now_timestamps();
        nova_bus_log::write_log(LogEntry {
            timestamp: ts,
            timestamp_ns: ts_ns,
            level: Level::Info,
            message: "SHUTDOWN received from supervisor — clean exit",
            component: Some("deadman"),
            zone: None,
            process: None,
            context: None,
        });
        std::process::exit(0);
    }

    let parts: Vec<&str> = line.splitn(5, ' ').collect();
    if parts.is_empty() {
        return;
    }

    // All state updates go through the ProcessState permission cache.
    let state = match crate::client_state::ProcessState::get_if_initialized() {
        Some(s) => s,
        None => return, // Not yet connected — ignore
    };

    match parts[0] {
        "PERMISSION_UPDATE" if parts.len() == 3 => {
            if let Some(perm) = parse_permission(parts[2]) {
                state.permissions.update(parts[1], perm);
            }
        }
        "ZONE_EXPIRED" if parts.len() == 2 => {
            state.permissions.update(parts[1], Permission::NoAccess);
            let (ts, ts_ns) = nova_bus_log::now_timestamps();
            nova_bus_log::write_log(LogEntry {
                timestamp: ts,
                timestamp_ns: ts_ns,
                level: Level::Info,
                message: "zone expired — access revoked",
                component: Some("deadman"),
                zone: Some(parts[1]),
                process: None,
                context: None,
            });
        }
        _ => {
            // Unknown runtime message — log at trace level and ignore.
            let (ts, ts_ns) = nova_bus_log::now_timestamps();
            nova_bus_log::write_log(LogEntry {
                timestamp: ts,
                timestamp_ns: ts_ns,
                level: Level::Warn,
                message: "unrecognised runtime message from supervisor",
                component: Some("deadman"),
                zone: None,
                process: None,
                context: Some(serde_json::json!({ "line": line })),
            });
        }
    }
}

fn parse_permission(s: &str) -> Option<Permission> {
    match s {
        "read_write" => Some(Permission::ReadWrite),
        "read_only"  => Some(Permission::ReadOnly),
        "write_only" => Some(Permission::WriteOnly),
        "fake_data"  => Some(Permission::FakeData),
        "deny"       => Some(Permission::Deny),
        "no_access"  => Some(Permission::NoAccess),
        _            => None,
    }
}