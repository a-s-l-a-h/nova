// =============================================================================
// nova_bus_core/src/metrics/histogram.rs
// =============================================================================
// AtomicHistogram — a fixed-bucket latency histogram using atomic counters.
//
// WHY NOT a library histogram?
//   Most histogram libraries (hdrhistogram etc.) require a mutable reference
//   or a Mutex, making them expensive to use on every write.
//   We use plain AtomicU64 per bucket — the record() path is a single
//   fetch_add with Relaxed ordering (no fence required for a counter).
//
// Buckets (nanoseconds):
//   [0]   < 100 ns
//   [1]   100 – 500 ns
//   [2]   500 ns – 1 µs
//   [3]   1 – 5 µs
//   [4]   5 – 50 µs
//   [5]   50 – 500 µs
//   [6]   500 µs – 5 ms
//   [7]   ≥ 5 ms
//
// 8 buckets covers everything from iceoryx2's ~100 ns fast path to the
// "something is wrong" > 5 ms tail.
// =============================================================================

use std::sync::atomic::{AtomicU64, Ordering};

use serde::{Deserialize, Serialize};

/// Number of latency buckets.
const BUCKET_COUNT: usize = 8;

/// Upper bound (ns, exclusive) for each bucket.
/// The last bucket has no upper bound.
const BUCKET_UPPER_NS: [u64; BUCKET_COUNT - 1] = [
    100,          // bucket 0: < 100 ns
    500,          // bucket 1: 100 – 500 ns
    1_000,        // bucket 2: 500 ns – 1 µs
    5_000,        // bucket 3: 1 – 5 µs
    50_000,       // bucket 4: 5 – 50 µs
    500_000,      // bucket 5: 50 – 500 µs
    5_000_000,    // bucket 6: 500 µs – 5 ms
    // bucket 7: ≥ 5 ms (no entry in this array needed)
];

/// Lock-free, low-overhead latency histogram.
///
/// Uses `AtomicU64` per bucket with `Relaxed` ordering.
/// Safe to use concurrently from multiple threads.
pub struct AtomicHistogram {
    buckets: [AtomicU64; BUCKET_COUNT],
    /// Running total of all recorded nanosecond values (for mean calculation).
    total_ns: AtomicU64,
}

impl AtomicHistogram {
    /// Create a zeroed histogram.
    pub fn new() -> Self {
        // AtomicU64 does not implement Copy, so we can't use array literal.
        // Use a transmute-free initialisation via Default-like pattern.
        Self {
            buckets: [
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
                AtomicU64::new(0),
            ],
            total_ns: AtomicU64::new(0),
        }
    }

    /// Record a single latency value in nanoseconds.
    ///
    /// This is the hot path — single atomic fetch_add per call.
    #[inline]
    pub fn record(&self, latency_ns: u64) {
        let bucket = self.bucket_for(latency_ns);
        self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        // Saturating add avoids overflow if this runs for weeks.
        self.total_ns.fetch_add(latency_ns.min(u64::MAX - self.total_ns.load(Ordering::Relaxed)), Ordering::Relaxed);
    }

    /// Export a snapshot for serialisation / display.
    pub fn snapshot(&self) -> HistogramSnapshot {
        let counts: [u64; BUCKET_COUNT] = [
            self.buckets[0].load(Ordering::Relaxed),
            self.buckets[1].load(Ordering::Relaxed),
            self.buckets[2].load(Ordering::Relaxed),
            self.buckets[3].load(Ordering::Relaxed),
            self.buckets[4].load(Ordering::Relaxed),
            self.buckets[5].load(Ordering::Relaxed),
            self.buckets[6].load(Ordering::Relaxed),
            self.buckets[7].load(Ordering::Relaxed),
        ];
        let total = counts.iter().sum::<u64>();
        let total_ns = self.total_ns.load(Ordering::Relaxed);
        let mean_ns = if total > 0 { total_ns / total } else { 0 };

        HistogramSnapshot {
            counts,
            total_samples: total,
            mean_ns,
        }
    }

    /// Reset all counters to zero.
    pub fn reset(&self) {
        for b in &self.buckets {
            b.store(0, Ordering::Relaxed);
        }
        self.total_ns.store(0, Ordering::Relaxed);
    }

    /// Find the bucket index for `latency_ns`.
    #[inline]
    fn bucket_for(&self, latency_ns: u64) -> usize {
        for (i, &upper) in BUCKET_UPPER_NS.iter().enumerate() {
            if latency_ns < upper {
                return i;
            }
        }
        BUCKET_COUNT - 1 // overflow bucket
    }
}

impl Default for AtomicHistogram {
    fn default() -> Self {
        Self::new()
    }
}

/// Serialisable snapshot of an `AtomicHistogram`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistogramSnapshot {
    /// Count of samples per bucket (8 buckets, see module docs for ranges).
    pub counts: [u64; BUCKET_COUNT],
    /// Total number of samples recorded.
    pub total_samples: u64,
    /// Mean latency in nanoseconds.
    pub mean_ns: u64,
}