// =============================================================================
// nova_bus_manager/src/stdio_protocol.rs
// =============================================================================
// Stdio protocol parser and writer for the NovaSupervisor ↔ Manager channel.
//
// Protocol overview (NovaSupervisor spec):
//
//   Supervisor → Manager (stdin lines):
//     CREATE {zone} {size_bytes} {ttl_ms|null}
//     CREATE_ZONE {zone} {json_blob}
//     DESTROY {zone}
//     PERMISSION_UPDATE {process} {zone} {permission}
//     GET_METRICS
//     SHUTDOWN
//     REGISTER_CLIENT {process}
//     LIST_CLIENTS
//
//   Manager → Supervisor (stdout lines):
//     READY
//     ADDRESS {zone} {size_bytes}
//     ALL_ADDRESSES_SENT
//     ZONE_CREATED {zone} {size_bytes}
//     ZONE_EXPIRED {zone}
//     METRICS {json_blob}
//     HEALTH_OK
//     HEALTH_FAIL {zone} {reason}
//
// Each line is newline-terminated.  No framing beyond newlines.
// Fields are space-separated.  The last field may contain spaces .
// =============================================================================

use std::io::{self, Write};

use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::types::Permission;

// ── Inbound commands ──────────────────────────────────────────────────────────

/// Commands received from NovaSupervisor on stdin.
#[derive(Debug)]
pub enum Command {
    /// Create a new zone with the given parameters.
    Create {
        zone: String,
        size_bytes: usize,
        ttl_ms: Option<u64>,
    },

    /// Create a zone dynamically with full configuration via JSON
    CreateZone {
        zone: String,
        config: nova_bus_core::config::zone_config::ZoneConfig,
    },

    /// Destroy an existing zone.
    Destroy { zone: String },

    /// Update the permission for `process` on `zone`.
    PermissionUpdate {
        process: String,
        zone: String,
        permission: Permission,
    },

    /// Request a metrics dump.
    GetMetrics,

    /// Supervisor informs manager a client registered on the control socket.
    ClientRegistered { process: String },

    /// Supervisor requests list of known registered clients.
    ListClients,

    /// Graceful shutdown.
    Shutdown,
}

/// Parse one stdin line into a `Command`.
pub fn read_command(line: &str) -> Result<Command> {
    let line = line.trim();
    if line.is_empty() {
        return Err(NovaBusError::MalformedProtocolMessage { line: line.to_owned() });
    }

    // Isolate the verb from the rest of the line
    let (verb, rest) = match line.split_once(' ') {
        Some((v, r)) => (v, r.trim_start()),
        None => (line, ""),
    };

    match verb.to_uppercase().as_str() {
        "CREATE_ZONE" => {
            // Split into exactly 2 parts: zone and the json_blob
            let mut parts = rest.splitn(2, ' ');
            let zone = next_token(&mut parts, line, "zone")?;
            let json_str = next_token(&mut parts, line, "json_blob")?;
            
            // Safe parsing: If JSON is bad, it returns an Error instead of crashing
            let config = serde_json::from_str(json_str.trim()).map_err(|e| {
                NovaBusError::MalformedProtocolMessage { 
                    line: format!("Invalid JSON config for {}: {}", zone, e) 
                }
            })?;

            Ok(Command::CreateZone { zone, config })
        }

        "CREATE" => {
            let mut parts = rest.split_whitespace();
            let zone      = next_token(&mut parts, line, "zone")?;
            let size_str  = next_token(&mut parts, line, "size_bytes")?;
            let ttl_str   = next_token(&mut parts, line, "ttl_ms")?;

            let size_bytes = size_str.parse::<usize>().map_err(|_| {
                NovaBusError::MalformedProtocolMessage { line: line.to_owned() }
            })?;

            let ttl_ms = if ttl_str == "null" {
                None
            } else {
                Some(ttl_str.parse::<u64>().map_err(|_| {
                    NovaBusError::MalformedProtocolMessage { line: line.to_owned() }
                })?)
            };

            Ok(Command::Create { zone, size_bytes, ttl_ms })
        }

        "DESTROY" => {
            let mut parts = rest.split_whitespace();
            let zone = next_token(&mut parts, line, "zone")?;
            Ok(Command::Destroy { zone })
        }

        "PERMISSION_UPDATE" => {
            let mut parts = rest.split_whitespace();
            let process     = next_token(&mut parts, line, "process")?;
            let zone        = next_token(&mut parts, line, "zone")?;
            let perm_str    = next_token(&mut parts, line, "permission")?;

            let permission = parse_permission(&perm_str).ok_or_else(|| {
                NovaBusError::MalformedProtocolMessage { line: line.to_owned() }
            })?;

            Ok(Command::PermissionUpdate { process, zone, permission })
        }

        "GET_METRICS"       => Ok(Command::GetMetrics),
        "REGISTER_CLIENT"   => {
            let mut parts = rest.split_whitespace();
            let process = next_token(&mut parts, line, "process")?;
            Ok(Command::ClientRegistered { process })
        }
        "LIST_CLIENTS"      => Ok(Command::ListClients),
        "SHUTDOWN"          => Ok(Command::Shutdown),

        _ => Err(NovaBusError::MalformedProtocolMessage { line: line.to_owned() }),
    }
}

// ── Outbound responses ────────────────────────────────────────────────────────

/// Responses written by the manager to stdout.
#[allow(dead_code)]
pub enum Response {
    /// Manager fully initialised; event loop running.
    Ready,

    /// Zone address announcement (sent for each zone after creation).
    Address { zone: String, size_bytes: usize },

    /// All initial zone addresses have been sent.
    AllAddressesSent,

    /// Dynamic zone created successfully.
    ZoneCreated { zone: String, size_bytes: usize },

    /// A zone's TTL elapsed and it was destroyed.
    ZoneExpired { zone: String },

    /// Metrics JSON blob.
    Metrics { data: serde_json::Value },

    /// Permission was updated — supervisor must forward to the target client process.
    PermissionUpdated {
        process: String,
        zone: String,
        permission: Permission,
    },

    /// Zone was expired/destroyed — supervisor must forward to ALL client processes.
    ZoneExpiredBroadcast { zone: String },

    /// All zones healthy.
    HealthOk,

    /// A zone is stalled.
    HealthFail { zone: String, reason: String },

    /// Acknowledgement of a client registration.
    ClientAck { process: String },

    /// List of currently registered client processes.
    ClientList { processes: Vec<String> },
}

/// Write one response line to stdout.
///
/// Uses stdout directly (not BufWriter) so each response is immediately
/// visible to NovaSupervisor, which reads line by line.
pub fn write_response(response: &Response) -> Result<()> {
    let line = format_response(response);
    let stdout = io::stdout();
    let mut handle = stdout.lock();
    writeln!(handle, "{}", line).map_err(|e| NovaBusError::StdoutWriteFailed {
        reason: e.to_string(),
    })?;
    // Flush immediately — NovaSupervisor is waiting for these lines.
    handle.flush().map_err(|e| NovaBusError::StdoutWriteFailed {
        reason: e.to_string(),
    })
}

/// Format a `Response` into the protocol string.
fn format_response(response: &Response) -> String {
    match response {
        Response::Ready => "READY".to_owned(),

        Response::Address { zone, size_bytes } => {
            format!("ADDRESS {zone} {size_bytes}")
        }

        Response::AllAddressesSent => "ALL_ADDRESSES_SENT".to_owned(),

        Response::ZoneCreated { zone, size_bytes } => {
            format!("ZONE_CREATED {zone} {size_bytes}")
        }

        Response::ZoneExpired { zone } => {
            format!("ZONE_EXPIRED {zone}")
        }

        Response::Metrics { data } => {
            // Compact JSON, no newlines inside (whole blob on one line).
            let json = serde_json::to_string(data).unwrap_or_else(|_| "{}".to_owned());
            format!("METRICS {json}")
        }

        Response::PermissionUpdated { process, zone, permission } => {
            let perm_str = match permission {
                Permission::ReadWrite  => "read_write",
                Permission::ReadOnly   => "read_only",
                Permission::WriteOnly  => "write_only",
                Permission::FakeData   => "fake_data",
                Permission::Deny       => "deny",
                Permission::NoAccess   => "no_access",
            };
            format!("PERMISSION_UPDATED {process} {zone} {perm_str}")
        }

        Response::ZoneExpiredBroadcast { zone } => {
            format!("ZONE_EXPIRED_BROADCAST {zone}")
        }

        Response::HealthOk => "HEALTH_OK".to_owned(),

        Response::HealthFail { zone, reason } => {
            format!("HEALTH_FAIL {zone} {reason}")
        }
        Response::ClientAck { process } => {
            format!("CLIENT_ACK {process}")
        }

        Response::ClientList { processes } => {
            let list = processes.join(",");
            format!("CLIENT_LIST {list}")
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// Pull the next whitespace-delimited token from `parts`.
/// Returns `Err(MalformedProtocolMessage)` if the token is missing.
fn next_token<'a>(
    parts: &mut impl Iterator<Item = &'a str>,
    line: &str,
    _field_name: &str, // kept for debug; not in error message (avoid heap alloc)
) -> Result<String> {
    parts
        .next()
        .map(|s| s.to_owned())
        .ok_or_else(|| NovaBusError::MalformedProtocolMessage { line: line.to_owned() })
}

/// Parse a permission string into a `Permission` enum variant.
/// Returns `None` on unrecognised strings.
fn parse_permission(s: &str) -> Option<Permission> {
    match s {
        "read_write"  => Some(Permission::ReadWrite),
        "read_only"   => Some(Permission::ReadOnly),
        "write_only"  => Some(Permission::WriteOnly),
        "fake_data"   => Some(Permission::FakeData),
        "deny"        => Some(Permission::Deny),
        "no_access"   => Some(Permission::NoAccess),
        _             => None,
    }
}