// =============================================================================
// nova_bus_client/src/zone_ops.rs
// =============================================================================

use std::time::{Instant, Duration};

use nova_bus_core::error::{NovaBusError, Result};
use nova_bus_core::transport::publisher_handle::PublisherHandle;
use nova_bus_core::transport::subscriber_handle::SubscriberHandle;
use crate::client_state::ProcessState;
use crate::write_handle::WriteHandle;
use crate::read_handle::ReadHandle;
use nova_bus_core::transport::subscriber_handle::ReceiveStrategy;

/// Wait until a dependency zone is created and ready.
pub fn zone_wait_until_ready(zone_name: &str, timeout_ms: u64) -> Result<()> {
    let state = ProcessState::get();
    let start = Instant::now();
    let timeout = Duration::from_millis(timeout_ms);

    loop {
        let svc_name = state.node.service_name_for_zone(zone_name)?;

        if state.node.node().service_builder(&svc_name)
            .publish_subscribe::<[u8]>()
            .open()
            .is_ok()
        {
            return Ok(());
        }

        if start.elapsed() >= timeout {
            return Err(NovaBusError::ZoneNotFound {
                zone: zone_name.to_owned(),
            });
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Open a zone for writing.
/// Zone must already exist — created by the CLI/manager.
///
/// CHANGE 6: passes expected_write_interval_ms from zone registry to
/// WriteHandle so the stall watcher thread knows the expected cadence.
pub fn open_write(zone_name: &str, max_payload_size: usize) -> Result<WriteHandle> {
    let state = ProcessState::get();

    // Look up the expected write interval from the local zone registry.
    // For client processes that don't manage zones, this will be None.
    // Note: PublisherHandle::create now takes a blackboard flag (Change 3).
    // Clients opening a write handle always use blackboard: false — the
    // blackboard flag is a service-level property set at creation time by
    // the manager; clients just open whatever service already exists.
    let pub_handle = PublisherHandle::create(&state.node, zone_name, max_payload_size, false)?;

    // Stall detection: look up the expected interval for this zone.
    // The client doesn't have zone configs, so we use None (disabled) here.
    // If you want per-zone stall config on the client side, pass it through
    // nova_bus_open_write_zone() from the C API or a config lookup.
    let expected_interval_ms: Option<u64> = None;

    Ok(WriteHandle::new(pub_handle, zone_name.to_owned(), expected_interval_ms))
}

/// Open a zone for reading.
/// Zone must already exist — created by the CLI/manager.
pub fn open_read(zone_name: &str) -> Result<ReadHandle> {
    let state = ProcessState::get();
    let sub_handle = SubscriberHandle::create(&state.node, zone_name)?;
    Ok(ReadHandle::new(sub_handle, zone_name.to_owned()))
}

pub fn open_read_with_strategy(zone_name: &str, strategy: ReceiveStrategy) -> Result<ReadHandle> {
    let state = ProcessState::get();
    let sub_handle = SubscriberHandle::create_with_strategy(&state.node, zone_name, strategy)?;
    Ok(ReadHandle::new(sub_handle, zone_name.to_owned()))
}