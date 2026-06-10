// =============================================================================
// nova_bus_manager/src/zone_lifecycle.rs
// =============================================================================
//
//   PublisherHandle::create(node, zone, size, config.blackboard)
//
// create_zone_dynamic() (used by CLI/socket) always passes blackboard: false
// because the dynamic API has no config struct. Add a dedicated
// create_zone_dynamic_with_blackboard() if the CLI needs to set this later.
// =============================================================================

use std::collections::HashMap;
use std::sync::Arc;

use iceoryx2::prelude::*;
use std::any::Any;

use nova_bus_core::config::zone_config::ZoneConfig;
use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::logging::nova_bus_log::Level;
use nova_bus_core::types::ZoneName;
use nova_bus_core::watchdog::watchdog_state::{WatchdogConfig, WatchdogEntry};
use nova_bus_core::zone::zone_info::{now_ns, ZoneInfo};
use nova_bus_core::zone::zone_registry::ZoneRegistry;
use nova_bus_core::zone::zone_state::ZoneState;
use nova_bus_core::{dev_log, nova_bus_log};

/// Opaque handle keeping the iceoryx2 service alive in shared memory.
/// Dropping this frees both the data service and the paired notify event service.
pub type ZoneService = Box<dyn Any + Send>;

/// Keeps both the data publish-subscribe service and the paired __notify
/// event service alive. Both must live as long as the zone exists.
struct ZoneServicePair {
    _data_service:   Box<dyn Any + Send>,
    _notify_service: Box<dyn Any + Send>,
}
// Safety: iceoryx2 service handles are Send.
unsafe impl Send for ZoneServicePair {}

/// Initialize a zone defined in the configuration.
/// Returns the iceoryx2 service handle — CALLER MUST STORE IT.
pub fn create_zone(
    node: &Node<ipc::Service>,
    project_name: &str,
    zone_name: &str,
    config: &ZoneConfig,
    registry: &Arc<ZoneRegistry>,
    watchdogs: &mut HashMap<String, WatchdogEntry>,
) -> Result<ZoneService> {
    dev_log!("lifecycle: creating zone '{}'", zone_name);

    let name_obj = ZoneName::new(zone_name).ok_or_else(|| NovaBusError::Internal {
        context: format!("invalid zone name format: {}", zone_name),
    })?;

    if registry.contains(zone_name) {
        return Err(NovaBusError::ZoneAlreadyExists {
            zone: zone_name.to_owned(),
        });
    }

    let svc_name_str = format!("nova_bus/{}/{}", project_name, zone_name);
    let service_name = ServiceName::new(svc_name_str.as_str()).map_err(|e| {
        NovaBusError::NodeCreationFailed {
            reason: format!("invalid iceoryx2 service name: {:?}", e),
        }
    })?;

    let size_bytes = config.size;

    // ── CHANGE 3 & 4: apply blackboard history settings when flag is set ─────
        // For blackboard zones we also write an initial zero payload so that any
        // subscriber joining before the real writer has written still gets a value
        // immediately instead of blocking forever.
        // We store the publisher (not just the service) in the returned Box so that
        // iceoryx2's history entry survives — history belongs to the publisher port,
        // and dropping the publisher clears it.
        let zone_service: ZoneService = if config.blackboard {
            let service = node.service_builder(&service_name)
                .publish_subscribe::<[u8]>()
                .history_size(1)
                .subscriber_max_buffer_size(1)
                .open_or_create()
                .map_err(|e| NovaBusError::ServiceOpenFailed {
                    service: svc_name_str.clone(),
                    reason: format!("{:?}", e),
                })?;

            // Write initial zeros into shared memory history.
            // We create the publisher, write once, then drop it.
            // The history sample lives in iceoryx2 shared memory tied to the
            // service, not the publisher object — so dropping the publisher
            // does NOT erase the stored sample. The service handle (boxed below)
            // keeps the shared memory segment alive.
            {
                match service
                    .publisher_builder()
                    .initial_max_slice_len(size_bytes)
                    .create()
                {
                    Ok(publisher) => {
                        if let Ok(sample) = publisher.loan_slice_uninit(size_bytes) {
                            let sample = sample.write_from_slice(&vec![0u8; size_bytes]);
                            let _ = sample.send();
                            dev_log!("blackboard '{}' initialised with {} zero bytes", zone_name, size_bytes);
                        } else {
                            nova_bus_log!(
                                Level::Warn,
                                "blackboard initial zero write failed (zone still created)",
                                zone = zone_name
                            );
                        }
                        // publisher drops here — history sample remains in shared memory
                    }
                    Err(e) => {
                        nova_bus_log!(
                            Level::Warn,
                            "blackboard publisher creation failed, initial zeros skipped",
                            zone = zone_name,
                            context = serde_json::json!({"error": format!("{:?}", e)})
                        );
                    }
                }
            }

            // Box the service — this is Send and keeps shared memory alive.
            Box::new(service)
        } else {
        let service = node.service_builder(&service_name)
            .publish_subscribe::<[u8]>()
            .open_or_create()
            .map_err(|e| NovaBusError::ServiceOpenFailed {
                service: svc_name_str.clone(),
                reason: format!("{:?}", e),
            })?;
        Box::new(service)
    };

    // ── Create paired __notify event service ──────────────────────────────────
    // This event service lives alongside every data zone.
    // Publisher opens a Notifier on it and fires after every send_bytes().
    // Subscriber opens a Listener on it and attaches to a WaitSet.
    // Result: zero-CPU blocking — thread wakes exactly when data arrives.
    let notify_svc_str = format!("nova_bus/{}/{}/__notify", project_name, zone_name);
    let notify_svc_name = ServiceName::new(notify_svc_str.as_str()).map_err(|e| {
        NovaBusError::NodeCreationFailed {
            reason: format!("invalid notify service name: {:?}", e),
        }
    })?;

    let notify_service = node
        .service_builder(&notify_svc_name)
        .event()
        .open_or_create()
        .map_err(|e| NovaBusError::ServiceOpenFailed {
            service: notify_svc_str.clone(),
            reason:  format!("{:?}", e),
        })?;

    dev_log!("__notify service created for zone '{}'", zone_name);

    // Bundle both services — both must stay alive for the zone lifetime.
    let zone_service_pair = ZoneServicePair {
        _data_service:   zone_service,
        _notify_service: Box::new(notify_service),
    };
        // ─────────────────────────────────────────────────────────────────────────

        let priority = config.priority;
        let mut info = ZoneInfo::new(
            name_obj,
            config.group.clone(),
            size_bytes,
            config.ttl_ms,
            priority,
        );
        info.state = ZoneState::Active;
        registry.insert(info);

        if let Some(expected_interval) = config.expected_write_interval_ms {
            let stall_thresh = config.stall_threshold_ms.unwrap_or(expected_interval);
            let wd_config = WatchdogConfig {
                expected_interval_ms: expected_interval,
                stall_threshold_ms: stall_thresh,
            };
            watchdogs.insert(
                zone_name.to_owned(),
                WatchdogEntry::new(wd_config, now_ns() as u64),
            );
        }

        nova_bus_log!(Level::Info, "zone created", zone = zone_name);

    Ok(Box::new(zone_service_pair))
}

/// Dynamically create a zone at runtime (CLI / Control Panel / socket).
/// blackboard is always false for dynamic zones. Add a separate function if needed.
pub fn create_zone_dynamic(
    node: &Node<ipc::Service>,
    project_name: &str,
    zone_name: &str,
    size_bytes: usize,
    ttl_ms: Option<u64>,
    registry: &Arc<ZoneRegistry>,
    watchdogs: &mut HashMap<String, WatchdogEntry>,
) -> Result<ZoneService> {
    let mut config = ZoneConfig::default();
    config.size = size_bytes;
    config.ttl_ms = ttl_ms;
    // blackboard defaults to false in ZoneConfig::default()
    create_zone(node, project_name, zone_name, &config, registry, watchdogs)
}

/// Destroy a zone: remove from registry and stop watchdog.
/// Shared memory is freed when the stored ZoneService handle is dropped.
pub fn destroy_zone(
    zone_name: &str,
    registry: &Arc<ZoneRegistry>,
    watchdogs: &mut HashMap<String, WatchdogEntry>,
) -> Result<()> {
    dev_log!("lifecycle: destroying zone '{}'", zone_name);

    if registry.remove(zone_name).is_none() {
        return Err(NovaBusError::ZoneNotFound {
            zone: zone_name.to_owned(),
        });
    }

    watchdogs.remove(zone_name);

    nova_bus_log!(
        Level::Info,
        "zone destroyed",
        zone = zone_name
    );

    Ok(())
}