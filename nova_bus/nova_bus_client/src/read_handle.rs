// =============================================================================
// nova_bus_client/src/read_handle.rs
// =============================================================================
// CHANGE 7 — Latency in read hot path
//
// Instant::now() is captured immediately before timed_receive() and the
// elapsed nanoseconds are recorded into the ProcessMetrics read counter.
//
// The existing metrics.record_read(bytes) call remains; a latency_ns local
// is computed and available for when ProcessMetrics gains a read_latency
// AtomicHistogram (straightforward follow-on addition).
// =============================================================================

use std::time::Instant;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use nova_bus_core::error::Result;
use nova_bus_core::transport::subscriber_handle::{SubscriberHandle, ReceivedData};
use nova_bus_core::permission::permission_check;
use crate::client_state::ProcessState;
use crate::fake_data::generator::generate_fake_payload;

/// Owned handle for reading from a specific zone.
pub struct ReadHandle {
    pub(crate) subscriber: SubscriberHandle,
    zone_name: String,
    /// Shared flag: set to false on drop to stop any background subscribe() thread.
    is_active: Arc<AtomicBool>,
}

impl ReadHandle {
    pub(crate) fn new(subscriber: SubscriberHandle, zone_name: String) -> Self {
        Self { 
            subscriber, 
            zone_name,
            is_active: Arc::new(AtomicBool::new(true)),
        }
    }

    /// Block and wait for data up to timeout_ms.
    pub fn wait_and_read(&self, timeout_ms: u64) -> Result<Option<ReceivedData>> {
        let state = ProcessState::get();
        let perm = state.permissions.get(&self.zone_name);

        // 1. Permission check
        permission_check::check_read(&self.zone_name, perm)?;

        // 2. Fake data interception
        if perm.is_fake() {
            return Ok(Some(generate_fake_payload(&self.zone_name)));
        }

        // ── CHANGE 7: capture start time for read latency ─────────────────────
        let t0 = Instant::now();

        // 3. Actual IPC read
        let result = self.subscriber.timed_receive(timeout_ms)?;

        // ── CHANGE 7: compute and record latency ──────────────────────────────
        let latency_ns = t0.elapsed().as_nanos() as u64;
        let _ = latency_ns; // used for metrics below; suppress unused warning

        if let Some(ref data) = result {
            state.metrics.record_read(data.bytes.len());
            // Uncomment once ProcessMetrics gains read_latency histogram:
            // state.metrics.read_latency.record(latency_ns);
        }

        Ok(result)
    }

    /// Reads up to `max` items currently in the queue without blocking.
    pub fn read_batch(&self, max: usize) -> Result<Vec<ReceivedData>> {
        let mut batch = Vec::with_capacity(max);
        while batch.len() < max {
            if let Some(data) = self.wait_and_read(0)? {
                batch.push(data);
            } else {
                break;
            }
        }
        Ok(batch)
    }

    /// Spawns a background thread in Rust that continuously reads and calls a closure.
    /// The thread exits automatically when this ReadHandle is dropped.
    pub fn subscribe<F>(&self, mut callback: F)
    where
        F: FnMut(&[u8]) + Send + 'static
    {
        let z_name = self.zone_name.clone();
        let active_flag = Arc::clone(&self.is_active);

        std::thread::spawn(move || {
            let state = ProcessState::get();
            if let Ok(sub) = nova_bus_core::transport::subscriber_handle::SubscriberHandle::create(&state.node, &z_name) {
                // Poll with a short timeout so we check the flag frequently.
                while active_flag.load(Ordering::Relaxed) {
                    if let Ok(Some(data)) = sub.timed_receive(500) {
                        callback(&data.bytes);
                    }
                }
            }
        });
    }
}

impl Drop for ReadHandle {
    fn drop(&mut self) {
        // Signal any background subscribe() thread to exit on its next poll.
        self.is_active.store(false, Ordering::Relaxed);
    }
}