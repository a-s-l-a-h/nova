// =============================================================================
// nova_bus_core/src/metrics/process_metrics.rs
// =============================================================================
// ProcessMetrics — aggregate counters for a whole process (all zones combined).
//
// Reported to NovaSupervisor when it sends `GET_METRICS` on stdio.
// =============================================================================

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Process-wide aggregate metrics.
///
/// All fields are atomic.  Updated by the write/read paths in the client.
pub struct ProcessMetrics {
    /// Total writes across all zones.
    pub total_writes: AtomicU64,
    /// Total reads across all zones.
    pub total_reads: AtomicU64,
    /// Total bytes written across all zones.
    pub total_bytes_written: AtomicU64,
    /// Total bytes read across all zones.
    pub total_bytes_read: AtomicU64,
    /// Number of faults reported via `report_fault()`.
    pub fault_count: AtomicU64,
    /// Number of permission denials encountered.
    pub permission_denied_count: AtomicU64,
    /// UNIX nanosecond timestamp of the process's last write (any zone).
    pub last_write_ns: AtomicU64,
}

impl ProcessMetrics {
    /// Create zeroed metrics.
    pub fn new() -> Self {
        Self {
            total_writes:            AtomicU64::new(0),
            total_reads:             AtomicU64::new(0),
            total_bytes_written:     AtomicU64::new(0),
            total_bytes_read:        AtomicU64::new(0),
            fault_count:             AtomicU64::new(0),
            permission_denied_count: AtomicU64::new(0),
            last_write_ns:           AtomicU64::new(0),
        }
    }

    /// Record one write of `bytes` bytes.  `now_ns` = current UNIX time ns.
    #[inline]
    pub fn record_write(&self, bytes: usize, now_ns: u64) {
        self.total_writes.fetch_add(1, Ordering::Relaxed);
        self.total_bytes_written.fetch_add(bytes as u64, Ordering::Relaxed);
        self.last_write_ns.store(now_ns, Ordering::Relaxed);
    }

    /// Record one read of `bytes` bytes.
    #[inline]
    pub fn record_read(&self, bytes: usize) {
        self.total_reads.fetch_add(1, Ordering::Relaxed);
        self.total_bytes_read.fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// Increment fault counter.
    #[inline]
    pub fn record_fault(&self) {
        self.fault_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Increment permission-denied counter.
    #[inline]
    pub fn record_denied(&self) {
        self.permission_denied_count.fetch_add(1, Ordering::Relaxed);
    }

    /// Export a snapshot.
    pub fn snapshot(&self, process_name: &str) -> ProcessMetricsSnapshot {
        ProcessMetricsSnapshot {
            process: process_name.to_owned(),
            total_writes:            self.total_writes.load(Ordering::Relaxed),
            total_reads:             self.total_reads.load(Ordering::Relaxed),
            total_bytes_written:     self.total_bytes_written.load(Ordering::Relaxed),
            total_bytes_read:        self.total_bytes_read.load(Ordering::Relaxed),
            fault_count:             self.fault_count.load(Ordering::Relaxed),
            permission_denied_count: self.permission_denied_count.load(Ordering::Relaxed),
            last_write_ns:           self.last_write_ns.load(Ordering::Relaxed),
        }
    }
}

impl Default for ProcessMetrics {
    fn default() -> Self {
        Self::new()
    }
}

/// Serialisable snapshot of ProcessMetrics.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProcessMetricsSnapshot {
    pub process: String,
    pub total_writes: u64,
    pub total_reads: u64,
    pub total_bytes_written: u64,
    pub total_bytes_read: u64,
    pub fault_count: u64,
    pub permission_denied_count: u64,
    /// UNIX nanosecond timestamp of the last write.
    pub last_write_ns: u64,
}