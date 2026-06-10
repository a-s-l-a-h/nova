// =============================================================================
// nova_bus_core/src/transport/subscriber_handle.rs
// =============================================================================
// SubscriberHandle wraps an iceoryx2 Subscriber for one data zone.
//
// RECEIVE STRATEGIES:
//
//   EventDriven (default, recommended for all robotics zones)
//     Holds a paired Listener on zone's __notify event service.
//     Publisher fires Notifier after every write → WaitSet wakes this thread.
//     CPU = 0% while waiting. Latency = effectively zero (wakes on data arrival).
//     Perfect for: camera frames, LiDAR scans, IMU, any sensor data.
//
//   TryOnce
//     Single non-blocking poll. Returns immediately.
//     Use when you have your own event loop and just want to drain the queue.
//
//   Backoff
//     Spin 20x → yield → sleep 50µs → sleep 1ms.
//     Sub-millisecond latency. Near-zero CPU after first few iterations.
//     Use for ultra-low-latency paths where 1ms is too slow.
//
//   NodeWait { cycle_ms }
//     OS sleep for cycle_ms between polls. Legacy option kept for compatibility.
//     Use when you explicitly want fixed-interval polling.
// =============================================================================

use std::time::{Duration, Instant};

use iceoryx2::prelude::*;
use iceoryx2::port::subscriber::Subscriber;
use iceoryx2::port::listener::Listener;

use crate::error::{NovaBusError, Result};
use crate::transport::node_handle::NodeHandle;

// ── Public types ──────────────────────────────────────────────────────────────

/// Data received from a zone.
/// Bytes are copied out of iceoryx2 shared memory so the caller owns them.
pub struct ReceivedData {
    pub bytes:          Vec<u8>,
    pub received_at_ns: u128,
}

/// How timed_receive() waits for data.
/// Chosen once at zone-open time via nova_bus_open_read_zone_ex().
/// The default (EventDriven) is correct for all standard robotics zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReceiveStrategy {
    /// Zero-CPU WaitSet blocking. DEFAULT. Best for all sensor/camera data.
    /// Wakes exactly when publisher writes. No polling. No wasted wakeups.
    EventDriven,

    /// Single non-blocking poll. Returns immediately whether data is there or not.
    /// Use in your own event loop when you want to check and move on.
    TryOnce,

    /// Adaptive spin-then-sleep. Sub-millisecond latency.
    /// CPU: near-zero after ~20 spins. Use for hard low-latency requirements.
    Backoff,

    /// Fixed-interval OS sleep between polls.
    /// Legacy option. Use EventDriven instead.
    NodeWait { cycle_ms: u64 },
}

impl Default for ReceiveStrategy {
    fn default() -> Self {
        Self::EventDriven
    }
}

// ── SubscriberHandle ──────────────────────────────────────────────────────────

pub struct SubscriberHandle {
    inner:     Subscriber<ipc::Service, [u8], ()>,
    /// Owned Node used for NodeWait strategy OS sleep.
    node:      Node<ipc::Service>,
    /// Paired Listener for EventDriven strategy.
    /// Publisher fires this after every send_bytes().
    /// None if notify service unavailable — falls back to NodeWait(1ms).
    listener:  Option<Listener<ipc::Service>>,
    zone_name: String,
    strategy:  ReceiveStrategy,
}

impl SubscriberHandle {
    /// Open zone for reading with default strategy (EventDriven).
    pub fn create(node: &NodeHandle, zone: &str) -> Result<Self> {
        Self::create_with_strategy(node, zone, ReceiveStrategy::default())
    }

    /// Open zone for reading with explicit strategy.
    pub fn create_with_strategy(
        node: &NodeHandle,
        zone: &str,
        strategy: ReceiveStrategy,
    ) -> Result<Self> {
        let svc_name = node.service_name_for_zone(zone)?;

        let service = node
            .node()
            .service_builder(&svc_name)
            .publish_subscribe::<[u8]>()
            .open()
            .map_err(|e| NovaBusError::ServiceOpenFailed {
                service: svc_name.as_str().to_owned(),
                reason:  format!("{e:?}"),
            })?;

        let inner = service
            .subscriber_builder()
            .create()
            .map_err(|e| NovaBusError::SubscriberCreationFailed {
                service: svc_name.as_str().to_owned(),
                reason:  format!("{e:?}"),
            })?;

        let owned_node = NodeBuilder::new()
            .create::<ipc::Service>()
            .map_err(|e| NovaBusError::NodeCreationFailed {
                reason: format!("SubscriberHandle node: {e:?}"),
            })?;

        // For EventDriven: open paired Listener on __notify event service.
        // Publisher fires this after every send_bytes() — wakes WaitSet instantly.
        // Graceful degrade: if notify service not ready, listener = None,
        // waitset_receive() falls back to NodeWait(1ms).
        let listener = if strategy == ReceiveStrategy::EventDriven {
            node.notify_service_name_for_zone(zone)
                .ok()
                .and_then(|notify_name| {
                    node.node()
                        .service_builder(&notify_name)
                        .event()
                        .open_or_create()
                        .ok()
                        .and_then(|svc| svc.listener_builder().create().ok())
                })
        } else {
            None
        };

        Ok(Self {
            inner,
            node: owned_node,
            listener,
            zone_name: zone.to_owned(),
            strategy,
        })
    }

    /// Non-blocking poll. Always returns immediately.
    pub fn try_receive(&self) -> Result<Option<ReceivedData>> {
        match self.inner.receive() {
            Ok(Some(sample)) => Ok(Some(ReceivedData {
                bytes:          (&*sample).to_vec(),
                received_at_ns: wall_clock_ns(),
            })),
            Ok(None)  => Ok(None),
            Err(e)    => Err(NovaBusError::Internal {
                context: format!("receive error on '{}': {e:?}", self.zone_name),
            }),
        }
    }

    /// Blocking receive with timeout using the configured strategy.
    pub fn timed_receive(&self, timeout_ms: u64) -> Result<Option<ReceivedData>> {
        match self.strategy {
            ReceiveStrategy::EventDriven           => self.waitset_receive(timeout_ms),
            ReceiveStrategy::TryOnce               => self.try_receive(),
            ReceiveStrategy::Backoff               => self.backoff_receive(timeout_ms),
            ReceiveStrategy::NodeWait { cycle_ms } => self.nodewait_receive(timeout_ms, cycle_ms),
        }
    }

    pub fn zone_name(&self) -> &str { &self.zone_name }
    pub fn strategy(&self)  -> ReceiveStrategy { self.strategy }
}

// ── Strategy implementations ──────────────────────────────────────────────────

impl SubscriberHandle {
    // ── EventDriven: WaitSet + paired Listener ────────────────────────────────
    //
    // Publisher writes data → fires Notifier on __notify event service.
    // This Listener is attached to a WaitSet → OS parks the thread.
    // Thread wakes the instant the Notifier fires → drain subscriber.
    //
    // WaitSet is created fresh per call (~1 syscall) to avoid self-referential
    // borrow issues (WaitSet borrows its attachment guards).
    //
    // Fallback: listener = None → NodeWait(1ms). Data still flows.
    fn waitset_receive(&self, timeout_ms: u64) -> Result<Option<ReceivedData>> {
        // Fast path: data already in queue.
        if let Some(data) = self.try_receive()? {
            return Ok(Some(data));
        }
        if timeout_ms == 0 {
            return Ok(None);
        }

        // Degrade if listener not available.
        let listener = match &self.listener {
            Some(l) => l,
            None    => return self.nodewait_receive(timeout_ms, 1),
        };

        let wait_set = WaitSetBuilder::new()
            .create::<ipc::Service>()
            .map_err(|e| NovaBusError::Internal {
                context: format!("WaitSet create failed for '{}': {e:?}", self.zone_name),
            })?;

        let _guard = wait_set
            .attach_notification(listener)
            .map_err(|e| NovaBusError::Internal {
                context: format!("WaitSet attach failed for '{}': {e:?}", self.zone_name),
            })?;

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);

        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }

            // Park thread. Wakes when publisher fires Notifier or timeout.
            let _ = wait_set.wait_and_process_once_with_timeout(
                |_| CallbackProgression::Stop,
                remaining,
            );

            if let Some(data) = self.try_receive()? {
                return Ok(Some(data));
            }
        }

        Ok(None)
    }

    // ── NodeWait: OS sleep between polls ─────────────────────────────────────
    fn nodewait_receive(&self, timeout_ms: u64, cycle_ms: u64) -> Result<Option<ReceivedData>> {
        if let Some(data) = self.try_receive()? {
            return Ok(Some(data));
        }
        if timeout_ms == 0 {
            return Ok(None);
        }

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let cycle    = Duration::from_millis(cycle_ms);

        loop {
            if self.node.wait(cycle).is_err() {
                return Ok(None);
            }
            if let Some(data) = self.try_receive()? {
                return Ok(Some(data));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
        }
    }

    // ── Backoff: spin then sleep ──────────────────────────────────────────────
    fn backoff_receive(&self, timeout_ms: u64) -> Result<Option<ReceivedData>> {
        if let Some(data) = self.try_receive()? {
            return Ok(Some(data));
        }
        if timeout_ms == 0 {
            return Ok(None);
        }

        let deadline = Instant::now() + Duration::from_millis(timeout_ms);
        let mut spins: u32 = 0;

        loop {
            if let Some(data) = self.try_receive()? {
                return Ok(Some(data));
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            if spins < 20 {
                std::thread::yield_now();
            } else if spins < 100 {
                std::thread::sleep(Duration::from_micros(50));
            } else {
                std::thread::sleep(Duration::from_millis(1));
            }
            spins = spins.saturating_add(1);
        }
    }
}

// ── Internal helper ───────────────────────────────────────────────────────────

fn wall_clock_ns() -> u128 {
    use std::time::UNIX_EPOCH;
    std::time::SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}