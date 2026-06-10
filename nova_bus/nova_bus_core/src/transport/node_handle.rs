// =============================================================================
// nova_bus_core/src/transport/node_handle.rs
// =============================================================================
// NodeHandle — a thin, owned wrapper around an iceoryx2 Node.
//
// iceoryx2 terminology (v0.8.x):
//   Node    → the per-process entity that owns all services and ports.
//             Created once per process; destroyed when dropped.
//   Service → identified by ServiceName + MessagingPattern.
//             Open or create via node.service_builder(name).publish_subscribe::<T>()
//
// We use `iceoryx2::prelude::*` to keep imports tidy, since iceoryx2's API
// surface is large and the prelude re-exports the common 90%.
//
// T is always `[u8]` (byte slice) in nova_bus because we own the
// serialisation layer.  Callers write raw bytes; nova_bus adds schema
// validation on top.
// =============================================================================

use iceoryx2::prelude::*;

use crate::error::{NovaBusError, Result};

// ── Type aliases ──────────────────────────────────────────────────────────────
// iceoryx2 services over the IPC (inter-process) transport.
// `ipc::Service` is the shared-memory, same-host service type.
type IpcService = ipc::Service;

/// Owned iceoryx2 Node for this process.
///
/// There should be exactly ONE NodeHandle per process (managed by
/// `ProcessState` in nova_bus_client).  It is `Send` but not `Sync`
/// — keep it on a dedicated owner thread or wrap in `Arc<Mutex<_>>` if
/// you need cross-thread access (the client layer handles this).
pub struct NodeHandle {
    /// The underlying iceoryx2 Node.
    ///
    /// `Node<IpcService>` is generic over the service type; we fix it to
    /// `ipc::Service` for shared-memory IPC which is nova_bus's only transport.
    inner: Node<IpcService>,

    /// Human-readable name used in log messages.
    process_name: String,

    pub project_name: String,
}

impl NodeHandle {
    /// Create a new iceoryx2 Node for `process_name`.
    ///
    /// Internally calls `NodeBuilder::new().create::<ipc::Service>()`.
    /// Fails if the iceoryx2 runtime environment is not set up correctly
    /// (e.g. `/dev/shm` not writable, daemon not running).
    pub fn create(process_name: impl Into<String>, project_name: impl Into<String>) -> Result<Self> {
    let process_name = process_name.into();
    let project_name_val = project_name.into();  // ← FIX: rename to avoid shadowing
    let inner = NodeBuilder::new()
        .create::<IpcService>()
        .map_err(|e| NovaBusError::NodeCreationFailed {
            reason: format!("{e:?}"),
        })?;

    Ok(Self { inner, process_name, project_name: project_name_val })  // ← FIX: use renamed var
    }

    /// Borrow the underlying `Node<IpcService>`.
    ///
    /// Used by `PublisherHandle` and `SubscriberHandle` constructors.
    pub fn node(&self) -> &Node<IpcService> {
        &self.inner
    }

    /// The name of the process that owns this node.
    pub fn process_name(&self) -> &str {
        &self.process_name
    }

    /// Build an iceoryx2 service name for `zone`.
    ///
    /// nova_bus uses a fixed prefix `"nova_bus/"` to namespace all services
    /// so they don't clash with other iceoryx2 applications on the same host.
    ///
    /// Example: zone "camera_frames" → service "nova_bus/projectname/camera_frames"
    pub fn service_name_for_zone(&self, zone: &str) -> Result<ServiceName> {
            let full = format!("nova_bus/{}/{}", self.project_name, zone);
            full.as_str()
                .try_into()
                .map_err(|e| NovaBusError::NodeCreationFailed {
                    reason: format!("invalid service name '{full}': {e:?}"),
                })
        }

        /// Paired notification event service name for a data zone.
        /// Publisher fires this after every send. Subscriber listens to wake instantly.
        /// Format: nova_bus/{project}/{zone}/__notify
        pub fn notify_service_name_for_zone(&self, zone: &str) -> Result<ServiceName> {
            let full = format!("nova_bus/{}/{}/__notify", self.project_name, zone);
            full.as_str()
                .try_into()
                .map_err(|e| NovaBusError::NodeCreationFailed {
                    reason: format!("invalid notify service name '{full}': {e:?}"),
                })
        }
    }  


// NodeHandle intentionally does not implement Clone.
// There should be one per process; cloning would create duplicate nodes.