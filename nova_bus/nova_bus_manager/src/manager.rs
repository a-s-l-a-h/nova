// =============================================================================
// nova_bus_manager/src/manager.rs
// =============================================================================
// Standalone Manager Event Loop (Strictly Supervisor-Led)
// =============================================================================

use std::collections::HashMap;
use std::io::BufRead;
use std::sync::Arc;

use parking_lot::RwLock;

use nova_bus_core::config::nova_bus_config::NovaBusConfig;
use nova_bus_core::config::permission_config::PermissionMap;
use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::zone::zone_registry::ZoneRegistry;
use nova_bus_core::watchdog::watchdog_state::WatchdogEntry;
use nova_bus_core::{nova_bus_log, dev_log};

use crate::health_monitor;
use crate::metrics_reporter;
use crate::permission_enforcer;
use crate::stdio_protocol::{Command, Response, read_command, write_response};
use crate::zone_lifecycle::{self, ZoneService};

// ---------------------------------------------------------------------------
// run() - Main Entry Point
// ---------------------------------------------------------------------------

pub fn run(config: NovaBusConfig) -> Result<()> {
    use iceoryx2::prelude::*;

    nova_bus_log!(Level::Info, "creating iceoryx2 node");

    let node = NodeBuilder::new()
        .create::<ipc::Service>()
        .map_err(|e| NovaBusError::NodeCreationFailed {
            reason: format!("{e:?}"),
        })?;

    nova_bus_log!(Level::Info, "iceoryx2 node created");

    // Project lock — prevents two managers for same project.
    let project_name = config.nova_bus.resolved_project_name();
    let lock_name = format!("nova_bus/{}/__manager_lock", project_name);
    let lock_svc = ServiceName::new(&lock_name).unwrap();
    let _lock = node
        .service_builder(&lock_svc)
        .publish_subscribe::<[u8]>()
        .open_or_create()
        .map_err(|_| NovaBusError::Internal {
            context: format!("Project '{}' already running", project_name),
        })?
        .publisher_builder()
        .create()
        .map_err(|e| NovaBusError::Internal {
            context: format!(
                "Failed to get manager lock. A manager is already running. Error: {:?}", e
            ),
        })?;

    // Shared state arcs for background threads.
    let zone_registry = Arc::new(ZoneRegistry::new());
    let permissions_arc: Arc<RwLock<HashMap<String, PermissionMap>>> =
        Arc::new(RwLock::new(config.permissions.clone()));
    let watchdogs_arc: Arc<RwLock<HashMap<String, WatchdogEntry>>> =
        Arc::new(RwLock::new(HashMap::new()));

    let registry_for_health  = Arc::clone(&zone_registry);
    let watchdogs_for_health = Arc::clone(&watchdogs_arc);
    let registry_for_metrics = Arc::clone(&zone_registry);
    let metrics_interval_ms  = config.nova_bus.metrics_interval_ms;
    let metrics_enabled      = config.nova_bus.metrics_enabled;

    // Storage for live service handles.
    let mut zone_services: HashMap<String, ZoneService> = HashMap::new();
    let mut registered_clients: std::collections::HashSet<String> = std::collections::HashSet::new();

    // ── Initialize configured zones ──────────────────────────────────────
    nova_bus_log!(Level::Info, "initialising configured zones");

    let zone_configs: Vec<(String, nova_bus_core::config::zone_config::ZoneConfig)> =
        config.zones.clone().into_iter().collect();

    for (zone_name, zone_cfg) in &zone_configs {
        dev_log!("creating zone '{}'", zone_name);

        match zone_lifecycle::create_zone(
            &node,
            &project_name,
            zone_name,
            zone_cfg,
            &zone_registry,
            &mut watchdogs_arc.write(),
        ) {
            Ok(svc_handle) => {
                // Store the handle — this keeps shared memory alive
                zone_services.insert(zone_name.clone(), svc_handle);

                write_response(&Response::Address {
                    zone: zone_name.clone(),
                    size_bytes: zone_cfg.size,
                })?;
            }
            Err(e) => {
                nova_bus_log!(
                    Level::Error, "zone creation failed",
                    zone = zone_name.as_str(),
                    context = serde_json::json!({"error": e.to_string()})
                );
            }
        }
    }

    write_response(&Response::AllAddressesSent)?;
    nova_bus_log!(Level::Info, "all zones initialised");

    // ── Background threads ───────────────────────────────────────────────
    std::thread::Builder::new()
        .name("nova_bus_health".into())
        .spawn(move || health_monitor::run(registry_for_health, watchdogs_for_health))
        .expect("failed to spawn health monitor thread");

    if metrics_enabled {
        std::thread::Builder::new()
            .name("nova_bus_metrics".into())
            .spawn(move || metrics_reporter::run(registry_for_metrics, metrics_interval_ms))
            .expect("failed to spawn metrics reporter thread");
    }

    write_response(&Response::Ready)?;
    nova_bus_log!(Level::Info, "entering strictly stdio-driven event loop");

    // ── Main event loop (Blocks entirely on Supervisor via stdin) ────────
    let stdin = std::io::stdin();
    
    for line_result in stdin.lock().lines() {
        let line = match line_result {
            Ok(l) => l,
            Err(e) => {
                nova_bus_log!(Level::Error, "stdin read error (supervisor died?)",
                    context = serde_json::json!({"error": e.to_string()}));
                break;
            }
        };

        if line.trim().is_empty() { continue; }

        dev_log!("stdin command: {}", line);

        let command = match read_command(&line) {
            Ok(cmd) => cmd,
            Err(e) => {
                nova_bus_log!(Level::Warn, "malformed supervisor command",
                    context = serde_json::json!({"line": line, "error": e.to_string()}));
                continue;
            }
        };

        if matches!(command, Command::Shutdown) {
            nova_bus_log!(Level::Info, "SHUTDOWN received");
            break;
        }

        if let Err(e) = dispatch_supervisor_command(
                command,
                &node,
                &zone_registry,
                &permissions_arc,
                &watchdogs_arc,
                &mut zone_services,
                &mut registered_clients,
                &project_name,
        ) {
            nova_bus_log!(Level::Error, "command dispatch error",
                context = serde_json::json!({"error": e.to_string()}));
        }
    }

    nova_bus_log!(Level::Info, "shutting down — dropping all zone handles");
    drop(zone_services); // Frees all shared memory.
    Ok(())
}

// ---------------------------------------------------------------------------
// Supervisor stdin command dispatch
// ---------------------------------------------------------------------------

fn dispatch_supervisor_command(
    command: Command,
    node: &iceoryx2::prelude::Node<iceoryx2::prelude::ipc::Service>,
    zone_registry: &Arc<ZoneRegistry>,
    permissions: &Arc<RwLock<HashMap<String, PermissionMap>>>,
    watchdogs: &Arc<RwLock<HashMap<String, WatchdogEntry>>>,
    zone_services: &mut HashMap<String, ZoneService>,
    registered_clients: &mut std::collections::HashSet<String>,
    project_name: &str,
) -> Result<()> {
    match command {
        Command::CreateZone { zone, config } => {
            dev_log!("CREATE_ZONE zone='{}' config={:?}", zone, config);
            let svc = zone_lifecycle::create_zone(
                node, project_name, &zone, &config,
                zone_registry, &mut watchdogs.write(),
            )?;
            zone_services.insert(zone.clone(), svc); 
            write_response(&Response::ZoneCreated { zone, size_bytes: config.size })?;
        }
        Command::Create { zone, size_bytes, ttl_ms } => {
            dev_log!("CREATE zone='{}' size={} ttl={:?}", zone, size_bytes, ttl_ms);
            let svc = zone_lifecycle::create_zone_dynamic(
                node, project_name, &zone, size_bytes, ttl_ms,
                zone_registry, &mut watchdogs.write(),
            )?;
            zone_services.insert(zone.clone(), svc);
            write_response(&Response::ZoneCreated { zone, size_bytes })?;
        }

        Command::Destroy { zone } => {
            dev_log!("DESTROY zone='{}'", zone);
            write_response(&Response::ZoneExpiredBroadcast { zone: zone.clone() })?;
            std::thread::sleep(std::time::Duration::from_millis(5));
            zone_lifecycle::destroy_zone(&zone, zone_registry, &mut watchdogs.write())?;
            zone_services.remove(&zone); 
            write_response(&Response::ZoneExpired { zone })?;
        }

        Command::PermissionUpdate { process, zone, permission } => {
            dev_log!("PERMISSION_UPDATE proc='{}' zone='{}' perm={:?}", process, zone, permission);
            permission_enforcer::apply_update(
                &process, &zone, permission, &mut permissions.write(),
            );
            write_response(&Response::PermissionUpdated {
                process,
                zone,
                permission,
            })?;
        }

        Command::GetMetrics => {
            let zones: Vec<_> = zone_registry
                .all_zones()
                .iter()
                .map(|i| i.name.as_str().to_owned())
                .collect();
            write_response(&Response::Metrics {
                data: serde_json::json!({ "zones": zones }),
            })?;
        }

        Command::ClientRegistered { process } => {
            registered_clients.insert(process.clone());
            nova_bus_log!(Level::Info, "client registered",
                process = process.as_str(),
                component = "manager"
            );
            write_response(&Response::ClientAck { process })?;
        }

        Command::ListClients => {
            let list: Vec<String> = registered_clients.iter().cloned().collect();
            write_response(&Response::ClientList { processes: list })?;
        }

        Command::Shutdown => unreachable!("handled above"),
    }
    Ok(())
}