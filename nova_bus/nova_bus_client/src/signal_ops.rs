// =============================================================================
// nova_bus_client/src/signal_ops.rs
// =============================================================================

use std::time::Duration;

use iceoryx2::prelude::*;
use iceoryx2::port::notifier::Notifier;
use iceoryx2::port::listener::Listener;

use nova_bus_core::error::{NovaBusError, Result};
use crate::client_state::ProcessState;

// ── Public handle types ───────────────────────────────────────────────────────

/// A signal emitter handle. One per signal zone per process (iceoryx2 rule:
/// only one notifier per event service per node is allowed in most configs;
/// check your iceoryx2 service settings if multiple emitters are needed).
pub struct SignalEmitter {
    inner: Notifier<ipc::Service>,
    zone_name: String,
}

/// A signal receiver handle. Multiple processes may hold listener handles.
pub struct SignalListener {
    inner: Listener<ipc::Service>,
    zone_name: String,
}

// ── Service name helper ───────────────────────────────────────────────────────

fn event_service_name(zone_name: &str) -> Result<ServiceName> {
    let state = ProcessState::get();
    // Use the same naming scheme as publish_subscribe zones but with a
    // "signal/" prefix so they never collide with data zones.
    let full = format!("nova_bus/{}/signal/{}", state.node.project_name, zone_name);
    full.as_str()
        .try_into()
        .map_err(|e| NovaBusError::NodeCreationFailed {
            reason: format!("invalid signal service name '{full}': {e:?}"),
        })
}

// ── Open functions ────────────────────────────────────────────────────────────

/// Open a signal zone for emitting (notifying).
///
/// Creates the iceoryx2 event service if it does not exist yet, then creates
/// a Notifier port on it.
///
/// Returns Err if the process is not connected or the service cannot be opened.
pub fn open_emit(zone_name: &str) -> Result<SignalEmitter> {
    let state = ProcessState::get();
    let svc_name = event_service_name(zone_name)?;

    let service = state.node.node()
        .service_builder(&svc_name)
        .event()
        .open_or_create()
        .map_err(|e| NovaBusError::ServiceOpenFailed {
            service: svc_name.as_str().to_owned(),
            reason: format!("{e:?}"),
        })?;

    let inner = service
        .notifier_builder()
        .create()
        .map_err(|e| NovaBusError::PublisherCreationFailed {
            service: svc_name.as_str().to_owned(),
            reason: format!("{e:?}"),
        })?;

    Ok(SignalEmitter { inner, zone_name: zone_name.to_owned() })
}

/// Open a signal zone for listening (waiting for signals).
///
/// Creates the iceoryx2 event service if it does not exist yet, then creates
/// a Listener port on it.
pub fn open_listen(zone_name: &str) -> Result<SignalListener> {
    let state = ProcessState::get();
    let svc_name = event_service_name(zone_name)?;

    let service = state.node.node()
        .service_builder(&svc_name)
        .event()
        .open_or_create()
        .map_err(|e| NovaBusError::ServiceOpenFailed {
            service: svc_name.as_str().to_owned(),
            reason: format!("{e:?}"),
        })?;

    let inner = service
        .listener_builder()
        .create()
        .map_err(|e| NovaBusError::SubscriberCreationFailed {
            service: svc_name.as_str().to_owned(),
            reason: format!("{e:?}"),
        })?;

    Ok(SignalListener { inner, zone_name: zone_name.to_owned() })
}

// ── Operations ────────────────────────────────────────────────────────────────

impl SignalEmitter {
    /// Emit a signal (fire a notification) to all listeners on this zone.
    ///
    /// Uses EventId(0) — a single well-known ID is sufficient for pure
    /// trigger signals.  If you need typed events, extend this with an
    /// EventId parameter.
    pub fn emit(&self) -> Result<()> {
        self.inner
            .notify_with_custom_event_id(EventId::new(0))
            .map_err(|e| NovaBusError::SendFailed {
                zone: self.zone_name.clone(),
                reason: format!("{e:?}"),
            })?;
        Ok(())
    }

    pub fn zone_name(&self) -> &str { &self.zone_name }
}

impl SignalListener {
    /// Block until a signal arrives or timeout_ms elapses.
    ///
    /// Returns:
    ///   Ok(true)  — signal received
    ///   Ok(false) — timeout, no signal
    ///   Err(...)  — internal error
    ///
    /// timeout_ms == 0 → single non-blocking check.
    pub fn wait(&self, timeout_ms: u64) -> Result<bool> {
        // Fast path: check immediately without sleeping.
        if let Ok(Some(_)) = self.inner.try_wait_one() {
            return Ok(true);
        }
        if timeout_ms == 0 {
            return Ok(false);
        }

        // Use WaitSet for efficient blocking.
        let wait_set = WaitSetBuilder::new()
            .create::<ipc::Service>()
            .map_err(|e| NovaBusError::Internal {
                context: format!("WaitSet creation failed for signal '{}': {e:?}", self.zone_name),
            })?;

        // Use attach_notification for basic event wake-ups, not attach_deadline
        let _guard = wait_set
            .attach_notification(&self.inner)
            .map_err(|e| NovaBusError::Internal {
                context: format!("WaitSet attach failed for signal '{}': {e:?}", self.zone_name),
            })?;

        let mut got_signal = false;
        // iceoryx2 puts the callback FIRST, and the timeout SECOND
        let _ = wait_set.wait_and_process_once_with_timeout(
            |_id| {
                if let Ok(Some(_)) = self.inner.try_wait_one() {
                    got_signal = true;
                }
                CallbackProgression::Stop
            },
            Duration::from_millis(timeout_ms),
        );

        Ok(got_signal)
    }

    pub fn zone_name(&self) -> &str { &self.zone_name }
}