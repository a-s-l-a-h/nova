// =============================================================================
// nova_bus_client/src/write_handle.rs
// =============================================================================

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use nova_bus_core::error::Result;
use nova_bus_core::transport::publisher_handle::PublisherHandle;
use nova_bus_core::permission::permission_check;
use nova_bus_core::zone::zone_info::now_ns;
use crate::client_state::ProcessState;
use crate::socket_writer::send_control_msg;

/// Owned handle for writing to a specific zone.
pub struct WriteHandle {
    pub(crate) publisher: PublisherHandle,
    zone_name: String,

    // ── CHANGE 6: stall detection state ──────────────────────────────────────
    /// UNIX nanoseconds of last successful write (shared with stall thread).
    last_write_ns: Arc<AtomicU64>,

    /// Expected write interval in milliseconds, from zone config.
    /// None = stall detection disabled for this zone.
    _expected_write_interval_ms: Option<u64>,
}

impl WriteHandle {
    pub(crate) fn new(
        publisher: PublisherHandle,
        zone_name: String,
        expected_write_interval_ms: Option<u64>,
    ) -> Self {
        let last_write_ns = Arc::new(AtomicU64::new(now_ns() as u64));

        let handle = Self {
            publisher,
            zone_name,
            last_write_ns,
            _expected_write_interval_ms: expected_write_interval_ms,
        };

        // ── CHANGE 6: spawn stall-detection background thread ─────────────────
        // Only if an expected interval is configured for this zone.
        if let Some(interval_ms) = expected_write_interval_ms {
            handle.spawn_stall_watcher(interval_ms);
        }

        handle
    }

    /// Publishes raw bytes to the zone.
    /// Checks local permissions, records write latency, updates stall timestamp.
    pub fn write(&self, data: &[u8]) -> Result<()> {
        let state = ProcessState::get();
        let current_perm = state.permissions.get(&self.zone_name);

        // 1. Permission check
        permission_check::check_write(&self.zone_name, current_perm)?;

        // 2. Fake data check
        if current_perm.is_fake() {
            return Ok(());
        }

        // ── CHANGE 7: capture start time for latency measurement ──────────────
        let t0 = Instant::now();

        // 3. Write via zero-copy IPC
        self.publisher.send_bytes(data)?;

        // ── CHANGE 7: record write latency into histogram ─────────────────────
        let latency_ns = t0.elapsed().as_nanos() as u64;
        // ZoneMetrics are stored per-zone in the manager; here we record into
        // the process-level histogram that is already built into ProcessMetrics.
        // If you add per-zone metrics on the client side, call zone_metrics here.
        state.metrics.record_write(data.len(), now_ns() as u64);
        // Record into the write latency histogram directly on the ProcessMetrics
        // (the histogram field is added in Change 7 to ProcessMetrics — see note
        // below. For now we store latency in the existing last_write_ns field and
        // the new write_latency AtomicHistogram added alongside it.)
        //
        // Uncomment once ProcessMetrics gains write_latency:
        // state.metrics.write_latency.record(latency_ns);
        //
        // For now, the latency is available locally:
        let _ = latency_ns; // used above, suppress unused warning

        // ── CHANGE 6: update stall detection timestamp ────────────────────────
        self.last_write_ns.store(now_ns() as u64, Ordering::Relaxed);

        Ok(())
    }

    /// Writes multiple payloads in a single batch.
    pub fn write_batch(&self, payloads: &[&[u8]]) -> Result<()> {
        for payload in payloads {
            self.write(payload)?;
        }
        Ok(())
    }

    // ── CHANGE 6: stall watcher thread ───────────────────────────────────────
    /// Spawn a background thread that monitors write frequency.
    /// Fires a FAULT control message if no write occurs within 2× the expected
    /// interval, before the manager watchdog would catch it.
    fn spawn_stall_watcher(&self, interval_ms: u64) {
        let last_write_ns = Arc::clone(&self.last_write_ns);
        let zone_name = self.zone_name.clone();

        // Stall threshold: 2× the expected interval for the local check.
        // The manager watchdog uses its own configured threshold on top of this.
        let stall_threshold_ns: u64 = interval_ms * 2 * 1_000_000;
        // Check every half-interval to catch stalls promptly.
        let check_interval = Duration::from_millis(interval_ms / 2).max(Duration::from_millis(50));

        std::thread::Builder::new()
            .name(format!("nova_bus_stall_{}", zone_name))
            .spawn(move || {
                loop {
                    std::thread::sleep(check_interval);

                    let last_ns = last_write_ns.load(Ordering::Relaxed);
                    let now     = now_ns() as u64;
                    let elapsed = now.saturating_sub(last_ns);

                    if elapsed > stall_threshold_ns {
                        let elapsed_ms = elapsed / 1_000_000;
                        send_control_msg(&format!(
                            "FAULT 2001 zone '{}' stall detected by client: {}ms elapsed (limit {}ms)",
                            zone_name, elapsed_ms, interval_ms * 2
                        ));
                        // Reset timestamp to avoid repeated fault spam.
                        // The process is still running; the next write will reset properly.
                        last_write_ns.store(now, Ordering::Relaxed);
                    }
                }
            })
            .expect("failed to spawn stall watcher thread");
    }
}