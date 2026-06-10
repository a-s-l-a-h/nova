// =============================================================================
// nova_bus_core/src/transport/publisher_handle.rs
// =============================================================================
// PublisherHandle wraps an iceoryx2 Publisher for one data zone.
//
// Every PublisherHandle also holds a paired Notifier on the zone's __notify
// event service. After every send_bytes(), the Notifier fires one event.
// This wakes any SubscriberHandle using EventDriven strategy (WaitSet+Listener)
// immediately — zero polling, zero CPU waste, zero latency overhead.
//
// If the __notify service cannot be opened (should not happen in normal operation),
// the Notifier is None and data still flows — subscribers fall back to NodeWait.
// =============================================================================

use iceoryx2::prelude::*;
use iceoryx2::port::publisher::Publisher;
use iceoryx2::port::notifier::Notifier;

use crate::error::{NovaBusError, Result};
use crate::transport::node_handle::NodeHandle;

pub struct PublisherHandle {
    inner:     Publisher<ipc::Service, [u8], ()>,
    /// Fires after every send_bytes() to wake paired Listeners instantly.
    notifier:  Option<Notifier<ipc::Service>>,
    zone_name: String,
}

impl PublisherHandle {
    /// Create a publisher for `zone`.
    ///
    /// # Parameters
    /// - `node`             — the process-level NodeHandle
    /// - `zone`             — zone name string
    /// - `max_payload_size` — maximum bytes per write
    /// - `blackboard`       — when true, configure history_size(1) so late
    ///                        subscribers immediately receive the last value
    pub fn create(
        node: &NodeHandle,
        zone: &str,
        max_payload_size: usize,
        blackboard: bool,
    ) -> Result<Self> {
        let svc_name = node.service_name_for_zone(zone)?;

        let service_builder = node
            .node()
            .service_builder(&svc_name)
            .publish_subscribe::<[u8]>();

        let service = if blackboard {
            service_builder
                .history_size(1)
                .subscriber_max_buffer_size(1)
                .open()
                .map_err(|e| NovaBusError::ServiceOpenFailed {
                    service: svc_name.as_str().to_owned(),
                    reason:  format!("{e:?}"),
                })?
        } else {
            service_builder
                .open()
                .map_err(|e| NovaBusError::ServiceOpenFailed {
                    service: svc_name.as_str().to_owned(),
                    reason:  format!("{e:?}"),
                })?
        };

        let inner = service
            .publisher_builder()
            .initial_max_slice_len(max_payload_size)
            .create()
            .map_err(|e| {
                let reason = format!("{e:?}");
                if reason.contains("ExceedsMaxSupportedPublishers")
                    || reason.contains("publisher limit")
                    || reason.contains("PublisherCountExceedsConnection")
                {
                    NovaBusError::WriterAlreadyExists { zone: zone.to_owned() }
                } else {
                    NovaBusError::PublisherCreationFailed {
                        service: svc_name.as_str().to_owned(),
                        reason,
                    }
                }
            })?;

        // Open paired notifier. Degrades gracefully if notify service not ready.
        let notifier = node
            .notify_service_name_for_zone(zone)
            .ok()
            .and_then(|notify_name| {
                node.node()
                    .service_builder(&notify_name)
                    .event()
                    .open_or_create()
                    .ok()
                    .and_then(|svc| svc.notifier_builder().create().ok())
            });

        Ok(Self {
            inner,
            notifier,
            zone_name: zone.to_owned(),
        })
    }

    /// Send raw bytes to the zone via zero-copy shared memory.
    /// Fires the paired Notifier after send so waiting subscribers wake instantly.
    pub fn send_bytes(&self, data: &[u8]) -> Result<()> {
        let sample_uninit = self
            .inner
            .loan_slice_uninit(data.len())
            .map_err(|_| NovaBusError::LoanFailed {
                zone: self.zone_name.clone(),
            })?;

        let sample = sample_uninit.write_from_slice(data);

        sample
            .send()
            .map_err(|e| NovaBusError::SendFailed {
                zone:   self.zone_name.clone(),
                reason: format!("{e:?}"),
            })?;

        // Wake any EventDriven subscriber instantly.
        // Cost: one atomic write into shared memory. Negligible.
        // Error ignored: data was already sent successfully.
        if let Some(ref n) = self.notifier {
            let _ = n.notify_with_custom_event_id(EventId::new(0));
        }

        Ok(())
    }

    pub fn zone_name(&self) -> &str {
        &self.zone_name
    }
}