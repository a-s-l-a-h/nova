// =============================================================================
// nova_bus_core/src/zone/zone_state.rs
// =============================================================================
// ZoneState — the lifecycle state of a single zone inside the manager.
//
// Allowed transitions:
//
//   Creating → Active     (manager successfully opened the iceoryx2 service)
//   Creating → Error      (iceoryx2 service open failed)
//   Active   → Expiring   (TTL elapsed OR manager received CLOSE from supervisor)
//   Active   → Error      (unexpected iceoryx2 error detected by health monitor)
//   Expiring → Destroyed  (all handles notified and iceoryx2 service dropped)
//   Error    → Destroyed  (cleanup attempted)
//
// This state is stored in the manager's zone registry (HashMaps).
// The in-process client side has a simpler open/closed dichotomy
// (WriteHandle / ReadHandle being Some or None).
// =============================================================================

use serde::{Deserialize, Serialize};

/// Lifecycle state of a zone from the manager's perspective.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneState {
    /// Manager is creating the iceoryx2 service; not yet usable.
    Creating,

    /// Zone is live; publishers and subscribers may connect.
    Active,

    /// Zone is being shut down; notifying all handles before destroying.
    Expiring,

    /// Zone has been fully destroyed; its entry will be removed from the registry.
    Destroyed,

    /// An unrecoverable error occurred; zone is not usable.
    Error,
}

impl ZoneState {
    /// Returns `true` if the zone is in a state where data can flow.
    pub fn is_usable(&self) -> bool {
        matches!(self, Self::Active)
    }

    /// Returns `true` if the zone has reached a terminal state.
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Destroyed | Self::Error)
    }

    /// Attempt the state transition and return the new state.
    /// Returns `None` if the transition is invalid (caller should log a warning).
    pub fn transition(self, event: ZoneEvent) -> Option<ZoneState> {
        match (self, event) {
            (Self::Creating, ZoneEvent::ServiceReady) => Some(Self::Active),
            (Self::Creating, ZoneEvent::ServiceFailed) => Some(Self::Error),
            (Self::Active,   ZoneEvent::TtlElapsed)    => Some(Self::Expiring),
            (Self::Active,   ZoneEvent::CloseRequested) => Some(Self::Expiring),
            (Self::Active,   ZoneEvent::HealthError)    => Some(Self::Error),
            (Self::Expiring, ZoneEvent::AllNotified)   => Some(Self::Destroyed),
            (Self::Error,    ZoneEvent::CleanedUp)     => Some(Self::Destroyed),
            // All other combinations are invalid.
            _ => None,
        }
    }
}

/// Events that drive state transitions.
#[derive(Debug, Clone, Copy)]
pub enum ZoneEvent {
    /// iceoryx2 service was opened/created successfully.
    ServiceReady,
    /// iceoryx2 service open/create failed.
    ServiceFailed,
    /// Zone TTL has elapsed with no active writer.
    TtlElapsed,
    /// Manager received CLOSE or DESTROY command from supervisor.
    CloseRequested,
    /// Health monitor detected an unrecoverable iceoryx2 error.
    HealthError,
    /// All processes holding handles have been notified of expiry.
    AllNotified,
    /// Error-state cleanup is complete.
    CleanedUp,
}