// =============================================================================
// nova_bus_client/src/connect.rs
// =============================================================================
//
// Control-plane handshake over Unix socket (supervisor → process):
//
//   Client sends:   REGISTER {name}\n
//   Supervisor replies (one per line until READY):
//     PERMISSION {zone} {level}
//     WRITE_GRANTED {zone} {addr} {size}
//     READ_GRANTED  {zone} {addr} {size}
//     WRITE_DENIED  {zone} {reason}
//     READ_DENIED   {zone} {reason}
//     READY
//
// After READY, the background deadman thread takes over the read half of the
// socket, watching for runtime messages (PERMISSION_UPDATE, ZONE_EXPIRED,
// SHUTDOWN) and triggering exit(1) on supervisor disconnect.
//
// WHY UNIX SOCKET INSTEAD OF STDIO:
//   Using stdout/stdin for control messages hijacks those streams from the
//   developer's application (logs, TUI, REST responses, etc.).
//   A dedicated Unix socket keeps the control plane entirely separate:
//     - Developer's app: stdin/stdout completely free
//     - IPC data plane:  iceoryx2 shared memory (unchanged)
//     - Control plane:   /tmp/novabus_ctrl_{PROJECT}.sock
// =============================================================================

use std::env;

use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::logging::nova_bus_log::{self, Level, LogEntry};
use nova_bus_core::types::Permission;
use std::io::Read;

use crate::client_state::ProcessState;
use crate::socket_writer;

// Retry parameters for the initial socket connection.
// 20 attempts × exponential backoff (50ms → 1000ms) ≈ up to ~12 seconds total.
const CONNECT_MAX_ATTEMPTS: u32 = 20;
const CONNECT_BASE_DELAY_MS: u64 = 50;

/// Connect this process to NovaSupervisor via the Unix control socket.
///
/// Steps:
///   1. Determine the socket path from NOVA_BUS_PROJECT_NAME env var.
///   2. Connect with retry + exponential backoff.
///   3. Send REGISTER {name}.
///   4. Initialise the global ProcessState (creates iceoryx2 Node).
///   5. Read PERMISSION / WRITE_GRANTED / READ_GRANTED lines until READY.
///   6. Spawn the background deadman thread (watches socket for EOF/SHUTDOWN).
pub fn connect_process(name: &str) -> Result<()> {
    // ── 1. Resolve socket path ────────────────────────────────────────────────
    let project_name = env::var("NOVA_BUS_PROJECT_NAME").map_err(|_| {
        NovaBusError::Internal {
            context: "NOVA_BUS_PROJECT_NAME env var not set. \
                      Set via: export NOVA_BUS_PROJECT_NAME=my_project"
                .into(),
        }
    })?;

    let sock_path = format!("/tmp/novabus_ctrl_{}.sock", project_name);

    // ── 2. Connect with retry ─────────────────────────────────────────────────
    let stream = socket_writer::retry_connect(&sock_path, CONNECT_MAX_ATTEMPTS, CONNECT_BASE_DELAY_MS)?;

    // ── 3. Init global writer + get read half for handshake ───────────────────
    let mut reader = socket_writer::init_control_socket(stream)?;

    // ── 4. Announce ourselves ─────────────────────────────────────────────────
    // send_control_msg() is now safe to call: the writer is initialised above.
    socket_writer::send_control_msg(&format!("REGISTER {}", name));

    // ── 5. Initialise ProcessState (creates iceoryx2 Node) ───────────────────
    ProcessState::init(name)?;

    // ── 6. PHASE 1: Read handshake lines until READY ──────────────────────────
    use std::io::BufRead;
    let mut lines = reader.by_ref().lines();

    while let Some(Ok(line)) = lines.next() {
        let l = line.trim().to_owned();

        if l == "READY" {
            break; // Handshake complete.
        }

        let parts: Vec<&str> = l.splitn(5, ' ').collect();
        if parts.is_empty() {
            continue;
        }

        match parts[0] {
            "PERMISSION" if parts.len() == 3 => {
                if let Some(perm) = parse_permission(parts[2]) {
                    ProcessState::get().permissions.update(parts[1], perm);
                }
            }

            "WRITE_GRANTED" if parts.len() >= 4 => {
                let zone    = parts[1];
                let address = parts[2];
                let size    = parts.get(3).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);

                ProcessState::get().permissions.update(zone, Permission::ReadWrite);

                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Info,
                    message: "write access granted by supervisor",
                    component: Some("connect"),
                    zone: Some(zone),
                    process: Some(name),
                    context: Some(serde_json::json!({
                        "address": address,
                        "size_bytes": size
                    })),
                });
            }

            "READ_GRANTED" if parts.len() >= 4 => {
                let zone    = parts[1];
                let address = parts[2];
                let size    = parts.get(3).and_then(|s| s.parse::<usize>().ok()).unwrap_or(0);

                // Don't downgrade ReadWrite → ReadOnly
                let current = ProcessState::get().permissions.get(zone);
                if current == Permission::Deny {
                    ProcessState::get().permissions.update(zone, Permission::ReadOnly);
                }

                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Info,
                    message: "read access granted by supervisor",
                    component: Some("connect"),
                    zone: Some(zone),
                    process: Some(name),
                    context: Some(serde_json::json!({
                        "address": address,
                        "size_bytes": size
                    })),
                });
            }

            "WRITE_DENIED" if parts.len() >= 3 => {
                let zone   = parts[1];
                let reason = parts.get(2).unwrap_or(&"unknown");
                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Warn,
                    message: "write denied by supervisor",
                    component: Some("connect"),
                    zone: Some(zone),
                    process: Some(name),
                    context: Some(serde_json::json!({ "reason": reason })),
                });
            }

            "READ_DENIED" if parts.len() >= 3 => {
                let zone   = parts[1];
                let reason = parts.get(2).unwrap_or(&"unknown");
                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Warn,
                    message: "read denied by supervisor",
                    component: Some("connect"),
                    zone: Some(zone),
                    process: Some(name),
                    context: Some(serde_json::json!({ "reason": reason })),
                });
            }

            "SHUTDOWN" => {
                return Err(NovaBusError::Internal {
                    context: "SHUTDOWN received during handshake".into(),
                });
            }

            // These arrive at runtime, not during handshake — ignore here.
            "ZONE_CREATED" | "ZONE_EXPIRED" | "PERMISSION_UPDATE" => {}

            _ => {
                let (ts, ts_ns) = nova_bus_log::now_timestamps();
                nova_bus_log::write_log(LogEntry {
                    timestamp: ts,
                    timestamp_ns: ts_ns,
                    level: Level::Warn,
                    message: "unrecognised handshake line from supervisor",
                    component: Some("connect"),
                    zone: None,
                    process: Some(name),
                    context: Some(serde_json::json!({ "line": l })),
                });
            }
        }
    }

    // ── 7. Log successful connection ──────────────────────────────────────────
    let (ts, ts_ns) = nova_bus_log::now_timestamps();
    nova_bus_log::write_log(LogEntry {
        timestamp: ts,
        timestamp_ns: ts_ns,
        level: Level::Info,
        message: "Process connected to NovaBus",
        component: Some("connect"),
        zone: None,
        process: Some(name),
        context: None,
    });

    // ── 8. PHASE 2: Hand reader to deadman thread ─────────────────────────────
    // `reader` is moved into the thread. From this point forward all runtime
    // messages (PERMISSION_UPDATE, ZONE_EXPIRED, SHUTDOWN) are handled there.
    // If the socket closes for any reason, the thread calls process::exit(1).
    //
    // Note: we need to reconstruct the reader from the remaining stream.
    // BufReader::into_inner() gives back the UnixStream for the thread.
    let inner_stream = reader.into_inner();
    let new_reader = std::io::BufReader::new(inner_stream);
    socket_writer::spawn_deadman_thread(new_reader);

    // ── 9. Auto-report "Initializing" to Supervisor ───────────────────────────
    // Tell the supervisor that we connected successfully, but we are starting
    // our internal setup (opening zones, loading ML models, etc.)
    crate::status::set_process_status(nova_bus_core::types::ProcessStatus::Initializing);

    Ok(())
}

// ── Internal helper ───────────────────────────────────────────────────────────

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