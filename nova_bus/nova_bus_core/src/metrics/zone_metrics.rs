// =============================================================================
// nova_bus_core/src/metrics/zone_metrics.rs
// =============================================================================
// ZoneMetrics — per-zone atomic counters collected during normal operation.
//
// All fields use AtomicU64 with Relaxed ordering.
// Rationale: these are monitoring counters, not synchronisation primitives.
// A slight inaccuracy (missing one increment due to CPU reorder) is
// acceptable; correctness of the data path is not affected.
//
// ZoneMetricsSnapshot is the serialisable export for logs and the CLI.
// =============================================================================

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

use crate::metrics::histogram::{AtomicHistogram, HistogramSnapshot};

/// Per-zone live metrics.
///
/// One instance per zone, stored in the manager and (a subset) in the client.
pub struct ZoneMetrics {
    /// Total number of successful writes to this zone.
    pub write_count: AtomicU64,

    /// Total number of successful reads from this zone.
    pub read_count: AtomicU64,

    /// Total bytes written.
    pub bytes_written: AtomicU64,

    /// Total bytes read.
    pub bytes_read: AtomicU64,

    /// Number of reads that returned `None` (zone empty at read time).
    pub empty_reads: AtomicU64,

    /// Number of writes rejected due to permission.
    pub permission_denied_writes: AtomicU64,

    /// Number of reads rejected due to permission (real denials, not fake-data).
    pub permission_denied_reads: AtomicU64,

    /// Number of times fake data was served in place of real data.
    pub fake_data_served: AtomicU64,

    /// Write-path latency histogram (nanoseconds, from loan to send).
    pub write_latency: AtomicHistogram,

    /// Read-path latency histogram (nanoseconds, from receive() call to return).
    pub read_latency: AtomicHistogram,
}

impl ZoneMetrics {
    /// Create zeroed metrics for a new zone.
    pub fn new() -> Self {
        Self {
            write_count:              AtomicU64::new(0),
            read_count:               AtomicU64::new(0),
            bytes_written:            AtomicU64::new(0),
            bytes_read:               AtomicU64::new(0),
            empty_reads:              AtomicU64::new(0),
            permission_denied_writes: AtomicU64::new(0),
            permission_denied_reads:  AtomicU64::new(0),
            fake_data_served:         AtomicU64::new(0),
            write_latency:            AtomicHistogram::new(),
            read_latency:             AtomicHistogram::new(),
        }
    }

    /// Record a successful write of `bytes` bytes in `latency_ns` nanoseconds.
    #[inline]
    pub fn record_write(&self, bytes: usize, latency_ns: u64) {
        self.write_count.fetch_add(1, Ordering::Relaxed);
        self.bytes_written.fetch_add(bytes as u64, Ordering::Relaxed);
        self.write_latency.record(latency_ns);
    }

    /// Record a successful read of `bytes` bytes in `latency_ns` nanoseconds.
    #[inline]
    pub fn record_read(&self, bytes: usize, latency_ns: u64) {
        self.read_count.fetch_add(1, Ordering::Relaxed);
        self.bytes_read.fetch_add(bytes as u64, Ordering::Relaxed);
        self.read_latency.record(latency_ns);
    }

    /// Record a read attempt that returned no data (empty queue).
    #[inline]
    pub fn record_empty_read(&self) {
        self.empty_reads.fetch_add(1, Ordering::Relaxed);
    }

    /// Record a permission denial (write side).
    #[inline]
    pub fn record_write_denied(&self) {
        self.permission_denied_writes.fetch_add(1, Ordering::Relaxed);
    }

    /// Record a permission denial (read side).
    #[inline]
    pub fn record_read_denied(&self) {
        self.permission_denied_reads.fetch_add(1, Ordering::Relaxed);
    }

    /// Record one fake-data serve event.
    #[inline]
    pub fn record_fake_data(&self) {
        self.fake_data_served.fetch_add(1, Ordering::Relaxed);
    }

    /// Export a snapshot for logging or CLI display.
    pub fn snapshot(&self, zone: &str) -> ZoneMetricsSnapshot {
        ZoneMetricsSnapshot {
            zone: zone.to_owned(),
            write_count:              self.write_count.load(Ordering::Relaxed),
            read_count:               self.read_count.load(Ordering::Relaxed),
            bytes_written:            self.bytes_written.load(Ordering::Relaxed),
            bytes_read:               self.bytes_read.load(Ordering::Relaxed),
            empty_reads:              self.empty_reads.load(Ordering::Relaxed),
            permission_denied_writes: self.permission_denied_writes.load(Ordering::Relaxed),
            permission_denied_reads:  self.permission_denied_reads.load(Ordering::Relaxed),
            fake_data_served:         self.fake_data_served.load(Ordering::Relaxed),
            write_latency:            self.write_latency.snapshot(),
            read_latency:             self.read_latency.snapshot(),
        }
    }
}

impl Default for ZoneMetrics {
    fn default() -> Self {
        Self::new()
    }
}

/// Serialisable snapshot of ZoneMetrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ZoneMetricsSnapshot {
    pub zone: String,
    pub write_count: u64,
    pub read_count: u64,
    pub bytes_written: u64,
    pub bytes_read: u64,
    pub empty_reads: u64,
    pub permission_denied_writes: u64,
    pub permission_denied_reads: u64,
    pub fake_data_served: u64,
    pub write_latency: HistogramSnapshot,
    pub read_latency: HistogramSnapshot,
}